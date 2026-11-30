package org.sheprd.model

import org.bouncycastle.asn1.x9.X9ECParameters
import org.bouncycastle.crypto.ec.CustomNamedCurves
import org.bouncycastle.crypto.digests.SHA256Digest
import org.bouncycastle.crypto.generators.HKDFBytesGenerator
import org.bouncycastle.crypto.params.HKDFParameters
import org.bouncycastle.math.ec.ECPoint
import org.bouncycastle.math.ec.FixedPointCombMultiplier
import java.math.BigInteger
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Pure-Kotlin P-256 ECDH + HKDF-SHA256 + AES-256-GCM sealing, byte-for-byte compatible
 * with `crates/sheprd-apns/src/seal.rs` and iOS `NotificationSeal.swift`:
 *
 *   sealed = ephemeral SEC1 point (65) || nonce (12) || AES-256-GCM(plaintext, aad = info) || tag (16)
 *   key    = HKDF-SHA256(salt = ephemeral_point || recipient_point, ikm = ECDH(x), info = info, len = 32)
 */
object NotificationSeal {
    val INFO: ByteArray = "herdr-remote-notify-v1".encodeToByteArray()
    val ADDRESSES_INFO: ByteArray = "herdr-remote-addresses-v1".encodeToByteArray()
    val HANDLE_INFO: ByteArray = "sheprd-relay-handle-v1".encodeToByteArray()
    val ACTIVITY_INFO: ByteArray = "sheprd-live-activity-v1".encodeToByteArray()

    const val POINT_LEN = 65
    const val NONCE_LEN = 12
    const val TAG_LEN = 16

    private val curve: X9ECParameters = CustomNamedCurves.getByName("secp256r1")
    private val rng = SecureRandom()

    class SealException(message: String, cause: Throwable? = null) : Exception(message, cause)

    /** A raw P-256 key-agreement pair (32-byte private scalar + 65-byte uncompressed SEC1 point). */
    data class P256KeyPair(
        val privateScalar: ByteArray,
        val publicSec1: ByteArray,
    ) {
        init {
            require(privateScalar.size == 32) { "P-256 private scalar must be 32 bytes" }
            require(publicSec1.size == POINT_LEN && publicSec1[0] == 0x04.toByte()) {
                "P-256 public key must be 65-byte uncompressed SEC1"
            }
        }

        val publicBase64Url: String get() = Base64Url.encode(publicSec1)
        val privateBase64Url: String get() = Base64Url.encode(privateScalar)

        fun agree(peerPublicSec1: ByteArray): ByteArray = ecdh(privateScalar, peerPublicSec1)

        override fun equals(other: Any?): Boolean =
            other is P256KeyPair &&
                privateScalar.contentEquals(other.privateScalar) &&
                publicSec1.contentEquals(other.publicSec1)

        override fun hashCode(): Int =
            31 * privateScalar.contentHashCode() + publicSec1.contentHashCode()

        companion object {
            fun generate(): P256KeyPair {
                val n = curve.n
                while (true) {
                    val bytes = ByteArray(32)
                    rng.nextBytes(bytes)
                    val d = BigInteger(1, bytes)
                    if (d >= BigInteger.ONE && d < n) {
                        return fromPrivateScalar(bytes)
                    }
                }
            }

            fun fromPrivateScalar(scalar32: ByteArray): P256KeyPair {
                require(scalar32.size == 32) { "P-256 private scalar must be 32 bytes" }
                val d = BigInteger(1, scalar32)
                require(d >= BigInteger.ONE && d < curve.n) { "Invalid P-256 private scalar" }
                val q: ECPoint = FixedPointCombMultiplier().multiply(curve.g, d).normalize()
                val sec1 = q.getEncoded(false)
                return P256KeyPair(scalar32.copyOf(), sec1)
            }
        }
    }

    /** Validates that [sec1] is a valid 65-byte uncompressed P-256 curve point. */
    fun isValidPublicPoint(sec1: ByteArray): Boolean {
        if (sec1.size != POINT_LEN || sec1[0] != 0x04.toByte()) return false
        return runCatching {
            val p = curve.curve.decodePoint(sec1).normalize()
            !p.isInfinity && p.isValid
        }.getOrDefault(false)
    }

    /** Computes the 32-byte raw ECDH shared X-coordinate on P-256. */
    fun ecdh(privateScalar32: ByteArray, peerPublicSec1: ByteArray): ByteArray {
        if (!isValidPublicPoint(peerPublicSec1)) throw SealException("Invalid peer P-256 point")
        val d = BigInteger(1, privateScalar32)
        if (d < BigInteger.ONE || d >= curve.n) throw SealException("Invalid P-256 private scalar")
        val peer = curve.curve.decodePoint(peerPublicSec1).normalize()
        val shared = peer.multiply(d).normalize()
        if (shared.isInfinity) throw SealException("Invalid ECDH point at infinity")
        return toFixed32(shared.affineXCoord.toBigInteger())
    }

