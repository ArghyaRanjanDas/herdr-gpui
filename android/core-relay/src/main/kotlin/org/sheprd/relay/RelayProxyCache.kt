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
 * Per-device close and replacement generations prevent stale overlapping calls from resurrecting
 * closed proxies or overwriting newer relay entries.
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
    private val deviceCloseGenerations = HashMap<String, Long>()
    private val deviceEntryGenerations = HashMap<String, Long>()
    private var globalCloseGeneration: Long = 0L

    fun originsFor(
        deviceId: String,
        record: RelayRecord?,
        keysProvider: () -> Pair<RelayProof.P256KeyPair, Tunnel.X25519KeyPair>?,
    ): List<String> {
        if (record == null || record.relays.isEmpty()) {
            close(deviceId)
            return emptyList()
        }

        val startGlobalCloseGen: Long
        val startDeviceCloseGen: Long
        val startDeviceEntryGen: Long
        synchronized(this) {
            val existing = entries[deviceId]
            if (existing != null && existing.record == record && existing.proxies.isNotEmpty()) {
                return existing.proxies.map { it.origin }
            }
            startGlobalCloseGen = globalCloseGeneration
            startDeviceCloseGen = deviceCloseGenerations[deviceId] ?: 0L
            startDeviceEntryGen = deviceEntryGenerations[deviceId] ?: 0L
        }

        // Decode and load keys outside the cache lock so external locks (such as RelayManager)
        // never nest inside RelayProxyCache's lock.
        val routeBytes = Base64Url.decode(record.route)
        val identityBytes = Base64Url.decode(record.identity)
        val identity = identityBytes?.let { runCatching { Tunnel.Identity.fromBytes(it) }.getOrNull() }
        val keys = if (routeBytes != null && identity != null) keysProvider() else null
        if (routeBytes == null || identity == null || keys == null) {
            val staleToClose = synchronized(this) {
                if (globalCloseGeneration == startGlobalCloseGen &&
                    (deviceCloseGenerations[deviceId] ?: 0L) == startDeviceCloseGen &&
                    (deviceEntryGenerations[deviceId] ?: 0L) == startDeviceEntryGen
                ) {
                    deviceEntryGenerations[deviceId] = startDeviceEntryGen + 1L
                    entries.remove(deviceId)?.proxies
                } else {
                    null
                }
            }
            staleToClose?.forEach { it.close() }
            return emptyList()
        }

        val toClose: List<RelayProxy>?
        val origins: List<String>
        synchronized(this) {
            // If close(deviceId) or closeAll() ran while keys were loading, do not resurrect proxies.
            if (globalCloseGeneration != startGlobalCloseGen ||
                (deviceCloseGenerations[deviceId] ?: 0L) != startDeviceCloseGen
            ) {
                return emptyList()
            }
            val existing = entries[deviceId]
            if (existing != null && existing.record == record && existing.proxies.isNotEmpty()) {
                return existing.proxies.map { it.origin }
            }
            // If another call already replaced this device's entry while keys were loading,
            // reject this older build rather than overwriting and closing the newer proxies.
            if ((deviceEntryGenerations[deviceId] ?: 0L) != startDeviceEntryGen) {
                return existing?.proxies?.map { it.origin }.orEmpty()
            }
            val created = record.relays.mapNotNull { endpoint ->
                runCatching {
                    proxyFactory(endpoint, routeBytes, identity, keys.first, keys.second)
                }.getOrNull()
            }
            deviceEntryGenerations[deviceId] = startDeviceEntryGen + 1L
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
            deviceCloseGenerations[deviceId] = (deviceCloseGenerations[deviceId] ?: 0L) + 1L
            deviceEntryGenerations[deviceId] = (deviceEntryGenerations[deviceId] ?: 0L) + 1L
            entries.remove(deviceId)?.proxies
        }
        removed?.forEach { it.close() }
    }

    fun closeAll() {
        val snapshot = synchronized(this) {
            globalCloseGeneration += 1L
            val list = entries.values.toList()
            entries.clear()
            list
        }
        snapshot.forEach { entry -> entry.proxies.forEach { it.close() } }
    }
}
