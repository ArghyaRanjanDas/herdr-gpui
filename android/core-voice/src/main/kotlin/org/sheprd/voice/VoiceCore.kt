package org.sheprd.voice

import kotlinx.serialization.Serializable
import org.sheprd.model.AgentChoice
import org.sheprd.model.PaneKey

/**
 * Real-time rule-based voice command parser & planner (`ios/SheprdRemoteCore/Sources/SheprdVoice/`):
 * runs on every partial transcript word as the user speaks, matching computers, repositories,
 * chats, agents (including misheard names like "cloud" -> Claude, "code x" -> Codex),
 * follow-up pronouns ("stop it", "allow it"), and cloud TTS provider config.
 */
data class VoiceCatalog(
    val computers: List<Host> = emptyList(),
    val chats: List<Chat> = emptyList(),
    val repositories: List<Repo> = emptyList(),
    val agents: List<AgentChoice> = defaultAgents,
) {
    data class Host(val device: String, val name: String)
    data class Chat(val key: PaneKey, val title: String, val computer: String, val hasQuestion: Boolean)
    data class Repo(val device: String, val name: String, val cwd: String)

    companion object {
        val defaultAgents = listOf(
            AgentChoice("claude", "Claude"),
            AgentChoice("codex", "Codex"),
            AgentChoice("copilot", "Copilot"),
            AgentChoice("gemini", "Gemini"),
            AgentChoice("opencode", "OpenCode"),
        )
    }
}

enum class VoiceIntent {
    NONE,
    NEEDS_ME,
    OPEN_CHAT,
    STOP_CHAT,
    ANSWER_CHAT,
    ASK_CHAT,
    NEW_WORKSPACE,
}

sealed class VoiceAnswer {
    data object Allow : VoiceAnswer()
    data object Deny : VoiceAnswer()
    data class Saying(val text: String) : VoiceAnswer()
}

data class VoiceContext(
    val lastChat: PaneKey? = null,
    val lastDevice: String? = null,
    val lastRepo: String? = null,
    val lastTask: String? = null,
)

data class VoiceDraft(
    val text: String,
    val intent: VoiceIntent = VoiceIntent.NONE,
    val sure: Boolean = false,
    val chat: PaneKey? = null,
    val device: String? = null,
    val allHosts: Boolean = false,
    val repo: String? = null,
    val agent: String? = null,
    val task: String? = null,
    val answer: VoiceAnswer? = null,
)

/** Concrete action plan presented on the confirmation card before executing anything. */
data class VoicePlan(
    val headline: String,
    val summary: String,
    val intent: VoiceIntent,
    val draft: VoiceDraft,
    val needsConfirmation: Boolean = true,
    val voiceConfirmable: Boolean = false,
    val missingQuestion: String? = null,
)

/** Rule-based real-time voice command parser matching `VoiceParser.swift`. */
object VoiceParser {
    private val needsMePhrases = listOf(
        "needs me", "need me", "needs my attention", "need my attention",
        "waiting on me", "waiting for me", "what's waiting", "what is waiting",
        "anything waiting", "what's blocked", "what is blocked", "anything blocked",
    )
    private val commanding = setOf(
        "ask", "create", "fire", "get", "have", "kick", "launch", "make",
        "new", "send", "spin", "start", "tell", "use", "worktree",
    )
    private val stopWords = setOf("stop", "cancel", "kill", "halt", "abort")
    private val openPhrases = listOf("open", "show me", "show", "go to", "jump to", "switch to", "take me to")
    private val allowWords = setOf("allow", "approve", "accept")
    private val denyWords = setOf("deny", "reject", "decline")
    private val askPhrases = listOf("send a message to", "message", "tell", "ask", "say to", "send")
    private val starters = setOf("create", "make", "new", "spin", "start", "launch", "kick", "fire", "worktree", "workspace", "branch")
    private val refused = setOf("archive", "close", "commit", "delete", "deploy", "destroy", "erase", "format", "merge", "push", "rebase", "remove", "reset", "revert", "wipe")
    private val fillers = setOf("um", "uh", "er", "erm", "hmm", "okay", "ok", "so", "please", "hey")
    private val misheardAgents = mapOf(
        "cloud" to "claude",
        "clawed" to "claude",
        "claud" to "claude",
        "clod" to "claude",
        "codecs" to "codex",
    )

