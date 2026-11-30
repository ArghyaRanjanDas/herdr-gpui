package org.sheprd.remote.push

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import kotlinx.serialization.Serializable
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
 * Private key scalars are always encrypted at rest with an Android Keystore AES-256-GCM key.
 * If the Keystore or file read fails while `notify_keys.enc` already exists, the existing
 * file is preserved (never overwritten with fresh keys) and the failure is surfaced.
 */
class NotifyKeyStore(private val context: Context) {
    private val storeFile = File(context.filesDir, "notify_keys.enc")

    class KeyStoreStorageException(message: String, cause: Throwable? = null) : Exception(message, cause)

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
            ?.takeIf { it.size == 32 }
            ?: throw KeyStoreStorageException("Corrupted own notification key")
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
        if (!storeFile.exists()) return
        val stored = runCatching { loadExisting() }.getOrNull() ?: return
        if (deviceId in stored.computers) {
            runCatching { save(stored.copy(computers = stored.computers - deviceId)) }
        }
    }

    /**
     * Attempts to open [sealedBase64Url] with either the phone's own self-test key
     * or one of [pairedComputers]' keys, enforcing fingerprint binding so a computer
     * cannot impersonate another computer's alerts. Never overwrites the key file on read error.
     */
    @Synchronized
    fun openSealedAlert(
        sealedBase64Url: String,
        pairedComputers: List<Computer>,
    ): OpenedAlert? {
        if (!storeFile.exists()) return null
        val stored = runCatching { loadExisting() }.getOrNull() ?: return null

        // 1. Try phone's own key for SelfTestPush (strictly validated as test-only)
        val ownScalar = Base64Url.decode(stored.ownPrivateScalarB64)?.takeIf { it.size == 32 }
        if (ownScalar != null) {
            val own = NotificationSeal.P256KeyPair.fromPrivateScalar(ownScalar)
            val selfTest = runCatching {
                SelfTestPush.open(sealedBase64Url, own.publicSec1) { eph -> own.agree(eph) }
            }.getOrNull()
            if (selfTest != null) {
                return OpenedAlert.SelfTest(selfTest)
            }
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
        if (storeFile.exists()) {
            return loadExisting()
        }
        val fresh = StoredKeys(ownPrivateScalarB64 = NotificationSeal.P256KeyPair.generate().privateBase64Url)
        save(fresh)
        return fresh
    }

    private fun loadExisting(): StoredKeys = try {
        val bytes = storeFile.readBytes()
        val plaintext = unwrap(bytes)
        SheprdJson.decodeFromString(StoredKeys.serializer(), plaintext.decodeToString())
    } catch (e: Exception) {
        throw KeyStoreStorageException("Could not read encrypted notification keys", e)
    }

    private fun save(keys: StoredKeys) {
        val plaintext = SheprdJson.encodeToString(StoredKeys.serializer(), keys).encodeToByteArray()
        val wrapped = wrap(plaintext)
        val tmp = File(storeFile.parentFile, "${storeFile.name}.tmp")
        tmp.writeBytes(wrapped)
        if (!tmp.renameTo(storeFile)) {
            storeFile.writeBytes(wrapped)
            tmp.delete()
        }
    }

    private fun wrappingKey(): SecretKey = try {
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
    } catch (e: Exception) {
        throw KeyStoreStorageException("Android Keystore wrapping key unavailable", e)
    }

    private fun wrap(plaintext: ByteArray): ByteArray {
        val key = wrappingKey()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key)
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(plaintext)
        return byteArrayOf(FORMAT_AES_GCM, iv.size.toByte()) + iv + ciphertext
    }

    private fun unwrap(blob: ByteArray): ByteArray {
        if (blob.size < 3 || blob[0] != FORMAT_AES_GCM) {
            throw KeyStoreStorageException("Invalid encrypted notification key format")
        }
        val ivLen = blob[1].toInt() and 0xff
        if (blob.size <= 2 + ivLen) {
            throw KeyStoreStorageException("Truncated encrypted notification key blob")
        }
        val iv = blob.copyOfRange(2, 2 + ivLen)
        val ct = blob.copyOfRange(2 + ivLen, blob.size)
        val key = wrappingKey()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv))
        return cipher.doFinal(ct)
    }

    companion object {
        private const val KEYSTORE_PROVIDER = "AndroidKeyStore"
        private const val WRAP_KEY_ALIAS = "sheprd_notify_wrap_v1"
        private const val FORMAT_AES_GCM: Byte = 1
    }
}
