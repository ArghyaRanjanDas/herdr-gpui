package org.sheprd.remote.net

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import kotlinx.serialization.Serializable
import org.sheprd.model.ApiModels
import org.sheprd.model.Base64Url
import org.sheprd.model.Computer
import org.sheprd.model.RelayRecord
import org.sheprd.model.SheprdJson
import org.sheprd.relay.RelayProof
import org.sheprd.relay.RelayProxy
import org.sheprd.tunnel.Tunnel
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import java.util.concurrent.ConcurrentHashMap
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Manages per-computer Sheprd relay keys (P-256 dial key + X25519 tunnel key, encrypted at rest
 * with Android Keystore AES-256-GCM) and active local loopback [RelayProxy] connections so paired
 * computers remain reachable off-LAN through `Noise_IKpsk2` + `ML-KEM-768` relays.
 */
class RelayManager(private val context: Context) {
    private val keyFile = File(context.filesDir, "relay_keys.enc")
    private val rng = SecureRandom()
    private val activeProxies = ConcurrentHashMap<String, List<RelayProxy>>()

    @Serializable
    private data class StoredRelayPair(
        val dialPrivB64: String,
        val tunnelPrivB64: String,
    )

    @Serializable
    private data class StoredMap(
        val devices: Map<String, StoredRelayPair> = emptyMap(),
    )

    data class LocalRelayKeys(
        val dial: RelayProof.P256KeyPair,
        val tunnel: Tunnel.X25519KeyPair,
    ) {
        fun wirePublic(): ApiModels.RelayKeys = ApiModels.RelayKeys(
            dial = Base64Url.encode(dial.compressedPublicBytes),
            tunnel = Base64Url.encode(tunnel.publicBytes),
        )
    }

    /** Generates a fresh key pair for pairing (stored under the approved `device` id once approved). */
    fun createEphemeralKeys(): LocalRelayKeys {
        val dial = RelayProof.P256KeyPair.generate(rng)
        val tunnelPriv = ByteArray(Tunnel.X25519_LENGTH).also { rng.nextBytes(it) }
        return LocalRelayKeys(dial = dial, tunnel = Tunnel.X25519KeyPair(tunnelPriv))
    }

    @Synchronized
    fun saveKeys(deviceId: String, keys: LocalRelayKeys) {
        val map = loadOrCreate()
        val entry = StoredRelayPair(
            dialPrivB64 = Base64Url.encode(keys.dial.privateBytes),
            tunnelPrivB64 = Base64Url.encode(keys.tunnel.privateBytes),
        )
        persist(map.copy(devices = map.devices + (deviceId to entry)))
    }

    @Synchronized
    fun getOrCreateKeys(deviceId: String): LocalRelayKeys {
        val map = loadOrCreate()
        val existing = map.devices[deviceId]
        if (existing != null) {
            val dialBytes = Base64Url.decode(existing.dialPrivB64)
            val tunnelBytes = Base64Url.decode(existing.tunnelPrivB64)
            val dial = dialBytes?.let { RelayProof.P256KeyPair.fromRaw(it) }
            if (dial != null && tunnelBytes != null && tunnelBytes.size == Tunnel.X25519_LENGTH) {
                return LocalRelayKeys(dial = dial, tunnel = Tunnel.X25519KeyPair(tunnelBytes))
            }
        }
        val fresh = createEphemeralKeys()
        saveKeys(deviceId, fresh)
        return fresh
    }

    /**
     * Enrolls this phone's relay keys with the computer via `POST /api/relay` and fetches the
     * computer's `GET /api/relay` route/identity/endpoints so it stays reachable off-LAN.
     */
    suspend fun syncRelayEnrollment(
        computer: Computer,
        client: RemoteClient,
        bearer: String,
    ): RelayRecord? {
        val keys = runCatching { getOrCreateKeys(computer.device) }.getOrNull() ?: return null
        runCatching { client.enrollRelay(keys.wirePublic(), bearer) }
        val info = runCatching { client.relayInfo(bearer) }.getOrNull() ?: return null
        if (info.route.isBlank() || info.identity.isBlank() || info.relays.isEmpty()) return null
        return RelayRecord(
            route = info.route,
            identity = info.identity,
            relays = info.relays,
        )
    }

