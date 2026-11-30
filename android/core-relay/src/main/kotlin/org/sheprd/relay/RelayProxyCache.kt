package org.sheprd.relay

import org.sheprd.model.Base64Url
import org.sheprd.model.RelayRecord
import org.sheprd.tunnel.Tunnel

/**
 * Caches active loopback [RelayProxy] instances per paired computer alongside the exact
 * [RelayRecord] used to build them. Whenever a computer's relay endpoints, route, or listener
 * identity changes (or relay is cleared), stale proxies are closed and fresh ones are created.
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

    @Synchronized
    fun originsFor(
        deviceId: String,
        record: RelayRecord?,
        keysProvider: () -> Pair<RelayProof.P256KeyPair, Tunnel.X25519KeyPair>?,
    ): List<String> {
        if (record == null || record.relays.isEmpty()) {
            closeDeviceLocked(deviceId)
            return emptyList()
        }
        val existing = entries[deviceId]
        if (existing != null && existing.record == record && existing.proxies.isNotEmpty()) {
            return existing.proxies.map { it.origin }
        }

        val routeBytes = Base64Url.decode(record.route)
        val identityBytes = Base64Url.decode(record.identity)
        val identity = identityBytes?.let { runCatching { Tunnel.Identity.fromBytes(it) }.getOrNull() }
        val keys = if (routeBytes != null && identity != null) keysProvider() else null
        if (routeBytes == null || identity == null || keys == null) {
            closeDeviceLocked(deviceId)
            return emptyList()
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
        previous?.proxies?.forEach { it.close() }
        return created.map { it.origin }
    }

    @Synchronized
    fun close(deviceId: String) {
        closeDeviceLocked(deviceId)
    }

    @Synchronized
    fun closeAll() {
        val snapshot = entries.values.toList()
        entries.clear()
        snapshot.forEach { entry -> entry.proxies.forEach { it.close() } }
    }

    private fun closeDeviceLocked(deviceId: String) {
        entries.remove(deviceId)?.proxies?.forEach { it.close() }
    }
}
