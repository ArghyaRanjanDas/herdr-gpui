package org.sheprd.nearby

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertThrows
import org.junit.Test
import org.sheprd.model.Base64Url
import org.sheprd.model.SheprdJson
import java.io.File

class NearbyVectorTests {
    @Serializable
    data class SessionVector(
        val code: String,
        val commit: String,
        @SerialName("daemon_nonce") val daemonNonce: String,
        @SerialName("daemon_public_key") val daemonPublicKey: String,
        val fingerprint: String,
        @SerialName("phone_nonce") val phoneNonce: String,
        @SerialName("phone_private_key") val phonePrivateKey: String,
        @SerialName("phone_public_key") val phonePublicKey: String,
        val sealed: String,
    )

    private fun fixture(name: String): File {
        val candidates = listOf(
            File("../../ios/SheprdRemoteCore/Tests/SheprdNearbyTests/Fixtures/nearby/$name.json"),
            File("../ios/SheprdRemoteCore/Tests/SheprdNearbyTests/Fixtures/nearby/$name.json"),
            File("ios/SheprdRemoteCore/Tests/SheprdNearbyTests/Fixtures/nearby/$name.json"),
        )
        return candidates.firstOrNull { it.exists() } ?: error("Fixture $name.json not found")
    }

    @Test
    fun sasExchangeMatchesRustVectorByteForByte() {
        val v = SheprdJson.decodeFromString<SessionVector>(fixture("session").readText())
        val sas = NearbySas.fromFixed(
            privateKey32 = Base64Url.decode(v.phonePrivateKey)!!,
            nonce32 = Base64Url.decode(v.phoneNonce)!!,
        )
        assertEquals(v.phonePublicKey, sas.publicKey)
        val result = sas.finish(
            hello = NearbySas.Hello(
                session = "sess-1",
                computer = "MacBook Pro",
                fingerprint = v.fingerprint,
                publicKey = v.daemonPublicKey,
                commit = v.commit,
            ),
            reveal = NearbySas.Reveal(
                nonce = v.daemonNonce,
                sealed = v.sealed,
            ),
        )
        assertEquals(v.code, result.code)
        assertEquals(2, result.offer.origins.size)
        assertEquals("https://192.168.1.20:7443", result.offer.origins[0])
    }

    @Test
    fun badCommitmentIsRefused() {
        val v = SheprdJson.decodeFromString<SessionVector>(fixture("session").readText())
        val sas = NearbySas.fromFixed(
            privateKey32 = Base64Url.decode(v.phonePrivateKey)!!,
            nonce32 = Base64Url.decode(v.phoneNonce)!!,
        )
        assertThrows(NearbySas.Failure.Commit::class.java) {
            sas.finish(
                hello = NearbySas.Hello("s", "Mac", v.fingerprint, v.daemonPublicKey, Base64Url.encode(ByteArray(32))),
                reveal = NearbySas.Reveal(v.daemonNonce, v.sealed),
            )
        }
    }

    @Test
    fun bleFramingChunksAndReassembles() {
        val payload = "{\"type\":\"start\",\"public_key\":\"abc\"}".toByteArray()
        val chunks = NearbyFraming.chunks(payload, mtuChunkSize = 20)
        val reassembly = NearbyFraming.Reassembly()
        var last: NearbyFraming.Outcome = NearbyFraming.Outcome.Partial
        for (c in chunks) last = reassembly.add(c)
        assertEquals(NearbyFraming.Outcome.Complete(payload), last)
    }

    @Test
    fun txtRecordParsing() {
        val pc = NearbyComputer.fromTxt(
            mapOf("v" to "1", "fp" to "0123456789abcdef", "pairing" to "1"),
            name = "Studio",
            route = NearbyComputer.Route.Network("192.168.1.10", 7543),
        )
        assertNotNull(pc)
        assertEquals("0123456789ABCDEF", pc!!.fingerprintPrefix)
        assertArrayEquals(byteArrayOf(), ByteArray(0))
    }
}
