package org.sheprd.remote.push

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import org.sheprd.model.Base64Url
import org.sheprd.model.Computer
import org.sheprd.model.NotificationSeal
import org.sheprd.model.SealedAlert
import org.sheprd.model.SelfTestPush
import org.sheprd.model.SheprdJson
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Per-computer P-256 notification key store + phone's own key for [SelfTestPush].
 *
 * Each paired computer gets its own distinct P-256 key pair so that:
 * 1. One paired computer cannot spoof alerts for another (we verify `alert.computer`
 *    matches the paired computer's CA fingerprint whose key opened the ciphertext).
 * 2. Neither the push relay nor Google FCM can correlate two computers by key digest.
 *
 * Private key scalars are wrapped at rest with an Android Keystore AES-256-GCM key.
 */
class NotifyKeyStore(private val context: Context) {
    private val storeFile = File(context.filesDir, "notify_keys.enc")

    @Serializable
    private data class StoredKeys(
        val ownPrivateScalarB64: String,
        val computers: Map<String, String> = emptyMap(),
    )

    sealed class OpenedAlert {
        data class SelfTest(val opened: SelfTestPush.Opened) : OpenedAlert()
        data class ComputerAlert(val deviceId: String, val alert: SealedAlert) : OpenedAlert()
    }

    @Synchronized
    fun ownKeyPair(): NotificationSeal.P256KeyPair {
        val stored = loadOrCreate()
        val scalar = Base64Url.decode(stored.ownPrivateScalarB64)
            ?: return NotificationSeal.P256KeyPair.generate().also { fresh ->
                save(stored.copy(ownPrivateScalarB64 = fresh.privateBase64Url))
            }
        return NotificationSeal.P256KeyPair.fromPrivateScalar(scalar)
    }

    @Synchronized
    fun publicKeyBase64Url(deviceId: String): String {
        val stored = loadOrCreate()
        val existing = stored.computers[deviceId]?.let { Base64Url.decode(it) }
        if (existing != null && existing.size == 32) {
            return NotificationSeal.P256KeyPair.fromPrivateScalar(existing).publicBase64Url
        }
        val fresh = NotificationSeal.P256KeyPair.generate()
        save(stored.copy(computers = stored.computers + (deviceId to fresh.privateBase64Url)))
        return fresh.publicBase64Url
    }

    @Synchronized
    fun removeComputer(deviceId: String) {
        val stored = loadOrCreate()
        if (deviceId in stored.computers) {
            save(stored.copy(computers = stored.computers - deviceId))
        }
    }

    /**
     * Attempts to open [sealedBase64Url] with either the phone's own self-test key
     * or one of [pairedComputers]' keys, enforcing fingerprint binding so a computer
     * cannot impersonate another computer's alerts.
     */
    @Synchronized
    fun openSealedAlert(
        sealedBase64Url: String,
        pairedComputers: List<Computer>,
    ): OpenedAlert? {
        val stored = loadOrCreate()

        // 1. Try phone's own key for SelfTestPush (strictly validated as test-only)
        val own = ownKeyPair()
        val selfTest = runCatching {
            SelfTestPush.open(sealedBase64Url, own.publicSec1) { eph -> own.agree(eph) }
        }.getOrNull()
        if (selfTest != null) {
            return OpenedAlert.SelfTest(selfTest)
        }

        // 2. Try each paired computer's dedicated notify key
        for (pc in pairedComputers) {
            val scalarB64 = stored.computers[pc.device] ?: continue
            val scalar = Base64Url.decode(scalarB64) ?: continue
            val alert = runCatching {
                SealedAlert.openWithPrivateKey(sealedBase64Url, scalar)
            }.getOrNull() ?: continue

            // Reject spoofed computer id: must match the computer this key was handed to
            val expectedFp = pc.fingerprint.hex.uppercase()
            if (alert.computer.equals(expectedFp, ignoreCase = true)) {
                return OpenedAlert.ComputerAlert(pc.device, alert)
            }
        }
        return null
    }

    private fun loadOrCreate(): StoredKeys {
        val loaded = load()
        if (loaded != null) return loaded
        val fresh = StoredKeys(ownPrivateScalarB64 = NotificationSeal.P256KeyPair.generate().privateBase64Url)
        save(fresh)
        return fresh
    }

    private fun load(): StoredKeys? {
        if (!storeFile.exists()) return null
        return runCatching {
            val bytes = storeFile.readBytes()
            val plaintext = unwrap(bytes)
            SheprdJson.decodeFromString(StoredKeys.serializer(), plaintext.decodeToString())
        }.getOrNull()
    }

    private fun save(keys: StoredKeys) {
        runCatching {
            val plaintext = SheprdJson.encodeToString(StoredKeys.serializer(), keys).encodeToByteArray()
            val wrapped = wrap(plaintext)
            storeFile.writeBytes(wrapped)
        }
    }

    private fun wrappingKey(): SecretKey? = runCatching {
        val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        (ks.getKey(WRAP_KEY_ALIAS, null) as? SecretKey) ?: run {
            val kg = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE_PROVIDER)
            kg.init(
                KeyGenParameterSpec.Builder(
                    WRAP_KEY_ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            kg.generateKey()
        }
    }.getOrNull()

    private fun wrap(plaintext: ByteArray): ByteArray {
        val key = wrappingKey() ?: return byteArrayOf(0) + plaintext
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key)
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(plaintext)
        return byteArrayOf(1, iv.size.toByte()) + iv + ciphertext
    }

    private fun unwrap(blob: ByteArray): ByteArray {
        if (blob.isEmpty()) error("Empty notify keystore blob")
        return when (blob[0].toInt()) {
            0 -> blob.copyOfRange(1, blob.size)
            1 -> {
                val ivLen = blob[1].toInt() and 0xff
                val iv = blob.copyOfRange(2, 2 + ivLen)
                val ct = blob.copyOfRange(2 + ivLen, blob.size)
                val key = wrappingKey() ?: error("Keystore wrapping key unavailable")
                val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv))
                cipher.doFinal(ct)
            }
            else -> error("Unknown notify keystore format")
        }
    }

    companion object {
        private const val KEYSTORE_PROVIDER = "AndroidKeyStore"
        private const val WRAP_KEY_ALIAS = "sheprd_notify_wrap_v1"
    }
}
