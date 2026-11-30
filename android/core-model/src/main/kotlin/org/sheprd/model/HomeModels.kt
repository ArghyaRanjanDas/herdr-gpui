package org.sheprd.model

import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonContentPolymorphicSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * Snapshot of one paired computer: `GET /api/v2/home` and live socket `home` event.
 * Matches `crates/sheprd-remote-control/src/native/model.rs`.
 */
@Serializable
data class Home(
    val api: Int? = null,
    val computer: String,
    val fingerprint: String,
    val github: Boolean? = null,
    val connected: Boolean,
    val waiting: Int,
    val load: Load? = null,
    val working: Int? = null,
    val version: String? = null,
    val workspaces: List<Workspace> = emptyList(),
    val tags: Tags? = null,
    @SerialName("shortcuts_ms") val shortcutsMs: Long? = null,
    @SerialName("github_hosts") val githubHosts: List<GitHubAccount>? = null,
) {
    val needsUpdate: Boolean get() = (api ?: 0) < REQUIRED_API

    @Serializable
    data class Tags(
        val tags: List<String>,
        @SerialName("updated_ms") val updatedMs: Long,
    )

    @Serializable
    data class Load(
        val cores: Int? = null,
        val cpu: Int,
        @SerialName("load5_tenths") val load5Tenths: Int? = null,
        val memory: Int,
    )

    @Serializable
    data class GitHubAccount(
        val host: String,
        val login: String? = null,
    )

    @Serializable
    data class GitHubRepository(
        val host: String = "github.com",
        val owner: String,
        val name: String,
        val branch: String? = null,
    ) {
        val fullName: String get() = "$owner/$name"
    }

    @Serializable
    data class Workspace(
        val id: String,
        val label: String,
        val labels: List<String>? = null,
        val branch: String? = null,
        val cwd: String,
        val worktree: Worktree? = null,
        val session: String? = null,
        @SerialName("pull_request") val pullRequest: PullRequest? = null,
        @SerialName("unopened_commits") val unopenedCommits: Int? = null,
        val uncommitted: Boolean? = null,
        val chats: List<ChatRow> = emptyList(),
        val terminals: List<TerminalRow> = emptyList(),
        val github: GitHubRepository? = null,
    ) {
        val merged: Boolean get() = pullRequest?.tone == PullRequest.Tone.MERGED

        val asking: Boolean
            get() = chats.any { it.summary?.question != null } ||
                chats.any { it.status == AgentStatus.BLOCKED } ||
                terminals.any { it.agent?.status == AgentStatus.BLOCKED }

        val status: AgentStatus?
            get() {
                val statuses = chats.map { it.status } + terminals.mapNotNull { it.agent?.status }
                return when {
                    asking || AgentStatus.BLOCKED in statuses -> AgentStatus.BLOCKED
                    AgentStatus.WORKING in statuses -> AgentStatus.WORKING
                    AgentStatus.DONE in statuses -> AgentStatus.DONE
                    AgentStatus.IDLE in statuses -> AgentStatus.IDLE
                    statuses.isNotEmpty() -> AgentStatus.UNKNOWN
                    else -> null
                }
            }

        /** Agent-specific labels first, followed by workspace labels, deduplicated case-insensitively. */
        fun rowLabels(agent: List<String>?): List<String> {
            val seen = HashSet<String>()
            return ((agent.orEmpty()) + (labels.orEmpty())).filter { seen.add(it.lowercase()) }
        }
    }

    @Serializable
    data class Worktree(
        val key: String,
        val label: String,
        @SerialName("is_linked_worktree") val linked: Boolean,
    )

    @Serializable
    data class PullRequest(
        val number: Long,
        val url: String,
        val tone: Tone,
    ) {
        @Serializable(with = Tone.Serializer::class)
        enum class Tone(val wire: String, val label: String) {
            ATTENTION("attention", "needs attention"),
            HELD("held", "blocked or behind"),
            MERGED("merged", "merged"),
            QUEUED("queued", "queued to merge"),
            READY("ready", "ready to merge"),
            WAITING("waiting", "checks or review pending"),
            OTHER("other", "draft");

            object Serializer : KSerializer<Tone> {
                override val descriptor = PrimitiveSerialDescriptor("PullRequestTone", PrimitiveKind.STRING)
                override fun serialize(encoder: Encoder, value: Tone) = encoder.encodeString(value.wire)
                override fun deserialize(decoder: Decoder): Tone {
                    val raw = decoder.decodeString()
                    return entries.firstOrNull { it.wire == raw } ?: OTHER
                }
            }
        }
    }

    @Serializable
    data class ChatRow(
        val pane: String,
        val tab: String,
        val title: String,
        val labels: List<String>? = null,
        val agent: String? = null,
        val status: AgentStatus = AgentStatus.UNKNOWN,
        val favorite: Boolean? = null,
        val unread: Boolean? = null,
        val summary: Summary? = null,
    )

    @Serializable
    data class Summary(
        val connected: Boolean = false,
        val status: TranscriptStatus = TranscriptStatus.Starting,
        val question: Permission? = null,
        val questions: Int = 0,
        @SerialName("last_text") val lastText: String? = null,
        @SerialName("first_prompt") val firstPrompt: String? = null,
        @SerialName("row_summary") val rowSummary: RowSummary? = null,
        @SerialName("turn_started_ms") val turnStartedMs: Long? = null,
        @SerialName("last_turn_ended_ms") val lastTurnEndedMs: Long? = null,
        @SerialName("usage_percent") val usagePercent: Int? = null,
    )

    @Serializable(with = RowSummary.Serializer::class)
    sealed class RowSummary {
        @Serializable
        data class Ready(val text: String, @SerialName("at_ms") val atMs: Long? = null) : RowSummary()

        @Serializable
        data object Pending : RowSummary()

        @Serializable
        data class Failed(val reason: String, @SerialName("at_ms") val atMs: Long? = null) : RowSummary()

        @Serializable
        data object Other : RowSummary()

        object Serializer : JsonContentPolymorphicSerializer<RowSummary>(RowSummary::class) {
            override fun selectDeserializer(element: JsonElement) = when (element.jsonObject["state"]?.jsonPrimitive?.content) {
                "ready" -> Ready.serializer()
                "pending" -> Pending.serializer()
                "failed" -> Failed.serializer()
                else -> Other.serializer()
            }
        }
    }

    @Serializable
    data class TerminalRow(
        val tab: String,
        val label: String,
        val cwd: String? = null,
        val zoomed: Boolean = false,
        val actions: List<String>? = null,
        val panes: List<Pane> = emptyList(),
        val agent: DetectedAgent? = null,
        val convert: ConvertOffer? = null,
    ) {
        val firstPane: Pane? get() = panes.firstOrNull { it.focused } ?: panes.firstOrNull()
        val agentPane: Pane? get() = agent?.pane?.let { id -> panes.firstOrNull { it.pane == id } } ?: firstPane

        fun offers(action: String): Boolean = actions?.contains(action) ?: true

        @Serializable
        data class ConvertOffer(
            val agent: String,
            val pane: String,
        )

        @Serializable
        data class Pane(
            val pane: String,
            val label: String? = null,
            val cwd: String? = null,
            val focused: Boolean = false,
            val job: Job? = null,
        )

        @Serializable(with = Job.Serializer::class)
        sealed class Job {
            @Serializable
            data object Idle : Job()

            @Serializable
            data class Running(val command: String) : Job()

            @Serializable
            data object Other : Job()

            object Serializer : JsonContentPolymorphicSerializer<Job>(Job::class) {
                override fun selectDeserializer(element: JsonElement) =
                    when (element.jsonObject["state"]?.jsonPrimitive?.content) {
                        "idle" -> Idle.serializer()
                        "running" -> Running.serializer()
                        else -> Other.serializer()
                    }
            }
        }

        @Serializable
        data class DetectedAgent(
            val name: String? = null,
            val status: AgentStatus = AgentStatus.UNKNOWN,
            val labels: List<String>? = null,
            val pane: String? = null,
            val title: String? = null,
            @SerialName("changed_ms") val changedMs: Long? = null,
            val preview: String? = null,
            val transcript: Boolean? = null,
            val favorite: Boolean? = null,
            val unread: Boolean? = null,
        ) {
            val opensAsChat: Boolean get() = transcript == true && pane != null
        }
    }

    @Serializable(with = AgentStatus.Serializer::class)
    enum class AgentStatus(val wire: String, val label: String) {
        UNKNOWN("unknown", "Unknown"),
        IDLE("idle", "Idle"),
        WORKING("working", "Working"),
        BLOCKED("blocked", "Needs you"),
        DONE("done", "Done");

        object Serializer : KSerializer<AgentStatus> {
            override val descriptor = PrimitiveSerialDescriptor("AgentStatus", PrimitiveKind.STRING)
            override fun serialize(encoder: Encoder, value: AgentStatus) = encoder.encodeString(value.wire)
            override fun deserialize(decoder: Decoder): AgentStatus {
                val raw = decoder.decodeString()
                return entries.firstOrNull { it.wire == raw } ?: UNKNOWN
            }
        }
    }

    companion object {
        const val REQUIRED_API = 1
    }
}