    /** Seals [plaintext] to [recipientSec1] under [info]. Fixed [ephemeral] and [nonce] are for tests only. */
    fun seal(
        plaintext: ByteArray,
        recipientSec1: ByteArray,
        info: ByteArray = INFO,
        ephemeral: P256KeyPair = P256KeyPair.generate(),
        nonce: ByteArray = randomNonce(),
    ): ByteArray {
        if (!isValidPublicPoint(recipientSec1)) throw SealException("Invalid recipient P-256 point")
        if (nonce.size != NONCE_LEN) throw SealException("Nonce must be $NONCE_LEN bytes")
        val shared = ephemeral.agree(recipientSec1)
        val key = deriveKey(shared, ephemeral.publicSec1, recipientSec1, info)
        val ciphertext = aesGcmEncrypt(key, nonce, plaintext, info)
        return ByteArray(POINT_LEN + NONCE_LEN + ciphertext.size).apply {
            ephemeral.publicSec1.copyInto(this, 0)
            nonce.copyInto(this, POINT_LEN)
            ciphertext.copyInto(this, POINT_LEN + NONCE_LEN)
        }
    }

    /** Opens [sealed] using [recipientSec1] and an ECDH [agree] callback (supporting hardware Keystore keys). */
    fun open(
        sealed: ByteArray,
        recipientSec1: ByteArray,
        info: ByteArray = INFO,
        agree: (ephemeralPublicSec1: ByteArray) -> ByteArray,
    ): ByteArray {
        if (sealed.size < POINT_LEN + NONCE_LEN + TAG_LEN) {
            throw SealException("Sealed payload too short")
        }
        val ephemeralPoint = sealed.copyOfRange(0, POINT_LEN)
        if (!isValidPublicPoint(ephemeralPoint)) {
            throw SealException("Invalid ephemeral P-256 point")
        }
        val nonce = sealed.copyOfRange(POINT_LEN, POINT_LEN + NONCE_LEN)
        val ciphertextAndTag = sealed.copyOfRange(POINT_LEN + NONCE_LEN, sealed.size)
        val shared = try {
            agree(ephemeralPoint)
        } catch (e: Exception) {
            throw SealException("ECDH key agreement failed", e)
        }
        val key = deriveKey(shared, ephemeralPoint, recipientSec1, info)
        return aesGcmDecrypt(key, nonce, ciphertextAndTag, info)
    }

    /** Convenience overload for software P-256 private keys (e.g. unit tests or encrypted software store). */
    fun openWithPrivateKey(
        sealed: ByteArray,
        privateScalar32: ByteArray,
        info: ByteArray = INFO,
    ): ByteArray {
        val pair = P256KeyPair.fromPrivateScalar(privateScalar32)
        return open(sealed, pair.publicSec1, info) { eph -> pair.agree(eph) }
    }

    private fun deriveKey(
        shared: ByteArray,
        ephemeralPoint: ByteArray,
        recipientPoint: ByteArray,
        info: ByteArray,
    ): ByteArray {
        val salt = ByteArray(ephemeralPoint.size + recipientPoint.size).apply {
            ephemeralPoint.copyInto(this, 0)
            recipientPoint.copyInto(this, ephemeralPoint.size)
        }
        val hkdf = HKDFBytesGenerator(SHA256Digest())
        hkdf.init(HKDFParameters(shared, salt, info))
        val out = ByteArray(32)
        hkdf.generateBytes(out, 0, out.size)
        return out
    }

    private fun aesGcmEncrypt(
        key: ByteArray,
        nonce: ByteArray,
        plaintext: ByteArray,
        aad: ByteArray,
    ): ByteArray = try {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(128, nonce))
        cipher.updateAAD(aad)
        cipher.doFinal(plaintext)
    } catch (e: Exception) {
        throw SealException("AES-GCM seal failed", e)
    }

    private fun aesGcmDecrypt(
        key: ByteArray,
        nonce: ByteArray,
        ciphertextAndTag: ByteArray,
        aad: ByteArray,
    ): ByteArray = try {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(128, nonce))
        cipher.updateAAD(aad)
        cipher.doFinal(ciphertextAndTag)
    } catch (e: Exception) {
        throw SealException("AES-GCM open failed", e)
    }

    private fun randomNonce(): ByteArray = ByteArray(NONCE_LEN).also { rng.nextBytes(it) }

    private fun toFixed32(value: BigInteger): ByteArray {
        val raw = value.toByteArray()
        val out = ByteArray(32)
        when {
            raw.size == 32 -> raw.copyInto(out)
            raw.size < 32 -> raw.copyInto(out, destinationOffset = 32 - raw.size)
            else -> raw.copyInto(out, startIndex = raw.size - 32, endIndex = raw.size)
        }
        return out
    }
}