    fun parse(text: String, catalog: VoiceCatalog, context: VoiceContext? = null): VoiceDraft {
        val cleaned = normalizeMisheard(text.trim())
        val words = cleaned.lowercase()
            .split(Regex("[^a-z0-9'_-]+"))
            .filter { it.isNotEmpty() && it !in fillers }
        if (words.isEmpty()) return VoiceDraft(text)

        val joined = words.joinToString(" ")
        if (words.first() !in commanding && needsMePhrases.any { it in joined }) {
            return VoiceDraft(text, intent = VoiceIntent.NEEDS_ME, sure = true)
        }

        val first = words.first()
        if (first in refused) return VoiceDraft(text, sure = true)

        // Pronouns referencing previous context ("stop it", "allow it")
        if (first in stopWords && words.size <= 2 && words.lastOrNull() in setOf("it", "that", "this") && context?.lastChat != null) {
            return VoiceDraft(text, intent = VoiceIntent.STOP_CHAT, sure = true, chat = context.lastChat)
        }

        // Stop a named chat
        if (first in stopWords) {
            val hit = findChat(words.drop(1), catalog)
            if (hit != null) return VoiceDraft(text, intent = VoiceIntent.STOP_CHAT, sure = true, chat = hit.key)
        }

        // Open a named chat
        for (phrase in openPhrases) {
            val pWords = phrase.split(" ")
            if (words.size > pWords.size && words.take(pWords.size) == pWords) {
                val hit = findChat(words.drop(pWords.size), catalog)
                if (hit != null) return VoiceDraft(text, intent = VoiceIntent.OPEN_CHAT, sure = true, chat = hit.key)
            }
        }

        // Allow / deny waiting permission
        if (first in allowWords || first in denyWords) {
            val answer = if (first in allowWords) VoiceAnswer.Allow else VoiceAnswer.Deny
            val bare = words.size == 1 || (words.size == 2 && words[1] in setOf("it", "that", "this"))
            val target = findChat(words.drop(1), catalog)
                ?: if (bare) catalog.chats.filter { it.hasQuestion }.singleOrNull() else null
            return if (target != null) {
                VoiceDraft(text, intent = VoiceIntent.ANSWER_CHAT, sure = true, chat = target.key, answer = answer)
            } else {
                VoiceDraft(text, sure = true)
            }
        }

        // Ask / tell an existing chat
        for (phrase in askPhrases) {
            val pWords = phrase.split(" ")
            if (words.size > pWords.size && words.take(pWords.size) == pWords) {
                val rest = words.drop(pWords.size)
                val hit = findChat(rest, catalog)
                if (hit != null) {
                    val afterIdx = text.lowercase().indexOf(hit.title.lowercase()).let {
                        if (it >= 0) it + hit.title.length else -1
                    }
                    val task = if (afterIdx in 0..text.length) {
                        text.substring(afterIdx).trim().removePrefix("to ").removePrefix("that ").trim().takeIf { it.isNotEmpty() }
                    } else null
                    return VoiceDraft(text, intent = VoiceIntent.ASK_CHAT, sure = true, chat = hit.key, task = task)
                }
            }
        }

        // New workspace / worktree command
        if (words.any { it in starters }) {
            val allHosts = "every host" in joined || "all hosts" in joined || "every computer" in joined
            val host = if (!allHosts) catalog.computers.firstOrNull { it.name.lowercase() in joined } else null
            val repo = catalog.repositories.firstOrNull { it.name.lowercase() in joined }
            val agent = catalog.agents.firstOrNull { it.id in words || it.name.lowercase() in words }
                ?: VoiceCatalog.defaultAgents.firstOrNull { it.id in words || it.name.lowercase() in words }
            val task = extractTask(cleaned)
            return VoiceDraft(
                text = text,
                intent = VoiceIntent.NEW_WORKSPACE,
                sure = true,
                device = host?.device ?: context?.lastDevice ?: catalog.computers.firstOrNull()?.device,
                allHosts = allHosts,
                repo = repo?.cwd,
                agent = agent?.id ?: "claude",
                task = task,
            )
        }

        return VoiceDraft(text)
    }