/** Options for starting a new workspace, project, or chat (`GET /api/v2/new`). */
@Serializable
data class AgentChoice(
    val id: String,
    val name: String,
)

@Serializable
data class FolderChoice(
    val path: String,
    val name: String,
    @SerialName("is_repo") val isRepo: Boolean = false,
)

@Serializable
data class NewOptions(
    val agents: List<AgentChoice> = emptyList(),
    val folders: List<FolderChoice> = emptyList(),
    val parents: List<String> = emptyList(),
    val sessions: List<String> = emptyList(),
)

@Serializable
data class NewSources(
    val branches: List<String> = emptyList(),
    val pulls: List<SourcePull> = emptyList(),
    @SerialName("default_branch") val defaultBranch: String? = null,
) {
    @Serializable
    data class SourcePull(
        val number: Long,
        val title: String,
        val branch: String,
        val author: String? = null,
    )
}

@Serializable
data class NewProjectRequest(
    val parent: String,
    val name: String,
    val clone: String? = null,
    val agent: String? = null,
    val prompt: String? = null,
)

@Serializable
data class NewWorkspaceRequest(
    val folder: String,
    val name: String? = null,
    val worktree: Boolean = true,
    val agent: String? = null,
    val prompt: String? = null,
    val session: String? = null,
    val branch: String? = null,
    val pull: Long? = null,
)

