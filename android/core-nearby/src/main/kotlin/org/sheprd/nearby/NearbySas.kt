package org.sheprd.nearby

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import org.bouncycastle.crypto.agreement.ECDHBasicAgreement
import org.bouncycastle.crypto.digests.SHA256Digest
import org.bouncycastle.crypto.ec.CustomNamedCurves
import org.bouncycastle.crypto.generators.HKDFBytesGenerator
import org.bouncycastle.crypto.params.ECDomainParameters
import org.bouncycastle.crypto.params.ECPrivateKeyParameters
import org.bouncycastle.crypto.params.ECPublicKeyParameters
import org.bouncycastle.crypto.params.HKDFParameters
import org.bouncycastle.util.BigIntegers
import org.sheprd.model.ApiModels
import org.sheprd.model.Base64Url
import org.sheprd.model.Fingerprint
import org.sheprd.model.SheprdJson
import java.math.BigInteger
import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Nearby pairing SAS commitment protocol (`docs/ios-app-plan.md`, "Nearby pairing, exactly"):
 * ECDH P-256 + SHA-256 commitment + HKDF-SHA256 + AES-256-GCM offer opening.
 */
class NearbySas private constructor(
    private val privateScalar: BigInteger,
    private val nonce: ByteArray,
) {
    @Serializable
    data class Hello(
        val session: String,
        val computer: String,
        val fingerprint: String,
        @SerialName("public_key") val publicKey: String,
        val commit: String,
    )

    @Serializable
    data class Reveal(
        val nonce: String,
        val sealed: String,
    )

    @Serializable
    data class Offer(
        val token: String,
        val origins: List<String>,
        val relay: ApiModels.RelayInfo? = null,
    )

    data class Result(
        val code: String,
        val offer: Offer,
        val fingerprint: Fingerprint,
        val computer: String,
    )

    sealed class Failure(message: String) : Exception(message) {
        class Format : Failure("Malformed nearby SAS payload")
        class Commit : Failure("Computer nonce does not match its commitment")
        class Sealed : Failure("Could not decrypt nearby pairing offer")
    }

    val publicKeyBytes: ByteArray by lazy {
        DOMAIN.g.multiply(privateScalar).normalize().getEncoded(false)
    }

    val publicKey: String get() = Base64Url.encode(publicKeyBytes)
    val nonceText: String get() = Base64Url.encode(nonce)

    fun finish(hello: Hello, reveal: Reveal): Result {
        val theirs = Base64Url.decode(hello.publicKey)?.takeIf { it.size == 65 } ?: throw Failure.Format()
        val commit = Base64Url.decode(hello.commit)?.takeIf { it.size == 32 } ?: throw Failure.Format()
        val theirNonce = Base64Url.decode(reveal.nonce)?.takeIf { it.size == 32 } ?: throw Failure.Format()
        val sealed = Base64Url.decode(reveal.sealed)?.takeIf { it.size > 12 + 16 } ?: throw Failure.Format()
        val fingerprint = Fingerprint.parse(hello.fingerprint) ?: throw Failure.Format()
        val theirPoint = try {
            DOMAIN.curve.decodePoint(theirs).normalize()
        } catch (_: Exception) {
            throw Failure.Format()
        }
        val mine = publicKeyBytes
        if (!commitment(theirs, mine, theirNonce).contentEquals(commit)) throw Failure.Commit()

        val transcript = mine + theirs + nonce + theirNonce + fingerprint.bytes
        val shared = try {
            val agreement = ECDHBasicAgreement()
            agreement.init(ECPrivateKeyParameters(privateScalar, DOMAIN))
            BigIntegers.asUnsignedByteArray(32, agreement.calculateAgreement(ECPublicKeyParameters(theirPoint, DOMAIN)))
        } catch (_: Exception) {
            throw Failure.Format()
        }

        val key = deriveKey(shared, transcript)
        val opened = try {
            val iv = sealed.copyOfRange(0, 12)
            val ctAndTag = sealed.copyOfRange(12, sealed.size)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(128, iv))
            cipher.updateAAD(KEY_LABEL)
            cipher.doFinal(ctAndTag)
        } catch (_: Exception) {
            throw Failure.Sealed()
        }

        val offer = try {
            SheprdJson.decodeFromString<Offer>(opened.decodeToString())
        } catch (_: Exception) {
            throw Failure.Sealed()
        }

        return Result(
            code = deriveCode(transcript),
            offer = offer,
            fingerprint = fingerprint,
            computer = hello.computer,
        )
    }

    companion object {
        const val BLE_SERVICE_UUID = "DD750B9A-9568-4FC3-B357-B7515AE46DED"
        const val BLE_INFO_CHAR_UUID = "820A3154-F1B2-47C2-B8BE-D89E812464A2"
        const val BLE_PAIR_CHAR_UUID = "8D5498FD-CFE2-4D2C-99E9-1FDBC2D83892"
        const val MDNS_SERVICE_TYPE = "_herdr-remote._tcp."

        private val COMMIT_LABEL = "herdr-sas-commit-v1".toByteArray(Charsets.UTF_8)
        private val CODE_LABEL = "herdr-sas-code-v1".toByteArray(Charsets.UTF_8)
        private val KEY_LABEL = "herdr-sas-key-v1".toByteArray(Charsets.UTF_8)

        private val CURVE = CustomNamedCurves.getByName("secp256r1")
        private val DOMAIN = ECDomainParameters(CURVE.curve, CURVE.g, CURVE.n, CURVE.h)

        fun create(random: SecureRandom = SecureRandom()): NearbySas {
            var d: BigInteger
            do {
                val raw = ByteArray(32).also { random.nextBytes(it) }
                d = BigInteger(1, raw)
            } while (d < BigInteger.ONE || d >= DOMAIN.n)
            val nonce = ByteArray(32).also { random.nextBytes(it) }
            return NearbySas(d, nonce)
        }

        internal fun fromFixed(privateKey32: ByteArray, nonce32: ByteArray): NearbySas =
            NearbySas(BigInteger(1, privateKey32), nonce32.copyOf())

        internal fun commitment(theirKey: ByteArray, myKey: ByteArray, theirNonce: ByteArray): ByteArray =
            sha256(COMMIT_LABEL + theirKey + myKey + theirNonce)

        internal fun deriveCode(transcript: ByteArray): String {
            val d = sha256(CODE_LABEL + transcript)
            val value = ((d[0].toLong() and 0xFF) shl 24) or
                ((d[1].toLong() and 0xFF) shl 16) or
                ((d[2].toLong() and 0xFF) shl 8) or
                (d[3].toLong() and 0xFF)
            return "%06d".format(value % 1_000_000L)
        }

        internal fun deriveKey(shared: ByteArray, transcript: ByteArray): ByteArray {
            val gen = HKDFBytesGenerator(SHA256Digest())
            gen.init(HKDFParameters(shared, sha256(transcript), KEY_LABEL))
            return ByteArray(32).also { gen.generateBytes(it, 0, 32) }
        }

        private fun sha256(data: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(data)
    }
}