    fun plan(draft: VoiceDraft, catalog: VoiceCatalog): VoicePlan = when (draft.intent) {
        VoiceIntent.NEEDS_ME -> {
            val waiting = catalog.chats.filter { it.hasQuestion }
            val summary = when (waiting.size) {
                0 -> "Nothing is waiting on you right now."
                1 -> "${waiting[0].title} on ${waiting[0].computer} is waiting for an answer."
                else -> "${waiting.size} chats are waiting on you, starting with ${waiting[0].title}."
            }
            VoicePlan("What needs you", summary, draft.intent, draft, needsConfirmation = false)
        }
        VoiceIntent.OPEN_CHAT -> {
            val chat = catalog.chats.firstOrNull { it.key == draft.chat }
            VoicePlan("Open ${chat?.title ?: "chat"}", "Opens the conversation on ${chat?.computer ?: "your computer"}.", draft.intent, draft, needsConfirmation = false)
        }
        VoiceIntent.STOP_CHAT -> {
            val chat = catalog.chats.firstOrNull { it.key == draft.chat }
            VoicePlan("Stop ${chat?.title ?: "chat"}", "Cancels the running turn on ${chat?.computer ?: "your computer"}.", draft.intent, draft)
        }
        VoiceIntent.ANSWER_CHAT -> {
            val chat = catalog.chats.firstOrNull { it.key == draft.chat }
            val verb = when (draft.answer) {
                VoiceAnswer.Allow -> "Allow once"
                VoiceAnswer.Deny -> "Deny"
                is VoiceAnswer.Saying -> "Reply \"${draft.answer.text}\""
                null -> "Answer"
            }
            VoicePlan("$verb in ${chat?.title ?: "chat"}", "Answers the waiting permission on ${chat?.computer ?: "your computer"}.", draft.intent, draft)
        }
        VoiceIntent.ASK_CHAT -> {
            val chat = catalog.chats.firstOrNull { it.key == draft.chat }
            VoicePlan("Send to ${chat?.title ?: "chat"}", draft.task ?: "Opens composer for your prompt.", draft.intent, draft)
        }
        VoiceIntent.NEW_WORKSPACE -> {
            val hostName = if (draft.allHosts) "every computer"
            else catalog.computers.firstOrNull { it.device == draft.device }?.name ?: "default computer"
            val agentName = (draft.agent ?: "claude").replaceFirstChar { it.uppercaseChar() }
            val taskLine = draft.task?.let { " — \"$it\"" }.orEmpty()
            VoicePlan(
                headline = "New worktree on $hostName",
                summary = "Start $agentName$taskLine",
                intent = draft.intent,
                draft = draft,
                needsConfirmation = true,
                voiceConfirmable = true,
            )
        }
        VoiceIntent.NONE -> VoicePlan(
            headline = "Didn't catch a command",
            summary = "Try \"what needs me\", \"allow it\", or \"new worktree on studio and ask Claude to fix the build\".",
            intent = VoiceIntent.NONE,
            draft = draft,
            needsConfirmation = false,
            missingQuestion = "What would you like Sheprd to do?",
        )
    }

    private fun normalizeMisheard(text: String): String {
        var out = text.replace(Regex("\\bcode x\\b", RegexOption.IGNORE_CASE), "codex")
            .replace(Regex("\\bcode decks\\b", RegexOption.IGNORE_CASE), "codex")
        for ((wrong, right) in misheardAgents) {
            out = out.replace(Regex("\\b$wrong\\b", RegexOption.IGNORE_CASE), right)
        }
        return out
    }

    private fun findChat(words: List<String>, catalog: VoiceCatalog): VoiceCatalog.Chat? {
        if (words.isEmpty()) return null
        val query = words.joinToString(" ")
        val scored = catalog.chats.mapNotNull { chat ->
            val title = chat.title.lowercase()
            val score = when {
                title == query -> 100
                query in title || title in query -> 70
                words.any { it.length >= 3 && it in title } -> 40
                else -> 0
            }
            if (score > 0) chat to score else null
        }
        val best = scored.maxByOrNull { it.second } ?: return null
        return if (scored.count { it.second == best.second } == 1) best.first else null
    }

    private fun extractTask(text: String): String? {
        val markers = listOf("about ", "to ", "for ", "asking claude to ", "ask claude to ", "ask codex to ")
        val lower = text.lowercase()
        for (m in markers) {
            val idx = lower.indexOf(m)
            if (idx >= 0) {
                val tail = text.substring(idx + m.length).trim()
                if (tail.isNotEmpty()) return tail
            }
        }
        return null
    }
}

/** Supported speaking voice providers matching iOS Settings > Voice. */
@Serializable
enum class SpeechProvider(val title: String) {
    ANDROID_ON_DEVICE("Android On-Device Speech"),
    ELEVENLABS("ElevenLabs"),
    OPENAI("OpenAI"),
    DEEPGRAM("Deepgram"),
    OPENROUTER("OpenRouter"),
}

@Serializable
data class SpeechAccount(
    val provider: SpeechProvider = SpeechProvider.ANDROID_ON_DEVICE,
    val voiceId: String = "",
    val voiceName: String = "System Default",
    val model: String = "",
)
