package org.sheprd.relay

import org.bouncycastle.pqc.crypto.mlkem.MLKEMKeyGenerationParameters
import org.bouncycastle.pqc.crypto.mlkem.MLKEMKeyPairGenerator
import org.bouncycastle.pqc.crypto.mlkem.MLKEMParameters
import org.bouncycastle.pqc.crypto.mlkem.MLKEMPublicKeyParameters
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Base64Url
import org.sheprd.model.RelayRecord
import org.sheprd.tunnel.Tunnel
import java.security.SecureRandom
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

class RelayProxyCacheTest {
    private val rng = SecureRandom()

    private fun randomIdentityB64(): String {
        val x25519 = Tunnel.X25519KeyPair.generate(rng).publicBytes
        val gen = MLKEMKeyPairGenerator()
        gen.init(MLKEMKeyGenerationParameters(rng, MLKEMParameters.ml_kem_768))
        val mlkem = (gen.generateKeyPair().public as MLKEMPublicKeyParameters).encoded
        return Base64Url.encode(x25519 + mlkem)
    }

    private fun testKeys(): Pair<RelayProof.P256KeyPair, Tunnel.X25519KeyPair> =
        RelayProof.P256KeyPair.generate(rng) to Tunnel.X25519KeyPair.generate(rng)

    @Test
    fun reusesProxiesForUnchangedRecordAndRebuildsOnEndpointOrIdentityChange() {
        val createdEndpoints = mutableListOf<String>()
        val cache = RelayProxyCache { endpoint, routeBytes, identity, dialKey, tunnelKey ->
            createdEndpoints.add(endpoint)
            RelayProxy(endpoint, routeBytes, identity, dialKey, tunnelKey)
        }
        val keys = testKeys()
        val route1 = Base64Url.encode(ByteArray(32) { 1 })
        val id1 = randomIdentityB64()
        val id2 = randomIdentityB64()

        try {
            val rec1 = RelayRecord(route = route1, identity = id1, relays = listOf("https://r1.example"))
            val first = cache.originsFor("dev-1", rec1) { keys }
            val again = cache.originsFor("dev-1", rec1) { keys }
            assertEquals(1, first.size)
            assertEquals(first, again)
            assertEquals(listOf("https://r1.example"), createdEndpoints)

            val recMovedEndpoint = rec1.copy(relays = listOf("https://r2.example"))
            val moved = cache.originsFor("dev-1", recMovedEndpoint) { keys }
            assertEquals(1, moved.size)
            assertNotEquals(first, moved)
            assertEquals(listOf("https://r1.example", "https://r2.example"), createdEndpoints)

            val recRotatedIdentity = recMovedEndpoint.copy(identity = id2)
            val rotated = cache.originsFor("dev-1", recRotatedIdentity) { keys }
            assertEquals(1, rotated.size)
            assertNotEquals(moved, rotated)
            assertEquals(3, createdEndpoints.size)

            val cleared = cache.originsFor("dev-1", null) { keys }
            assertTrue(cleared.isEmpty())
        } finally {
            cache.closeAll()
        }
    }

    @Test
    fun concurrentCloseWhileLoadingKeysDoesNotDeadlockOrResurrectProxies() {
        val managerLock = Any()
        var proxyCreates = 0
        val cache = RelayProxyCache { endpoint, routeBytes, identity, dialKey, tunnelKey ->
            proxyCreates += 1
            RelayProxy(endpoint, routeBytes, identity, dialKey, tunnelKey)
        }
        val keys = testKeys()
        val rec = RelayRecord(
            route = Base64Url.encode(ByteArray(32) { 2 }),
            identity = randomIdentityB64(),
            relays = listOf("https://r1.example"),
        )
        val enteredKeysProvider = CountDownLatch(1)
        val closeCompleted = CountDownLatch(1)
        val reconnectDone = CountDownLatch(1)
        var originsResult: List<String>? = null

        try {
            // Thread 1 simulates background reconnect calling originsFor -> keysProvider (takes managerLock).
            val t1 = thread {
                originsResult = cache.originsFor("dev-race", rec) {
                    enteredKeysProvider.countDown()
                    assertTrue(closeCompleted.await(5, TimeUnit.SECONDS))
                    synchronized(managerLock) { keys }
                }
                reconnectDone.countDown()
            }

            // Thread 2 simulates Forget button: takes managerLock, then closes proxies.
            assertTrue(enteredKeysProvider.await(5, TimeUnit.SECONDS))
            synchronized(managerLock) {
                cache.close("dev-race")
            }
            closeCompleted.countDown()

            assertTrue("Reconnect thread must finish without deadlock", reconnectDone.await(5, TimeUnit.SECONDS))
            t1.join(5_000)
            assertEquals(emptyList<String>(), originsResult)
            assertEquals(0, proxyCreates)
        } finally {
            cache.closeAll()
        }
    }

    @Test
    fun olderCallPausedInKeysProviderDoesNotReplaceOrCloseNewerRelays() {
        val createdEndpoints = mutableListOf<String>()
        val cache = RelayProxyCache { endpoint, routeBytes, identity, dialKey, tunnelKey ->
            synchronized(createdEndpoints) { createdEndpoints.add(endpoint) }
            RelayProxy(endpoint, routeBytes, identity, dialKey, tunnelKey)
        }
        val keys = testKeys()
        val route = Base64Url.encode(ByteArray(32) { 3 })
        val id = randomIdentityB64()
        val olderRecord = RelayRecord(route = route, identity = id, relays = listOf("https://old.example"))
        val newerRecord = RelayRecord(route = route, identity = id, relays = listOf("https://new.example"))

        val olderEnteredKeys = CountDownLatch(1)
        val newerInstalled = CountDownLatch(1)
        val olderDone = CountDownLatch(1)
        var olderResult: List<String>? = null

        try {
            val olderThread = thread {
                olderResult = cache.originsFor("dev-overlap", olderRecord) {
                    olderEnteredKeys.countDown()
                    assertTrue(newerInstalled.await(5, TimeUnit.SECONDS))
                    keys
                }
                olderDone.countDown()
            }

            assertTrue(olderEnteredKeys.await(5, TimeUnit.SECONDS))
            val newerResult = cache.originsFor("dev-overlap", newerRecord) { keys }
            newerInstalled.countDown()

            assertTrue(olderDone.await(5, TimeUnit.SECONDS))
            olderThread.join(5_000)

            assertEquals(1, newerResult.size)
            // Older call must not build proxies for old.example or close/replace new.example's proxies.
            assertEquals(listOf("https://new.example"), createdEndpoints)
            assertEquals(newerResult, olderResult)
            // Subsequent call with newerRecord hits the still-open cached proxy without rebuilding.
            assertEquals(newerResult, cache.originsFor("dev-overlap", newerRecord) { keys })
            assertEquals(listOf("https://new.example"), createdEndpoints)
        } finally {
            cache.closeAll()
        }
    }
}
