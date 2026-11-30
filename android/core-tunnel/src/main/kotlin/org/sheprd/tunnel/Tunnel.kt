package org.sheprd.tunnel

import org.bouncycastle.crypto.digests.SHA256Digest
import org.bouncycastle.crypto.generators.HKDFBytesGenerator
import org.bouncycastle.crypto.params.HKDFParameters
import org.bouncycastle.crypto.params.X25519PrivateKeyParameters
import org.bouncycastle.crypto.params.X25519PublicKeyParameters
import org.bouncycastle.pqc.crypto.mlkem.MLKEMGenerator
import org.bouncycastle.pqc.crypto.mlkem.MLKEMParameters
import org.bouncycastle.pqc.crypto.mlkem.MLKEMPublicKeyParameters
import java.security.SecureRandom

/**
 * The end-to-end encrypted tunnel inside a relay stream (`crates/sheprd-tunnel`):
 * hybrid `Noise_IKpsk2_25519_ChaChaPoly_SHA256` + `ML-KEM-768` (FIPS 203).
 */
object Tunnel {
    const val VERSION: Byte = 1
    const val X25519_LENGTH = 32
    const val MLKEM_PUBLIC_LENGTH = 1_184
    const val MLKEM_CIPHERTEXT_LENGTH = 1_088
    const val IDENTITY_LENGTH = X25519_LENGTH + MLKEM_PUBLIC_LENGTH

    private val PROLOGUE_TAG = "sheprd-tunnel/v1\u0000".toByteArray(Charsets.UTF_8)
    private val FINGERPRINT_CONTEXT = "sheprd-tunnel/identity/v1\u0000".toByteArray(Charsets.UTF_8)
    private val PAIRING_SALT = "sheprd-tunnel/pairing/v1\u0000".toByteArray(Charsets.UTF_8)
    private val CODE_SALT = "sheprd-tunnel/pairing-code/v1\u0000".toByteArray(Charsets.UTF_8)

    sealed class Failure(message: String) : Exception(message) {
        class Identity : Failure("Invalid tunnel identity")
        class Malformed : Failure("Malformed tunnel message")
        class Handshake : Failure("Tunnel handshake failed")
        class Record : Failure("Tunnel record decryption failed")
        class FrameTooLong : Failure("Tunnel frame exceeds maximum length")
    }

    enum class Mode(val raw: Byte) {
        SESSION(1),
        PAIRING(2),
    }

    /**
     * A listener's public keys pinned at pairing: X25519 (32 bytes) + ML-KEM-768 (1184 bytes).
     */
    class Identity private constructor(
        val x25519: ByteArray,
        val mlkem: ByteArray,
    ) {
        val bytes: ByteArray get() = x25519 + mlkem

        /** The SHA-256 fingerprint carried in QR/relay metadata and bound into every prologue. */
        val fingerprint: ByteArray get() = Noise.sha256(FINGERPRINT_CONTEXT + x25519 + mlkem)

        override fun equals(other: Any?): Boolean =
            other is Identity && x25519.contentEquals(other.x25519) && mlkem.contentEquals(other.mlkem)

        override fun hashCode(): Int = 31 * x25519.contentHashCode() + mlkem.contentHashCode()

        companion object {
            fun fromBytes(bytes: ByteArray): Identity {
                if (bytes.size != IDENTITY_LENGTH) throw Failure.Identity()
                val x25519 = bytes.copyOfRange(0, X25519_LENGTH)
                val mlkem = bytes.copyOfRange(X25519_LENGTH, IDENTITY_LENGTH)
                try {
                    X25519PublicKeyParameters(x25519, 0)
                    MLKEMPublicKeyParameters(MLKEMParameters.ml_kem_768, mlkem)
                } catch (_: Exception) {
                    throw Failure.Identity()
                }
                return Identity(x25519, mlkem)
            }
        }
    }

    /** Raw 32-byte X25519 private key with derived public key. */
    class X25519KeyPair(privateKeyBytes: ByteArray) {
        private val priv: X25519PrivateKeyParameters = X25519PrivateKeyParameters(privateKeyBytes, 0)

        val privateBytes: ByteArray get() = priv.encoded
        val publicBytes: ByteArray get() = priv.generatePublicKey().encoded

        fun sharedSecret(remotePublicBytes: ByteArray): ByteArray {
            if (remotePublicBytes.size != X25519_LENGTH) throw Failure.Malformed()
            val remote = X25519PublicKeyParameters(remotePublicBytes, 0)
            val secret = ByteArray(X25519_LENGTH)
            priv.generateSecret(remote, secret, 0)
            return secret
        }

        companion object {
            fun generate(random: SecureRandom = SecureRandom()): X25519KeyPair {
                val priv = X25519PrivateKeyParameters(random)
                return X25519KeyPair(priv.encoded)
            }
        }
    }

