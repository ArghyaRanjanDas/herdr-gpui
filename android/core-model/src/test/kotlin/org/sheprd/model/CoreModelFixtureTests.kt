package org.sheprd.model

import kotlinx.serialization.Serializable
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class CoreModelFixtureTests {
    @Serializable
    data class ReducerFixture(
        val start: Transcript,
        val changes: List<Change>,
        val end: Transcript? = null,
        val error: String? = null,
    )

    private fun v2Fixture(path: String): File {
        val candidates = listOf(
            File("../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/$path"),
            File("../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/$path"),
            File("ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/$path"),
        )
        return candidates.firstOrNull { it.exists() }
            ?: error("v2 fixture $path not found from ${File(".").absolutePath}")
    }

    @Test
    fun decodesAllV2LiveEventFixtures() {
        val homeEvent = SheprdJson.decodeFromString<LiveEvent>(v2Fixture("home.json").readText())
        assertTrue(homeEvent is LiveEvent.HomeEvent)
        val home = (homeEvent as LiveEvent.HomeEvent).home
        assertEquals("MacBook Pro", home.computer)
        assertEquals(3, home.workspaces.size)
        assertEquals(1, home.waiting)
        assertEquals(2, home.sessionGroups().size)

        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("bye.json").readText()) is LiveEvent.Bye)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("chat_changes.json").readText()) is LiveEvent.ChatChanges)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("chat_connection.json").readText()) is LiveEvent.ChatConnection)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("chat_resumed.json").readText()) is LiveEvent.ChatResumed)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("chat_snapshot.json").readText()) is LiveEvent.ChatSnapshotEvent)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("error.json").readText()) is LiveEvent.ErrorEvent)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("error_term.json").readText()) is LiveEvent.ErrorEvent)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("reload.json").readText()) is LiveEvent.Reload)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("term_screen.json").readText()) is LiveEvent.TermScreenEvent)

        val snapshot = SheprdJson.decodeFromString<ChatSnapshot>(v2Fixture("chat.json").readText())
        assertTrue(snapshot.transcript.agent.isNotEmpty())
        val prompt = SheprdJson.decodeFromString<TermPrompt.Answer>(v2Fixture("term_prompt.json").readText())
        assertNotNull(prompt.prompt)
    }

    @Test
    fun reducerMatchesAllRustAcceptanceFixtures() {
        for (name in listOf("entries", "permissions", "session")) {
            val fixture = SheprdJson.decodeFromString<ReducerFixture>(v2Fixture("reducer/$name.json").readText())
            var current = fixture.start
            for (change in fixture.changes) {
                current = current.applyChange(change)
            }
            assertEquals("Fixture $name mismatch", fixture.end, current)
        }
    }

    @Test
    fun reducerMatchesAllRustRejectionFixtures() {
        val rejected = listOf(
            "rejected_duplicate_permission" to ChangeErrorKind.DUPLICATE_PERMISSION,
            "rejected_entry_order" to ChangeErrorKind.ENTRY_ORDER,
            "rejected_no_modes" to ChangeErrorKind.NO_MODES,
            "rejected_not_text" to ChangeErrorKind.NOT_TEXT,
            "rejected_unknown_entry" to ChangeErrorKind.UNKNOWN_ENTRY,
            "rejected_unknown_permission" to ChangeErrorKind.UNKNOWN_PERMISSION,
        )
        for ((name, expectedKind) in rejected) {
            val fixture = SheprdJson.decodeFromString<ReducerFixture>(v2Fixture("reducer/$name.json").readText())
            var current = fixture.start
            val ex = assertThrows(ChangeException::class.java) {
                for (change in fixture.changes) {
                    current = current.applyChange(change)
                }
            }
            assertEquals("Fixture $name wrong error", expectedKind, ex.kind)
        }
    }

    @Test
    fun pairingLinkParsingAndValidation() {
        val fp = "A".repeat(64)
        val link = PairingLink.parse("https://192.168.1.42:7543/pair#t=abcDEF123_-&fp=$fp")
        assertEquals("https://192.168.1.42:7543", link.origin)
        assertEquals("abcDEF123_-", link.token)
        assertEquals(fp, link.fingerprint.hex)

        assertThrows(PairingLink.ParseError.NotHttps::class.java) {
            PairingLink.parse("http://192.168.1.42:7543/pair#t=abc&fp=$fp")
        }
        assertThrows(PairingLink.ParseError.NotThePairingPage::class.java) {
            PairingLink.parse("https://192.168.1.42:7543/other#t=abc&fp=$fp")
        }
    }

    @Test
    fun agentMessageParsesEffectsSizesAndInteractions() {
        val parsed = AgentMessage.parse(
            """
            ::confetti
            Hello :big[world] and `:big[code]`!
            :::slam
            Build **green**!
            :::
            :::runbook Release steps
            - [x] agent: Run tests
            - [ ] you: Tap YubiKey
            :::
            """.trimIndent(),
        )
        assertEquals(ScreenEffect.CONFETTI, parsed.screen)
        assertEquals(3, parsed.parts.size)
        assertTrue(parsed.parts[1] is AgentMessage.Part.Bubble)
        assertEquals(BubbleEffect.SLAM, (parsed.parts[1] as AgentMessage.Part.Bubble).effect)
        assertEquals(1, parsed.interactions.size)
        val runbook = parsed.interactions[0].payload as InteractionPayload.Runbook
        assertEquals(2, runbook.steps.size)
        assertTrue(runbook.steps[0].done)
        assertTrue(runbook.steps[1].human)
    }

    @Test
    fun demoDataDecodesThroughProductionModels() {
        val studioHome = DemoData.home(DemoData.studio.device)
        assertNotNull(studioHome)
        assertEquals(1, studioHome!!.waiting)
        assertNotNull(DemoData.transcript("c2"))
        assertNotNull(DemoData.screen("p3"))
    }
}
