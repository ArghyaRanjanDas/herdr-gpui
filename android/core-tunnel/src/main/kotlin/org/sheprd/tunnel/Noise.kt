package org.sheprd.tunnel

import org.bouncycastle.crypto.modes.ChaCha20Poly1305
import org.bouncycastle.crypto.params.AEADParameters
import org.bouncycastle.crypto.params.KeyParameter
import java.security.MessageDigest
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/**
 * Noise Protocol Framework (revision 34) primitives for
 * `Noise_IKpsk2_25519_ChaChaPoly_SHA256`, matching `crates/sheprd-tunnel`
 * and `ios/SheprdRemoteCore/Sources/SheprdTunnel/Noise.swift` byte for byte.
 */
internal object Noise {
    const val PROTOCOL_NAME = "Noise_IKpsk2_25519_ChaChaPoly_SHA256"
    const val TAG_LENGTH = 16

    sealed class Failure(message: String) : Exception(message) {
        class Decrypt : Failure("AEAD decryption failed")
        class NonceExhausted : Failure("Cipher nonce exhausted")
    }

    internal class CipherState(
        var key: ByteArray? = null,
        var nonce: ULong = 0uL,
    ) {
        fun copy(): CipherState = CipherState(key?.copyOf(), nonce)

        fun encrypt(plaintext: ByteArray, ad: ByteArray): ByteArray {
            val k = key ?: return plaintext.copyOf()
            if (nonce == ULong.MAX_VALUE) throw Failure.NonceExhausted()
            val out = seal(k, nonceBytes(nonce), plaintext, ad)
            nonce += 1uL
            return out
        }

        fun decrypt(ciphertext: ByteArray, ad: ByteArray): ByteArray {
            val k = key ?: return ciphertext.copyOf()
            if (nonce == ULong.MAX_VALUE) throw Failure.NonceExhausted()
            if (ciphertext.size < TAG_LENGTH) throw Failure.Decrypt()
            val out = try {
                open(k, nonceBytes(nonce), ciphertext, ad)
            } catch (_: Exception) {
                throw Failure.Decrypt()
            }
            nonce += 1uL
            return out
        }

        /**
         * `REKEY(k)`: the first 32 bytes of encrypting 32 zeros at `2^64 - 1`.
         * The counter carries on.
         */
        fun rekey() {
            val k = key ?: return
            val sealed = seal(k, nonceBytes(ULong.MAX_VALUE), ByteArray(32), ByteArray(0))
            key = sealed.copyOfRange(0, 32)
        }

        companion object {
            private fun nonceBytes(n: ULong): ByteArray {
                val out = ByteArray(12)
                var v = n
                for (i in 0 until 8) {
                    out[4 + i] = (v and 0xFFuL).toByte()
                    v = v shr 8
                }
                return out
            }

            private fun seal(key: ByteArray, nonce: ByteArray, plaintext: ByteArray, ad: ByteArray): ByteArray {
                val cipher = ChaCha20Poly1305()
                cipher.init(true, AEADParameters(KeyParameter(key), TAG_LENGTH * 8, nonce, ad))
                val out = ByteArray(cipher.getOutputSize(plaintext.size))
                val written = cipher.processBytes(plaintext, 0, plaintext.size, out, 0)
                val finalLen = cipher.doFinal(out, written)
                return out.copyOf(written + finalLen)
            }

            private fun open(key: ByteArray, nonce: ByteArray, ciphertext: ByteArray, ad: ByteArray): ByteArray {
                val cipher = ChaCha20Poly1305()
                cipher.init(false, AEADParameters(KeyParameter(key), TAG_LENGTH * 8, nonce, ad))
                val out = ByteArray(cipher.getOutputSize(ciphertext.size))
                val written = cipher.processBytes(ciphertext, 0, ciphertext.size, out, 0)
                val finalLen = cipher.doFinal(out, written)
                return out.copyOf(written + finalLen)
            }
        }
    }

    internal class SymmetricState(protocolName: String = PROTOCOL_NAME) {
        var chainingKey: ByteArray
        var hash: ByteArray
        var cipher: CipherState = CipherState()

        init {
            val name = protocolName.toByteArray(Charsets.UTF_8)
            hash = if (name.size <= 32) {
                ByteArray(32).also { name.copyInto(it) }
            } else {
                sha256(name)
            }
            chainingKey = hash.copyOf()
        }

        fun copy(): SymmetricState {
            val dup = SymmetricState()
            dup.chainingKey = chainingKey.copyOf()
            dup.hash = hash.copyOf()
            dup.cipher = cipher.copy()
            return dup
        }

        fun mixHash(data: ByteArray) {
            hash = sha256(hash + data)
        }

        fun mixKey(input: ByteArray) {
            val (ck, key) = hkdf2(chainingKey, input)
            chainingKey = ck
            cipher = CipherState(key)
        }

        fun mixKeyAndHash(input: ByteArray) {
            val outputs = hkdf(chainingKey, input, 3)
            chainingKey = outputs[0]
            mixHash(outputs[1])
            cipher = CipherState(outputs[2])
        }

        fun encryptAndHash(plaintext: ByteArray): ByteArray {
            val ciphertext = cipher.encrypt(plaintext, hash)
            mixHash(ciphertext)
            return ciphertext
        }

        fun decryptAndHash(ciphertext: ByteArray): ByteArray {
            val plaintext = cipher.decrypt(ciphertext, hash)
            mixHash(ciphertext)
            return plaintext
        }

        fun split(): Pair<CipherState, CipherState> {
            val (first, second) = hkdf2(chainingKey, ByteArray(0))
            return CipherState(first) to CipherState(second)
        }

        companion object {
            fun hkdf2(chainingKey: ByteArray, input: ByteArray): Pair<ByteArray, ByteArray> {
                val out = hkdf(chainingKey, input, 2)
                return out[0] to out[1]
            }

            fun hkdf(chainingKey: ByteArray, input: ByteArray, count: Int): List<ByteArray> {
                val temp = hmacSha256(chainingKey, input)
                val outputs = ArrayList<ByteArray>(count)
                var previous = ByteArray(0)
                for (index in 1..count) {
                    val block = previous + byteArrayOf(index.toByte())
                    previous = hmacSha256(temp, block)
                    outputs.add(previous)
                }
                return outputs
            }
        }
    }

    internal fun sha256(data: ByteArray): ByteArray =
        MessageDigest.getInstance("SHA-256").digest(data)

    internal fun hmacSha256(key: ByteArray, data: ByteArray): ByteArray {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(key, "HmacSHA256"))
        return mac.doFinal(data)
    }
}