    data class Encapsulation(val ciphertext: ByteArray, val shared: ByteArray) {
        override fun equals(other: Any?): Boolean =
            other is Encapsulation && ciphertext.contentEquals(other.ciphertext) && shared.contentEquals(other.shared)

        override fun hashCode(): Int = 31 * ciphertext.contentHashCode() + shared.contentHashCode()
    }

    fun prologue(mode: Mode, route: ByteArray, listener: ByteArray): ByteArray =
        PROLOGUE_TAG + byteArrayOf(VERSION, mode.raw) + route + listener

    fun pairingPsk(secret: ByteArray): ByteArray =
        hkdfSha256(ikm = secret, salt = PAIRING_SALT, info = "psk".toByteArray(Charsets.UTF_8), length = 32)

    fun pairingCode(handshakeHash: ByteArray): Long {
        val bytes = hkdfSha256(ikm = handshakeHash, salt = CODE_SALT, info = "code".toByteArray(Charsets.UTF_8), length = 4)
        var value = 0L
        for (b in bytes) {
            value = (value shl 8) or (b.toLong() and 0xFFL)
        }
        return value % 1_000_000L
    }

    internal fun hkdfSha256(ikm: ByteArray, salt: ByteArray, info: ByteArray, length: Int): ByteArray {
        val generator = HKDFBytesGenerator(SHA256Digest())
        generator.init(HKDFParameters(ikm, salt, info))
        val out = ByteArray(length)
        generator.generateBytes(out, 0, length)
        return out
    }

    /**
     * Dialer's side of the handshake between the first message and the listener's answer.
     */
    class Initiator private constructor(
        private val state: Noise.SymmetricState,
        private val ephemeral: X25519KeyPair,
        private val local: X25519KeyPair,
        private val psk: ByteArray,
    ) {
        /**
         * Processes the listener's answer (`<- e, ee, se, psk`) and returns
         * `(Transport, handshakeHash)`.
         */
        fun finish(answer: ByteArray): Pair<Transport, ByteArray> {
            if (answer.size < X25519_LENGTH + Noise.TAG_LENGTH) throw Failure.Malformed()
            val s = state.copy()
            val remoteEphemeral = answer.copyOfRange(0, X25519_LENGTH)
            s.mixHash(remoteEphemeral)
            s.mixKey(remoteEphemeral)
            s.mixKey(ephemeral.sharedSecret(remoteEphemeral))
            s.mixKey(local.sharedSecret(remoteEphemeral))
            s.mixKeyAndHash(psk)
            val payload = try {
                s.decryptAndHash(answer.copyOfRange(X25519_LENGTH, answer.size))
            } catch (_: Noise.Failure) {
                throw Failure.Handshake()
            }
            if (payload.size != 1 || payload[0] != VERSION) throw Failure.Malformed()
            val (send, receive) = s.split()
            return Transport(send, receive) to s.hash.copyOf()
        }

        companion object {
            fun session(
                local: X25519KeyPair,
                listener: Identity,
                route: ByteArray,
                ephemeral: X25519KeyPair = X25519KeyPair.generate(),
                encapsulate: ((ByteArray) -> Encapsulation)? = null,
            ): Pair<Initiator, ByteArray> {
                val encap = if (encapsulate != null) {
                    encapsulate(listener.mlkem)
                } else {
                    val pub = MLKEMPublicKeyParameters(MLKEMParameters.ml_kem_768, listener.mlkem)
                    val gen = MLKEMGenerator(SecureRandom())
                    val result = gen.generateEncapsulated(pub)
                    Encapsulation(ciphertext = result.encapsulation, shared = result.secret)
                }
                val prologue = prologue(Mode.SESSION, route, listener.fingerprint)
                return start(
                    local = local,
                    listenerX25519 = listener.x25519,
                    prologue = prologue,
                    ephemeral = ephemeral,
                    psk = encap.shared,
                    payload = byteArrayOf(VERSION) + encap.ciphertext,
                )
            }

            fun pairing(
                local: X25519KeyPair,
                listenerX25519: ByteArray,
                listenerFingerprint: ByteArray,
                route: ByteArray,
                secret: ByteArray,
                ephemeral: X25519KeyPair = X25519KeyPair.generate(),
            ): Pair<Initiator, ByteArray> {
                val prologue = prologue(Mode.PAIRING, route, listenerFingerprint)
                return start(
                    local = local,
                    listenerX25519 = listenerX25519,
                    prologue = prologue,
                    ephemeral = ephemeral,
                    psk = pairingPsk(secret),
                    payload = byteArrayOf(VERSION),
                )
            }

            private fun start(
                local: X25519KeyPair,
                listenerX25519: ByteArray,
                prologue: ByteArray,
                ephemeral: X25519KeyPair,
                psk: ByteArray,
                payload: ByteArray,
            ): Pair<Initiator, ByteArray> {
                val s = Noise.SymmetricState()
                s.mixHash(prologue)
                s.mixHash(listenerX25519)
                val ephPub = ephemeral.publicBytes
                s.mixHash(ephPub)
                // A PSK pattern also mixes `e` into the chaining key.
                s.mixKey(ephPub)
                s.mixKey(ephemeral.sharedSecret(listenerX25519))
                val encStatic = s.encryptAndHash(local.publicBytes)
                s.mixKey(local.sharedSecret(listenerX25519))
                val encPayload = s.encryptAndHash(payload)
                val firstMessage = ephPub + encStatic + encPayload
                return Initiator(s, ephemeral, local, psk.copyOf()) to firstMessage
            }
        }
    }