    /**
     * Returns loopback `https://127.0.0.1:<port>` proxy origins for every relay endpoint in
     * [computer.relay], starting proxies on demand and reusing them across reconnects.
     */
    fun proxyOrigins(computer: Computer): List<String> {
        val rec = computer.relay ?: return emptyList()
        if (rec.relays.isEmpty()) return emptyList()
        val existing = activeProxies[computer.device]
        if (existing != null && existing.isNotEmpty()) {
            return existing.map { it.origin }
        }
        val routeBytes = Base64Url.decode(rec.route) ?: return emptyList()
        val identityBytes = Base64Url.decode(rec.identity) ?: return emptyList()
        val identity = runCatching { Tunnel.Identity.fromBytes(identityBytes) }.getOrNull() ?: return emptyList()
        val keys = runCatching { getOrCreateKeys(computer.device) }.getOrNull() ?: return emptyList()

        val created = rec.relays.mapNotNull { endpoint ->
            runCatching {
                RelayProxy(
                    relayEndpoint = endpoint,
                    routeBytes = routeBytes,
                    listenerIdentity = identity,
                    dialKey = keys.dial,
                    tunnelLocalKey = keys.tunnel,
                )
            }.getOrNull()
        }
        if (created.isNotEmpty()) {
            activeProxies.put(computer.device, created)?.forEach { it.close() }
        }
        return created.map { it.origin }
    }

    fun closeProxies(deviceId: String) {
        activeProxies.remove(deviceId)?.forEach { it.close() }
    }

    fun closeAll() {
        val keys = activeProxies.keys.toList()
        keys.forEach { closeProxies(it) }
    }

    @Synchronized
    fun removeComputer(deviceId: String) {
        closeProxies(deviceId)
        if (!keyFile.exists()) return
        val map = runCatching { loadExisting() }.getOrNull() ?: return
        if (deviceId in map.devices) {
            runCatching { persist(map.copy(devices = map.devices - deviceId)) }
        }
    }

    private fun loadOrCreate(): StoredMap {
        if (keyFile.exists()) return loadExisting()
        val fresh = StoredMap()
        persist(fresh)
        return fresh
    }

    private fun loadExisting(): StoredMap {
        val bytes = keyFile.readBytes()
        val plaintext = unwrap(bytes)
        return SheprdJson.decodeFromString(StoredMap.serializer(), plaintext.decodeToString())
    }

    private fun persist(map: StoredMap) {
        val plaintext = SheprdJson.encodeToString(StoredMap.serializer(), map).encodeToByteArray()
        val wrapped = wrap(plaintext)
        val tmp = File(keyFile.parentFile, "${keyFile.name}.tmp")
        tmp.writeBytes(wrapped)
        if (!tmp.renameTo(keyFile)) {
            keyFile.writeBytes(wrapped)
            tmp.delete()
        }
    }

    private fun wrappingKey(): SecretKey {
        val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        return (ks.getKey(WRAP_KEY_ALIAS, null) as? SecretKey) ?: run {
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
        require(blob.size >= 3 && blob[0] == FORMAT_AES_GCM) { "Invalid relay keystore format" }
        val ivLen = blob[1].toInt() and 0xff
        require(blob.size > 2 + ivLen) { "Truncated relay keystore blob" }
        val iv = blob.copyOfRange(2, 2 + ivLen)
        val ct = blob.copyOfRange(2 + ivLen, blob.size)
        val key = wrappingKey()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv))
        return cipher.doFinal(ct)
    }

    companion object {
        private const val KEYSTORE_PROVIDER = "AndroidKeyStore"
        private const val WRAP_KEY_ALIAS = "sheprd_relay_wrap_v1"
        private const val FORMAT_AES_GCM: Byte = 1
    }
}
