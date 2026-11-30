package org.sheprd.voice

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.PaneKey

class VoiceParserTests {
    private val catalog = VoiceCatalog(
        computers = listOf(VoiceCatalog.Host("dev-1", "Studio"), VoiceCatalog.Host("dev-2", "MacBook Air")),
        chats = listOf(
            VoiceCatalog.Chat(PaneKey("dev-1", "c2"), "Ship the widget fix", "Studio", hasQuestion = true),
            VoiceCatalog.Chat(PaneKey("dev-2", "c5"), "Landing page copy", "MacBook Air", hasQuestion = false),
        ),
        repositories = listOf(VoiceCatalog.Repo("dev-1", "forecast", "/Users/demo/forecast")),
    )

    @Test
    fun parsesNeedsMeAllowAndNewWorktreeCommands() {
        val needs = VoiceParser.parse("hey what's waiting on me", catalog)
        assertEquals(VoiceIntent.NEEDS_ME, needs.intent)

        val allow = VoiceParser.parse("allow it", catalog)
        assertEquals(VoiceIntent.ANSWER_CHAT, allow.intent)
        assertEquals(PaneKey("dev-1", "c2"), allow.chat)
        assertEquals(VoiceAnswer.Allow, allow.answer)

        val ws = VoiceParser.parse("new worktree on studio about the login bug and ask cloud to fix it", catalog)
        assertEquals(VoiceIntent.NEW_WORKSPACE, ws.intent)
        assertEquals("dev-1", ws.device)
        assertEquals("claude", ws.agent)
        assertTrue(ws.task?.contains("login bug") == true)
    }
}