/** 2-byte big-endian length framing for Bluetooth `pair` characteristic messages. */
object NearbyFraming {
    const val MAX_MESSAGE = 4096

    fun chunks(message: ByteArray, mtuChunkSize: Int): List<ByteArray> {
        val framed = ByteArray(2 + message.size)
        framed[0] = ((message.size shr 8) and 0xFF).toByte()
        framed[1] = (message.size and 0xFF).toByte()
        message.copyInto(framed, 2)
        val step = mtuChunkSize.coerceAtLeast(20)
        val out = ArrayList<ByteArray>()
        var offset = 0
        while (offset < framed.size) {
            val end = minOf(offset + step, framed.size)
            out.add(framed.copyOfRange(offset, end))
            offset = end
        }
        return out
    }

    sealed class Outcome {
        data object Partial : Outcome()
        data class Complete(val message: ByteArray) : Outcome() {
            override fun equals(other: Any?): Boolean = other is Complete && message.contentEquals(other.message)
            override fun hashCode(): Int = message.contentHashCode()
        }
        data object Invalid : Outcome()
    }

    class Reassembly {
        private var buffer = ByteArray(0)

        fun add(chunk: ByteArray): Outcome {
            buffer += chunk
            if (buffer.size < 2) return Outcome.Partial
            val len = ((buffer[0].toInt() and 0xFF) shl 8) or (buffer[1].toInt() and 0xFF)
            if (len > MAX_MESSAGE || buffer.size > len + 2) return Outcome.Invalid
            return if (buffer.size == len + 2) {
                Outcome.Complete(buffer.copyOfRange(2, buffer.size))
            } else {
                Outcome.Partial
            }
        }
    }
}

/** A computer advertising Sheprd remote control over mDNS or Bluetooth. */
data class NearbyComputer(
    val name: String,
    val fingerprintPrefix: String,
    val pairing: Boolean,
    val route: Route,
) {
    sealed class Route {
        data class Network(val host: String, val port: Int) : Route()
        data class Bluetooth(val address: String) : Route()
    }

    val id: String get() = "$fingerprintPrefix/$route"

    fun matches(fingerprint: Fingerprint): Boolean =
        fingerprintPrefix.isNotEmpty() && fingerprint.hex.startsWith(fingerprintPrefix.uppercase())

    companion object {
        fun fromTxt(record: Map<String, String>, name: String, route: Route): NearbyComputer? {
            if (record["v"] != "1") return null
            val prefix = record["fp"]?.uppercase() ?: return null
            if (prefix.length != 16 || !prefix.all { it in '0'..'9' || it in 'A'..'F' }) return null
            return NearbyComputer(
                name = name,
                fingerprintPrefix = prefix,
                pairing = record["pairing"] == "1",
                route = route,
            )
        }
    }
}
