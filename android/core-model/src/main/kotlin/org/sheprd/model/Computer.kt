package org.sheprd.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/**
 * A paired desktop running `sheprd-remote-control`.
 */
@Serializable
data class Computer(
    val device: String,
    val name: String,
    val origins: List<String>,
    val fingerprint: Fingerprint,
    @SerialName("key_kind") val keyKind: KeyKind = KeyKind.HARDWARE_KEYSTORE,
    /** Keystore alias (when HARDWARE_KEYSTORE) or base64url PKCS8/raw key bytes (when SOFTWARE). */
    @SerialName("key_ref") val keyRef: String = "",
    val tags: List<String> = emptyList(),
    @SerialName("tags_updated_ms") val tagsUpdatedMs: Long = 0L,
    /** Whether Bluetooth desk presence holds alerts when this phone is near this computer. */
    val presence: Boolean = false,
    /** Fingerprint of the computer that vouched for this host (for SSH/cloud relays). */
    val via: String? = null,
    /** Saved relay route metadata for reaching this computer off-LAN. */
    val relay: RelayRecord? = null,
) {
    /**
     * Ordered candidate HTTPS origins to dial: last-good origin first, then saved origins,
     * then optional local relay proxy fallback.
     */
    fun sessionOrigins(last: String? = null, fallback: List<String> = emptyList()): List<String> {
        val result = LinkedHashSet<String>()
        if (last != null && (last in origins || last in fallback)) result.add(last)
        result.addAll(origins)
        result.addAll(fallback)
        return result.toList()
    }

    @Serializable
    enum class KeyKind {
        @SerialName("hardware_keystore") HARDWARE_KEYSTORE,
        @SerialName("software") SOFTWARE,
    }
}

/** Relay reachability record pinned for a paired computer. */
@Serializable
data class RelayRecord(
    val route: String,
    val identity: String,
    val relays: List<String> = emptyList(),
)

/** Tag utility matching iOS `ComputerTags`. */
object ComputerTags {
    fun normalize(raw: String): String =
        raw.trim().lowercase().replace(Regex("\\s+"), "-").take(32)

    fun all(computers: List<Computer>): List<String> =
        computers.flatMap { it.tags }.distinct().sorted()
}

/** A reusable text shortcut synced across paired computers (`GET/PUT /api/v2/shortcuts`). */
@Serializable
data class TextShortcut(
    val id: String,
    val trigger: String,
    val expansion: String,
)

@Serializable
data class TextShortcuts(
    val shortcuts: List<TextShortcut> = emptyList(),
    @SerialName("updated_ms") val updatedMs: Long = 0L,
) {
    fun expand(draft: String): String {
        val trimmed = draft.trimEnd()
        val match = shortcuts.firstOrNull { trimmed.endsWith(it.trigger) } ?: return draft
        val prefix = trimmed.removeSuffix(match.trigger)
        if (prefix.isNotEmpty() && !prefix.last().isWhitespace()) return draft
        return prefix + match.expansion
    }
}

/** App appearance theme preference. Terminals stay dark in all modes. */
enum class AppAppearance(val title: String) {
    SYSTEM("System"),
    LIGHT("Light"),
    DARK("Dark"),
}

/** How web links inside chats and PRs open. */
enum class LinkOpening(val title: String) {
    IN_APP("In-App Custom Tab"),
    SYSTEM("Default Browser"),
}

/**
 * Android Live Progress notification styles mirroring iOS `LiveActivityStyle`:
 * Private, Minimal, Standard, Complete, Geek.
 */
enum class LiveActivityStyle(val title: String, val summary: String) {
    PRIVATE("Private", "Agent name and status only; computers send generic payloads."),
    MINIMAL("Minimal", "Chat title, computer name, and current status."),
    STANDARD("Standard", "Current step in plain words plus inline answer buttons."),
    COMPLETE("Complete", "Recent step trail, plan progress, and turn counts."),
    GEEK("Geek", "Raw tool commands without shell wrappers."),
}

/** How ongoing notifications group across hosts. */
enum class ActivityGrouping(val title: String, val summary: String) {
    ONE_PER_HOST("One per host", "Combines worktrees on each computer into one live notification."),
    ONE_FOR_ALL("One for all hosts", "Single live progress card across all computers; waiting questions take focus."),
    ONE_PER_AGENT("One per agent", "Each independent chat or terminal agent gets its own live notification."),
}

/** Configurable row line clamps for Home and Workspace lists. */
object RowLines {
    val choices = listOf(1, 2, 3, 4)
    const val TITLE_DEFAULT = 2
    const val DETAIL_DEFAULT = 2
    fun clamp(value: Int): Int = value.coerceIn(1, 4)
}

/** Canonical agent brand identifier normalization matching `assets/icons/agent-*.svg`. */
object AgentMark {
    private val known = setOf(
        "agy", "amp", "claude", "cline", "codex", "coordinator", "copilot", "cursor",
        "devin", "droid", "gemini", "grok", "hermes", "kilo", "kimi", "kiro",
        "letta", "maki", "mastracode", "muse", "omp", "opencode", "pi", "qodercli", "qwen",
    )

    fun named(agent: String?): String {
        val clean = agent?.trim()?.lowercase()?.replace(" ", "") ?: return "generic"
        if (clean in known) return clean
        return when {
            "claude" in clean -> "claude"
            "codex" in clean -> "codex"
            "gemini" in clean -> "gemini"
            "copilot" in clean -> "copilot"
            "cursor" in clean -> "cursor"
            "opencode" in clean -> "opencode"
            "grok" in clean -> "grok"
            "amp" in clean -> "amp"
            "muse" in clean -> "muse"
            "kimi" in clean -> "kimi"
            "qwen" in clean -> "qwen"
            "devin" in clean -> "devin"
            else -> "generic"
        }
    }

    fun displayName(agent: String?): String {
        val raw = agent?.trim().orEmpty()
        if (raw.isEmpty()) return "Agent"
        return when (raw.lowercase()) {
            "claude" -> "Claude"
            "codex" -> "Codex"
            "copilot" -> "Copilot"
            "gemini" -> "Gemini"
            "kimi" -> "Kimi Code"
            "muse" -> "Muse Code"
            "opencode" -> "OpenCode"
            "pi" -> "Pi"
            else -> raw.replaceFirstChar { it.uppercaseChar() }
        }
    }
}