    /**
     * Padded, rekeyed transport records (`flags || length (u16 BE) || data || zeros`).
     */
    class Transport internal constructor(
        private val send: Noise.CipherState,
        private val receive: Noise.CipherState,
    ) {
        private var rekeyedAtMs: Long? = null
        private var sentCount: Long = 0

        sealed class Opened {
            data class Data(val bytes: ByteArray) : Opened() {
                override fun equals(other: Any?): Boolean = other is Data && bytes.contentEquals(other.bytes)
                override fun hashCode(): Int = bytes.contentHashCode()
            }

            data object Closed : Opened()
        }

        fun seal(data: ByteArray, nowMs: Long = System.currentTimeMillis()): ByteArray {
            if (data.size > MAX_DATA) throw Failure.FrameTooLong()
            val since = rekeyedAtMs ?: nowMs
            rekeyedAtMs = since
            val due = (sentCount + 1 >= REKEY_RECORDS) || (nowMs - since >= REKEY_AFTER_MS)
            val record = sealFlags(if (due) REKEY_FLAG else 0, data)
            if (due) {
                send.rekey()
                sentCount = 0
                rekeyedAtMs = nowMs
            } else {
                sentCount += 1
            }
            return record
        }

        fun sealClose(): ByteArray = sealFlags(CLOSE_FLAG, ByteArray(0))

        private fun sealFlags(flags: Byte, data: ByteArray): ByteArray {
            val padded = ((HEADER + data.size + PAD - 1) / PAD) * PAD
            val plain = ByteArray(padded)
            plain[0] = flags
            plain[1] = ((data.size shr 8) and 0xFF).toByte()
            plain[2] = (data.size and 0xFF).toByte()
            data.copyInto(plain, HEADER)
            return send.encrypt(plain, ByteArray(0))
        }

        fun open(record: ByteArray): Opened {
            if (record.size < Noise.TAG_LENGTH + PAD || record.size > 65_535) throw Failure.Malformed()
            val plain = try {
                receive.decrypt(record, ByteArray(0))
            } catch (_: Noise.Failure) {
                throw Failure.Record()
            }
            if (plain.size < HEADER || plain.size % PAD != 0) throw Failure.Malformed()
            val flags = plain[0].toInt() and 0xFF
            val length = ((plain[1].toInt() and 0xFF) shl 8) or (plain[2].toInt() and 0xFF)
            val restLen = plain.size - HEADER
            val allowedFlags = (REKEY_FLAG.toInt() or CLOSE_FLAG.toInt())
            if ((flags and allowedFlags.inv()) != 0 || length > restLen || length > MAX_DATA) {
                throw Failure.Malformed()
            }
            for (i in (HEADER + length) until plain.size) {
                if (plain[i] != 0.toByte()) throw Failure.Malformed()
            }
            if ((flags and CLOSE_FLAG.toInt()) != 0) return Opened.Closed
            val data = plain.copyOfRange(HEADER, HEADER + length)
            if ((flags and REKEY_FLAG.toInt()) != 0) receive.rekey()
            return Opened.Data(data)
        }

        companion object {
            const val PAD = 256
            const val MAX_DATA = 16 * 1024
            const val REKEY_RECORDS = 1L shl 20
            const val REKEY_AFTER_MS = 10L * 60L * 1000L
            private const val REKEY_FLAG: Byte = 0b01
            private const val CLOSE_FLAG: Byte = 0b10
            private const val HEADER = 3
        }
    }

    /** u16 big-endian length-prefixed framing on the relay byte stream. */
    object Frame {
        fun encode(message: ByteArray): ByteArray {
            if (message.size > 65_535) throw Failure.FrameTooLong()
            val out = ByteArray(2 + message.size)
            out[0] = ((message.size shr 8) and 0xFF).toByte()
            out[1] = (message.size and 0xFF).toByte()
            message.copyInto(out, 2)
            return out
        }

        class Decoder {
            private var buffer = ByteArray(0)

            fun push(bytes: ByteArray) {
                buffer += bytes
            }

            fun next(): ByteArray? {
                if (buffer.size < 2) return null
                val length = ((buffer[0].toInt() and 0xFF) shl 8) or (buffer[1].toInt() and 0xFF)
                if (buffer.size < 2 + length) return null
                val frame = buffer.copyOfRange(2, 2 + length)
                buffer = buffer.copyOfRange(2 + length, buffer.size)
                return frame
            }
        }
    }
}