@Serializable
data class NewChatRequest(
    val agent: String,
    val prompt: String? = null,
    val label: String? = null,
    val mode: String? = null,
    val model: String? = null,
)

@Serializable
data class Created(
    val workspace: String? = null,
    val pane: String? = null,
    val tab: String? = null,
)

/** Git changes & diff models (`GET /api/v2/workspaces/{id}/changes`). */
enum class ChangeScope(val wire: String, val label: String) {
    UNCOMMITTED("uncommitted", "Uncommitted"),
    BRANCH("branch", "Branch"),
}

@Serializable
data class ChangedFile(
    val path: String,
    val status: String = "modified",
    val additions: Int = 0,
    val deletions: Int = 0,
    val binary: Boolean = false,
)

@Serializable
data class ChangeList(
    val total: Int = 0,
    val base: String? = null,
    val files: List<ChangedFile> = emptyList(),
)

@Serializable
data class FileDiff(
    val path: String,
    val diff: String = "",
    val binary: Boolean = false,
    val truncated: Boolean = false,
)

@Serializable
data class PullRequestCheck(
    val name: String,
    val status: String = "pending",
    val conclusion: String? = null,
    val url: String? = null,
    val job: Long? = null,
) {
    val failed: Boolean get() = conclusion in setOf("failure", "timed_out", "cancelled", "action_required")
    val passed: Boolean get() = conclusion in setOf("success", "neutral", "skipped")
    val running: Boolean get() = conclusion == null
}

@Serializable
data class PullRequestChecks(
    val number: Long? = null,
    val title: String? = null,
    val url: String? = null,
    val state: String? = null,
    val checks: List<PullRequestCheck> = emptyList(),
) {
    val failing: List<PullRequestCheck> get() = checks.filter { it.failed }
}

@Serializable
data class CheckLogExcerpt(
    val job: Long? = null,
    val name: String? = null,
    val excerpt: String = "",
)

@Serializable
data class ComputerUpdate(
    val state: String = "current",
    val current: String? = null,
    val available: String? = null,
    val message: String? = null,
)

@Serializable
data class SearchAnswer(
    val hits: List<SearchHit> = emptyList(),
) {
    @Serializable
    data class SearchHit(
        val pane: String,
        val workspace: String,
        val title: String,
        val snippet: String,
        @SerialName("entry_id") val entryId: Long? = null,
    )
}
