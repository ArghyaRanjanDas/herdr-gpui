package org.sheprd.tunnel

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import java.io.File

class TunnelVectorTests {
    @Serializable
    data class Record(
        val from: String,
        val data: String? = null,
        val close: Boolean? = null,
        val record: String,
    )

    @Serializable
    data class SessionVector(
        val protocol: String,
        @SerialName("dialer_static") val dialerStatic: String,
        @SerialName("dialer_public") val dialerPublic: String,
        @SerialName("dialer_ephemeral") val dialerEphemeral: String,
        @SerialName("listener_mlkem_seed") val listenerMlkemSeed: String,
        @SerialName("listener_identity") val listenerIdentity: String,
        @SerialName("listener_fingerprint") val listenerFingerprint: String,
        val route: String,
        val prologue: String,
        @SerialName("mlkem_ciphertext") val mlkemCiphertext: String,
        @SerialName("mlkem_shared") val mlkemShared: String,
        val first: String,
        val answer: String,
        @SerialName("handshake_hash") val handshakeHash: String,
        val records: List<Record>,
    )

    @Serializable
    data class PairingVector(
        @SerialName("dialer_static") val dialerStatic: String,
        @SerialName("dialer_ephemeral") val dialerEphemeral: String,
        @SerialName("listener_public") val listenerPublic: String,
        @SerialName("listener_fingerprint") val listenerFingerprint: String,
        val route: String,
        val secret: String,
        val psk: String,
        val prologue: String,
        val first: String,
        val answer: String,
        @SerialName("handshake_hash") val handshakeHash: String,
        val code: Long,
        val records: List<Record>,
    )

    private val json = Json { ignoreUnknownKeys = true }

    private fun fixtureFile(name: String): File {
        val candidates = listOf(
            File("../../ios/SheprdRemoteCore/Tests/SheprdTunnelTests/Fixtures/tunnel/$name.json"),
            File("../ios/SheprdRemoteCore/Tests/SheprdTunnelTests/Fixtures/tunnel/$name.json"),
            File("ios/SheprdRemoteCore/Tests/SheprdTunnelTests/Fixtures/tunnel/$name.json"),
        )
        return candidates.firstOrNull { it.exists() }
            ?: error("Fixture $name.json not found from ${File(".").absolutePath}")
    }

    private fun hex(text: String): ByteArray =
        ByteArray(text.length / 2) { i -> text.substring(i * 2, i * 2 + 2).toInt(16).toByte() }

    private fun replay(records: List<Record>, transport: Tunnel.Transport) {
        val startMs = 1_800_000_000_000L
        var sealed = 0
        for (rec in records) {
            val expected = hex(rec.record)
            if (rec.close == true) {
                assertArrayEquals(expected, transport.sealClose())
                continue
            }
            val data = hex(requireNotNull(rec.data))
            if (rec.from == "dialer") {
                val at = if (sealed >= 2) startMs + Tunnel.Transport.REKEY_AFTER_MS else startMs
                assertArrayEquals(expected, transport.seal(data, nowMs = at))
                sealed += 1
            } else {
                assertEquals(Tunnel.Transport.Opened.Data(data), transport.open(expected))
            }
        }
    }

    @Test
    fun sessionMatchesDaemonByteForByte() {
        val v = json.decodeFromString<SessionVector>(fixtureFile("session").readText())
        assertEquals(Noise.PROTOCOL_NAME, v.protocol)
        val identity = Tunnel.Identity.fromBytes(hex(v.listenerIdentity))
        assertArrayEquals(hex(v.listenerFingerprint), identity.fingerprint)
        val local = Tunnel.X25519KeyPair(hex(v.dialerStatic))
        assertArrayEquals(hex(v.dialerPublic), local.publicBytes)
        assertArrayEquals(hex(v.prologue), Tunnel.prologue(Tunnel.Mode.SESSION, hex(v.route), identity.fingerprint))

        val (initiator, first) = Tunnel.Initiator.session(
            local = local,
            listener = identity,
            route = hex(v.route),
            ephemeral = Tunnel.X25519KeyPair(hex(v.dialerEphemeral)),
            encapsulate = { Tunnel.Encapsulation(hex(v.mlkemCiphertext), hex(v.mlkemShared)) },
        )
        assertArrayEquals(hex(v.first), first)
        val (transport, hash) = initiator.finish(hex(v.answer))
        assertArrayEquals(hex(v.handshakeHash), hash)
        replay(v.records, transport)
    }

