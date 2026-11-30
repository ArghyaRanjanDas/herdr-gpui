package org.sheprd.remote.push

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import android.util.Base64
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.sheprd.model.PushRelayCredential
import org.sheprd.model.PushRelayEnvironment
import org.sheprd.model.PushRelayIssued
import org.sheprd.model.PushRelayOutcome
import org.sheprd.model.PushRelayPlatform
import org.sheprd.model.SelfTestPush
import org.sheprd.model.SheprdJson
import java.math.BigInteger
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.util.UUID
import java.util.concurrent.TimeUnit

/**
 * HTTPS client for `sheprd-push-relay`:
 * - `POST /v1/challenge`
 * - `POST /v1/attest/android` (using Android Keystore Key Attestation, StrongBox preferred, TEE fallback)
 * - `POST /v1/push` (for [SelfTestPush])
 * - `POST /v1/revoke` (on Push Relay opt-out or unpair)
 */
class PushRelayClient {
    private val http = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .writeTimeout(10, TimeUnit.SECONDS)
        .build()

    @Serializable
    private data class ChallengeReply(val challenge: String)

    @Serializable
    private data class AndroidAttestBody(
        val certificates: List<String>,
        val challenge: String,
        @SerialName("key_id") val keyId: String,
    )

    @Serializable
    private data class RevokeBody(val handle: String)

    /**
     * Requests a fresh challenge, generates a hardware-attested P-256 key in Android Keystore
     * covering `SHA-256(challenge)`, and exchanges the X.509 certificate chain at
     * `POST /v1/attest/android` for a 30-day [PushRelayCredential] and the relay's public key.
     */
    suspend fun attest(environment: PushRelayEnvironment): PushRelayCredential = withContext(Dispatchers.IO) {
        val challenge = fetchChallenge(environment)
        val challengeHash = MessageDigest.getInstance("SHA-256").digest(challenge.encodeToByteArray())
        val (chainB64, keyIdB64) = generateAttestedKeyChain(challengeHash)

        val bodyJson = SheprdJson.encodeToString(
            AndroidAttestBody.serializer(),
            AndroidAttestBody(
                certificates = chainB64,
                challenge = challenge,
                keyId = keyIdB64,
            ),
        )
        val req = Request.Builder()
            .url(environment.url("/v1/attest/android"))
            .post(bodyJson.toRequestBody(JSON_MEDIA))
            .build()
        http.newCall(req).execute().use { res ->
            val raw = res.body?.string().orEmpty()
            if (!res.isSuccessful) {
                throw IllegalStateException("Push relay Android attestation refused (HTTP ${res.code})")
            }
            val issued = SheprdJson.decodeFromString(PushRelayIssued.serializer(), raw)
            PushRelayCredential.fromIssued(issued, environment, PushRelayPlatform.FCM)
        }
    }

    /** Sends a [SelfTestPush.Request] to `POST /v1/push`. */
    suspend fun push(
        environment: PushRelayEnvironment,
        request: SelfTestPush.Request,
    ): PushRelayOutcome = withContext(Dispatchers.IO) {
        val bodyJson = SheprdJson.encodeToString(SelfTestPush.Request.serializer(), request)
        val req = Request.Builder()
            .url(environment.url("/v1/push"))
            .post(bodyJson.toRequestBody(JSON_MEDIA))
            .build()
        runCatching {
            http.newCall(req).execute().use { res ->
                val raw = res.body?.string().orEmpty()
                val outcome = runCatching {
                    SheprdJson.decodeFromString(JsonObject.serializer(), raw)["outcome"]?.jsonPrimitive?.content
                }.getOrNull()
                PushRelayOutcome.parse(res.code, outcome)
            }
        }.getOrElse { PushRelayOutcome.Unavailable }
    }

    /** Best-effort revocation of a previously handed-out handle at `POST /v1/revoke`. */
    suspend fun revoke(environment: PushRelayEnvironment, handle: String): Boolean = withContext(Dispatchers.IO) {
        val bodyJson = SheprdJson.encodeToString(RevokeBody.serializer(), RevokeBody(handle))
        val req = Request.Builder()
            .url(environment.url("/v1/revoke"))
            .post(bodyJson.toRequestBody(JSON_MEDIA))
            .build()
        runCatching {
            http.newCall(req).execute().use { it.isSuccessful }
        }.getOrDefault(false)
    }

    private fun fetchChallenge(environment: PushRelayEnvironment): String {
        val req = Request.Builder()
            .url(environment.url("/v1/challenge"))
            .post("".toRequestBody(JSON_MEDIA))
            .build()
        http.newCall(req).execute().use { res ->
            val raw = res.body?.string().orEmpty()
            if (!res.isSuccessful) {
                throw IllegalStateException("Could not obtain push relay challenge (HTTP ${res.code})")
            }
            return SheprdJson.decodeFromString(ChallengeReply.serializer(), raw).challenge
        }
    }

    /**
     * Generates a fresh EC P-256 key in `AndroidKeyStore` with `setAttestationChallenge(challengeHash)`,
     * reads its hardware-signed X.509 certificate chain, and deletes the temporary alias afterward.
     */
    private fun generateAttestedKeyChain(challengeHash: ByteArray): Pair<List<String>, String> {
        val alias = "sheprd_attest_${UUID.randomUUID()}"
        val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        try {
            generateKey(alias, challengeHash, strongBox = true)
        } catch (_: StrongBoxUnavailableException) {
            generateKey(alias, challengeHash, strongBox = false)
        } catch (_: Exception) {
            generateKey(alias, challengeHash, strongBox = false)
        }

        return try {
            val certs = ks.getCertificateChain(alias)
                ?.takeIf { it.size >= 2 }
                ?: throw IllegalStateException("Android Keystore did not return a certificate chain")
            val leafPub = certs[0].publicKey as? ECPublicKey
                ?: throw IllegalStateException("Attested leaf key is not EC P-256")
            val sec1 = uncompressedSec1(leafPub)
            val keyIdHash = MessageDigest.getInstance("SHA-256").digest(sec1)
            val chainB64 = certs.map { cert ->
                Base64.encodeToString(cert.encoded, Base64.NO_WRAP)
            }
            val keyIdB64 = Base64.encodeToString(keyIdHash, Base64.NO_WRAP)
            chainB64 to keyIdB64
        } finally {
            runCatching { ks.deleteEntry(alias) }
        }
    }

    private fun generateKey(alias: String, challengeHash: ByteArray, strongBox: Boolean) {
        val kpg = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, KEYSTORE_PROVIDER)
        val builder = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setAttestationChallenge(challengeHash)
        if (strongBox) {
            builder.setIsStrongBoxBacked(true)
        }
        kpg.initialize(builder.build())
        kpg.generateKeyPair()
    }

    private fun uncompressedSec1(pub: ECPublicKey): ByteArray {
        val x = toFixed32(pub.w.affineX)
        val y = toFixed32(pub.w.affineY)
        return ByteArray(65).apply {
            this[0] = 0x04
            x.copyInto(this, 1)
            y.copyInto(this, 33)
        }
    }

    private fun toFixed32(value: BigInteger): ByteArray {
        val raw = value.toByteArray()
        val out = ByteArray(32)
        when {
            raw.size == 32 -> raw.copyInto(out)
            raw.size < 32 -> raw.copyInto(out, 32 - raw.size)
            else -> raw.copyInto(out, startIndex = raw.size - 32, endIndex = raw.size)
        }
        return out
    }

    companion object {
        private const val KEYSTORE_PROVIDER = "AndroidKeyStore"
        private val JSON_MEDIA = "application/json; charset=utf-8".toMediaType()
    }
}
