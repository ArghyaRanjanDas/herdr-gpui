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
}
