package org.sheprd.relay

import org.sheprd.model.Base64Url
import org.sheprd.model.RelayRecord
import org.sheprd.tunnel.Tunnel

/**
 * Caches active loopback [RelayProxy] instances per paired computer alongside the exact
 * [RelayRecord] used to build them. Whenever a computer's relay endpoints, route, or listener
 * identity changes (or relay is cleared), stale proxies are closed and fresh ones are created.
 *
 * The internal lock is strictly a leaf lock: [keysProvider] and [RelayProxy.close] are always
 * invoked outside the lock so callers with their own locks cannot deadlock with [close].
 */
class RelayProxyCache(
    private val proxyFactory: (
        endpoint: String,
        routeBytes: ByteArray,
        identity: Tunnel.Identity,
        dialKey: RelayProof.P256KeyPair,
        tunnelLocalKey: Tunnel.X25519KeyPair,
    ) -> RelayProxy = { endpoint, routeBytes, identity, dialKey, tunnelLocalKey ->
        RelayProxy(
            relayEndpoint = endpoint,
            routeBytes = routeBytes,
            listenerIdentity = identity,
            dialKey = dialKey,
            tunnelLocalKey = tunnelLocalKey,
        )
    },
) {
    private data class CachedEntry(
        val record: RelayRecord,
        val proxies: List<RelayProxy>,
    )

    private val entries = HashMap<String, CachedEntry>()
    private val deviceGenerations = HashMap<String, Long>()
    private var globalGeneration: Long = 0L

    fun originsFor(
        deviceId: String,
        record: RelayRecord?,
        keysProvider: () -> Pair<RelayProof.P256KeyPair, Tunnel.X25519KeyPair>?,
    ): List<String> {
        if (record == null || record.relays.isEmpty()) {
            close(deviceId)
            return emptyList()
        }

        val startGlobalGen: Long
        val startDeviceGen: Long
        synchronized(this) {
            val existing = entries[deviceId]
            if (existing != null && existing.record == record && existing.proxies.isNotEmpty()) {
                return existing.proxies.map { it.origin }
            }
            startGlobalGen = globalGeneration
            startDeviceGen = deviceGenerations[deviceId] ?: 0L
        }

        // Decode and load keys outside the cache lock so external locks (such as RelayManager)
        // never nest inside RelayProxyCache's lock.
        val routeBytes = Base64Url.decode(record.route)
        val identityBytes = Base64Url.decode(record.identity)
        val identity = identityBytes?.let { runCatching { Tunnel.Identity.fromBytes(it) }.getOrNull() }
        val keys = if (routeBytes != null && identity != null) keysProvider() else null
        if (routeBytes == null || identity == null || keys == null) {
            close(deviceId)
            return emptyList()
        }

        val toClose: List<RelayProxy>?
        val origins: List<String>
        synchronized(this) {
            // If close(deviceId) or closeAll() ran while keys were loading, do not resurrect proxies.
            if (globalGeneration != startGlobalGen || (deviceGenerations[deviceId] ?: 0L) != startDeviceGen) {
                return emptyList()
            }
            val existing = entries[deviceId]
            if (existing != null && existing.record == record && existing.proxies.isNotEmpty()) {
                return existing.proxies.map { it.origin }
            }
            val created = record.relays.mapNotNull { endpoint ->
                runCatching {
                    proxyFactory(endpoint, routeBytes, identity, keys.first, keys.second)
                }.getOrNull()
            }
            val previous = if (created.isNotEmpty()) {
                entries.put(deviceId, CachedEntry(record, created))
            } else {
                entries.remove(deviceId)
            }
            toClose = previous?.proxies
            origins = created.map { it.origin }
        }
        toClose?.forEach { it.close() }
        return origins
    }

    fun close(deviceId: String) {
        val removed = synchronized(this) {
            deviceGenerations[deviceId] = (deviceGenerations[deviceId] ?: 0L) + 1L
            entries.remove(deviceId)?.proxies
        }
        removed?.forEach { it.close() }
    }

    fun closeAll() {
        val snapshot = synchronized(this) {
            globalGeneration += 1L
            val list = entries.values.toList()
            entries.clear()
            list
        }
        snapshot.forEach { entry -> entry.proxies.forEach { it.close() } }
    }
}
