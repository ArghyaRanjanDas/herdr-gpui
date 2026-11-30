package org.sheprd.remote.net

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import org.sheprd.model.Base64Url
import org.sheprd.model.Computer
import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.PKCS8EncodedKeySpec
import java.util.UUID

/**
 * Hardware-backed device identity key proving this Android device to a paired computer:
 * EC P-256 (`secp256r1`) in Android Keystore (StrongBox when available, else TEE,
 * with software fallback for environments without hardware keystore).
 *
 * Encodes public keys as 65-byte uncompressed SEC1 (`0x04 || X || Y`) base64url and
 * ECDSA SHA-256 signatures as 64-byte IEEE P1363 (`r || s`) base64url, matching
 * `crates/sheprd-remote-control` and `ios/SheprdRemote/DeviceKey.swift`.
 */
class DeviceKey(
    val kind: Computer.KeyKind,
    val keyRef: String,
    private val privateKey: PrivateKey,
    private val publicKey: ECPublicKey,
) {
    /** 65-byte uncompressed SEC1 public key (`0x04 || X || Y`) encoded as unpadded base64url. */
    val publicKeyBase64Url: String
        get() = Base64Url.encode(encodeSec1Uncompressed(publicKey))

    /** Signs [message] with ECDSA P-256 SHA-256 and returns 64-byte P1363 `r || s` base64url. */
    fun signBase64Url(message: ByteArray): String {
        val sig = Signature.getInstance("SHA256withECDSA")
        sig.initSign(privateKey)
        sig.update(message)
        val der = sig.sign()
        return Base64Url.encode(derToP1363(der))
    }

    companion object {
        private const val ANDROID_KEYSTORE = "AndroidKeyStore"

        fun create(): DeviceKey {
            val alias = "sheprd-device-${UUID.randomUUID()}"
            return try {
                createKeystoreKey(alias, strongBox = true)
            } catch (_: Exception) {
                try {
                    createKeystoreKey(alias, strongBox = false)
                } catch (_: Exception) {
                    createSoftwareKey()
                }
            }
        }

        fun load(computer: Computer): DeviceKey = when (computer.keyKind) {
            Computer.KeyKind.HARDWARE_KEYSTORE -> {
                val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
                val entry = ks.getEntry(computer.keyRef, null) as? KeyStore.PrivateKeyEntry
                    ?: error("Keystore key ${computer.keyRef} missing")
                DeviceKey(
                    kind = Computer.KeyKind.HARDWARE_KEYSTORE,
                    keyRef = computer.keyRef,
                    privateKey = entry.privateKey,
                    publicKey = entry.certificate.publicKey as ECPublicKey,
                )
            }

            Computer.KeyKind.SOFTWARE -> {
                val pkcs8 = Base64Url.decode(computer.keyRef) ?: error("Invalid software key encoding")
                val kf = KeyFactory.getInstance("EC")
                val priv = kf.generatePrivate(PKCS8EncodedKeySpec(pkcs8))
                // Re-derive public key via BouncyCastle when loading software key
                val bcSpec = org.bouncycastle.jce.ECNamedCurveTable.getParameterSpec("secp256r1")
                val ecPriv = priv as java.security.interfaces.ECPrivateKey
                val q = bcSpec.g.multiply(ecPriv.s).normalize()
                val pubSpec = java.security.spec.ECPublicKeySpec(
                    java.security.spec.ECPoint(q.affineXCoord.toBigInteger(), q.affineYCoord.toBigInteger()),
                    ecPriv.params,
                )
                val pub = kf.generatePublic(pubSpec) as ECPublicKey
                DeviceKey(Computer.KeyKind.SOFTWARE, computer.keyRef, priv, pub)
            }
        }

        fun delete(computer: Computer) {
            if (computer.keyKind != Computer.KeyKind.HARDWARE_KEYSTORE || computer.keyRef.isEmpty()) return
            try {
                val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
                if (ks.containsAlias(computer.keyRef)) ks.deleteEntry(computer.keyRef)
            } catch (_: Exception) {
            }
        }

        private fun createKeystoreKey(alias: String, strongBox: Boolean): DeviceKey {
            val kpg = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, ANDROID_KEYSTORE)
            val builder = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
                .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_SHA256)
                .setUserAuthenticationRequired(false)
            if (strongBox && android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.P) {
                builder.setIsStrongBoxBacked(true)
            }
            kpg.initialize(builder.build())
            val kp = kpg.generateKeyPair()
            return DeviceKey(
                kind = Computer.KeyKind.HARDWARE_KEYSTORE,
                keyRef = alias,
                privateKey = kp.private,
                publicKey = kp.public as ECPublicKey,
            )
        }

        private fun createSoftwareKey(): DeviceKey {
            val kpg = KeyPairGenerator.getInstance("EC")
            kpg.initialize(ECGenParameterSpec("secp256r1"))
            val kp = kpg.generateKeyPair()
            val ref = Base64Url.encode(kp.private.encoded)
            return DeviceKey(
                kind = Computer.KeyKind.SOFTWARE,
                keyRef = ref,
                privateKey = kp.private,
                publicKey = kp.public as ECPublicKey,
            )
        }

        internal fun encodeSec1Uncompressed(pub: ECPublicKey): ByteArray {
            val x = toFixed32(pub.w.affineX)
            val y = toFixed32(pub.w.affineY)
            return byteArrayOf(0x04) + x + y
        }

        /** Converts ASN.1 DER ECDSA signature (`SEQUENCE { INTEGER r, INTEGER s }`) to 64-byte `r || s`. */
        internal fun derToP1363(der: ByteArray): ByteArray {
            if (der.size < 8 || der[0] != 0x30.toByte()) error("Invalid DER ECDSA signature")
            var offset = 2
            if ((der[1].toInt() and 0x80) != 0) offset += (der[1].toInt() and 0x7F)
            if (der[offset] != 0x02.toByte()) error("Missing r INTEGER")
            val rLen = der[offset + 1].toInt() and 0xFF
            val rBytes = der.copyOfRange(offset + 2, offset + 2 + rLen)
            offset += 2 + rLen
            if (der[offset] != 0x02.toByte()) error("Missing s INTEGER")
            val sLen = der[offset + 1].toInt() and 0xFF
            val sBytes = der.copyOfRange(offset + 2, offset + 2 + sLen)
            return toFixed32(BigInteger(1, rBytes)) + toFixed32(BigInteger(1, sBytes))
        }

        private fun toFixed32(value: BigInteger): ByteArray {
            val raw = value.toByteArray()
            return when {
                raw.size == 32 -> raw
                raw.size > 32 -> raw.copyOfRange(raw.size - 32, raw.size)
                else -> ByteArray(32).also { raw.copyInto(it, destinationOffset = 32 - raw.size) }
            }
        }
    }
}