    @Test
    fun pairingMatchesDaemonAndShowsCode() {
        val v = json.decodeFromString<PairingVector>(fixtureFile("pairing").readText())
        assertArrayEquals(hex(v.psk), Tunnel.pairingPsk(hex(v.secret)))
        val (initiator, first) = Tunnel.Initiator.pairing(
            local = Tunnel.X25519KeyPair(hex(v.dialerStatic)),
            listenerX25519 = hex(v.listenerPublic),
            listenerFingerprint = hex(v.listenerFingerprint),
            route = hex(v.route),
            secret = hex(v.secret),
            ephemeral = Tunnel.X25519KeyPair(hex(v.dialerEphemeral)),
        )
        assertArrayEquals(hex(v.first), first)
        val (transport, hash) = initiator.finish(hex(v.answer))
        assertArrayEquals(hex(v.handshakeHash), hash)
        assertEquals(v.code, Tunnel.pairingCode(hash))
        replay(v.records, transport)
    }

    @Test
    fun tamperedAnswerOrWrongSecretIsRefused() {
        val v = json.decodeFromString<PairingVector>(fixtureFile("pairing").readText())
        val tampered = hex(v.answer).also { it[40] = (it[40].toInt() xor 1).toByte() }
        val (initiator, _) = Tunnel.Initiator.pairing(
            local = Tunnel.X25519KeyPair(hex(v.dialerStatic)),
            listenerX25519 = hex(v.listenerPublic),
            listenerFingerprint = hex(v.listenerFingerprint),
            route = hex(v.route),
            secret = hex(v.secret),
            ephemeral = Tunnel.X25519KeyPair(hex(v.dialerEphemeral)),
        )
        assertThrows(Tunnel.Failure.Handshake::class.java) { initiator.finish(tampered) }

        val (stranger, _) = Tunnel.Initiator.pairing(
            local = Tunnel.X25519KeyPair(hex(v.dialerStatic)),
            listenerX25519 = hex(v.listenerPublic),
            listenerFingerprint = hex(v.listenerFingerprint),
            route = hex(v.route),
            secret = ByteArray(32),
            ephemeral = Tunnel.X25519KeyPair(hex(v.dialerEphemeral)),
        )
        assertThrows(Tunnel.Failure.Handshake::class.java) { stranger.finish(hex(v.answer)) }
    }

    @Test
    fun frameDecoderReassemblesAnyChunking() {
        val messages = listOf("hello".toByteArray(), ByteArray(0), ByteArray(7_000) { 9 })
        val stream = messages.map { Tunnel.Frame.encode(it) }.reduce { a, b -> a + b }
        for (chunk in listOf(1, 3, 1_000, stream.size)) {
            val decoder = Tunnel.Frame.Decoder()
            val out = mutableListOf<ByteArray>()
            var offset = 0
            while (offset < stream.size) {
                val end = minOf(offset + chunk, stream.size)
                decoder.push(stream.copyOfRange(offset, end))
                offset = end
                while (true) {
                    val frame = decoder.next() ?: break
                    out.add(frame)
                }
            }
            assertEquals(messages.size, out.size)
            for (i in messages.indices) assertArrayEquals(messages[i], out[i])
        }
        assertThrows(Tunnel.Failure.FrameTooLong::class.java) { Tunnel.Frame.encode(ByteArray(65_536)) }
    }
}
