package org.sheprd.model

/** Unique key identifying a chat or terminal pane on one paired computer. */
data class PaneKey(val device: String, val pane: String)

/** Unique key identifying a workspace on one paired computer. */
data class WorkspaceKey(val device: String, val workspace: String)

/** One chat row combined with its owning computer and workspace. */
data class ChatItem(
    val computer: Computer,
    val workspace: Home.Workspace,
    val chat: Home.ChatRow,
) {
    val key: PaneKey get() = PaneKey(computer.device, chat.pane)
    val id: String get() = "${computer.device}/${chat.pane}"
    val question: Permission? get() = chat.summary?.question
    val needsYou: Boolean get() = question != null || chat.status == Home.AgentStatus.BLOCKED
    val working: Boolean get() = !needsYou && (chat.status == Home.AgentStatus.WORKING || chat.summary?.status == TranscriptStatus.Working)
    val favorite: Boolean get() = chat.favorite == true
    val unread: Boolean get() = chat.unread == true
    val lastActivityMs: Long get() = chat.summary?.lastTurnEndedMs ?: chat.summary?.turnStartedMs ?: 0L
}

/** One terminal tab combined with its owning computer and workspace. */
data class TerminalItem(
    val computer: Computer,
    val workspace: Home.Workspace,
    val terminal: Home.TerminalRow,
) {
    val id: String get() = "${computer.device}/${terminal.tab}"
    val agent: Home.TerminalRow.DetectedAgent? get() = terminal.agent
    val paneId: String? get() = terminal.agentPane?.pane
    val title: String get() = agent?.title?.takeIf { it.isNotBlank() } ?: terminal.label
    val needsYou: Boolean get() = agent?.status == Home.AgentStatus.BLOCKED
    val working: Boolean get() = agent?.status == Home.AgentStatus.WORKING
    val favorite: Boolean get() = agent?.favorite == true
    val unread: Boolean get() = agent?.unread == true
    val changedMs: Long get() = agent?.changedMs ?: 0L
    val opensAsChat: Boolean get() = agent?.opensAsChat == true
}

/** Unified Home list entry (either an ACP chat or a terminal running a detected agent). */
sealed class HomeRow {
    abstract val id: String
    abstract val computer: Computer
    abstract val workspace: Home.Workspace
    abstract val needsYou: Boolean
    abstract val working: Boolean
    abstract val favorite: Boolean
    abstract val unread: Boolean
    abstract val recencyMs: Long
    abstract val paneKey: PaneKey?

    data class Chat(val item: ChatItem) : HomeRow() {
        override val id: String get() = "chat:${item.id}"
        override val computer: Computer get() = item.computer
        override val workspace: Home.Workspace get() = item.workspace
        override val needsYou: Boolean get() = item.needsYou
        override val working: Boolean get() = item.working
        override val favorite: Boolean get() = item.favorite
        override val unread: Boolean get() = item.unread
        override val recencyMs: Long get() = item.lastActivityMs
        override val paneKey: PaneKey get() = item.key
    }

    data class AgentTerminal(val item: TerminalItem) : HomeRow() {
        override val id: String get() = "term:${item.id}"
        override val computer: Computer get() = item.computer
        override val workspace: Home.Workspace get() = item.workspace
        override val needsYou: Boolean get() = item.needsYou
        override val working: Boolean get() = item.working
        override val favorite: Boolean get() = item.favorite
        override val unread: Boolean get() = item.unread
        override val recencyMs: Long get() = item.changedMs
        override val paneKey: PaneKey? get() = item.paneId?.let { PaneKey(item.computer.device, it) }
    }
}

/** Sorting modes for Home and Tablet Sidebar, matching iOS `AgentSort`. */
enum class AgentSort(val label: String) {
    PRIORITY("Priority"),
    RECENT("Recent"),
    WORKSPACE("Workspace"),
    COMPUTER("Computer");

    data class Section(val id: String, val title: String, val items: List<HomeRow>)

    companion object {
        fun organize(sort: AgentSort, chats: List<ChatItem>, agents: List<TerminalItem>): List<Section> {
            val all = chats.map { HomeRow.Chat(it) } + agents.map { HomeRow.AgentTerminal(it) }
            if (all.isEmpty()) return emptyList()

            return when (sort) {
                PRIORITY -> {
                    val needsYou = all.filter { it.needsYou }.sortedByDescending { it.recencyMs }
                    val starred = all.filter { !it.needsYou && it.favorite }.sortedByDescending { it.recencyMs }
                    val working = all.filter { !it.needsYou && !it.favorite && it.working }.sortedByDescending { it.recencyMs }
                    val idle = all.filter { !it.needsYou && !it.favorite && !it.working }.sortedByDescending { it.recencyMs }
                    buildList {
                        if (needsYou.isNotEmpty()) add(Section("needs_you", "Needs you", needsYou))
                        if (starred.isNotEmpty()) add(Section("starred", "Starred", starred))
                        if (working.isNotEmpty()) add(Section("working", "Working", working))
                        if (idle.isNotEmpty()) add(Section("idle", "Idle & Done", idle))
                    }
                }

                RECENT -> listOf(Section("recent", "Recent", all.sortedByDescending { it.recencyMs }))

                WORKSPACE -> all.groupBy { "${it.computer.device}/${it.workspace.id}" }
                    .entries
                    .map { (k, rows) ->
                        val first = rows.first()
                        Section("ws:$k", "${first.workspace.label} · ${first.computer.name}", rows.sortedByDescending { it.recencyMs })
                    }
                    .sortedBy { it.title.lowercase() }

                COMPUTER -> all.groupBy { it.computer.device }
                    .entries
                    .map { (k, rows) ->
                        Section("pc:$k", rows.first().computer.name, rows.sortedByDescending { it.recencyMs })
                    }
                    .sortedBy { it.title.lowercase() }
            }
        }
    }
}

/** Groups a computer's workspaces by Herdr session and Git repository checkout/worktrees. */
data class RepositoryGroup(
    val key: String,
    val label: String,
    val workspaces: List<Home.Workspace>,
) {
    val ownCheckout: Home.Workspace? get() = workspaces.firstOrNull { it.worktree?.linked != true }
}

data class SessionGroup(
    val name: String?,
    val repositories: List<RepositoryGroup>,
)

fun Home.sessionGroups(): List<SessionGroup> {
    val sessions = workspaces.mapNotNull { it.session }.distinct()
    val showSessions = sessions.size > 1
    val groupedBySession = if (showSessions) {
        workspaces.groupBy { it.session ?: "default" }.entries.toList()
    } else {
        listOf(java.util.AbstractMap.SimpleEntry(null as String?, workspaces))
    }
    return groupedBySession.map { (sessionName, list) ->
        val byRepo = LinkedHashMap<String, MutableList<Home.Workspace>>()
        for (ws in list) {
            val repoKey = ws.worktree?.key ?: ws.id
            byRepo.getOrPut(repoKey) { mutableListOf() }.add(ws)
        }
        val repos = byRepo.map { (repoKey, items) ->
            val sorted = items.sortedWith(compareBy<Home.Workspace> { it.worktree?.linked == true }.thenBy { it.label.lowercase() })
            val label = sorted.first().worktree?.label ?: sorted.first().label
            RepositoryGroup(key = repoKey, label = label, workspaces = sorted)
        }
        SessionGroup(name = sessionName, repositories = repos)
    }
}

/** Splits a transcript's flat entries into user prompt turns for Document-style chat rendering. */
data class ChatTurn(
    val id: Long,
    val prompt: Entry?,
    val entries: List<Entry>,
) {
    val tools: List<Tool> get() = entries.mapNotNull { (it.kind as? EntryKind.ToolEntry)?.toTool() }
    val agentTexts: List<Entry> get() = entries.filter { it.kind is EntryKind.Agent }
    val summary: EntryKind.TurnEntry? get() = entries.lastOrNull { it.kind is EntryKind.TurnEntry }?.kind as? EntryKind.TurnEntry
}

object ChatTurns {
    fun split(entries: List<Entry>): List<ChatTurn> {
        if (entries.isEmpty()) return emptyList()
        val turns = mutableListOf<ChatTurn>()
        var currentPrompt: Entry? = null
        var currentBody = mutableListOf<Entry>()
        for (entry in entries) {
            if (entry.kind is EntryKind.User) {
                if (currentPrompt != null || currentBody.isNotEmpty()) {
                    val id = currentPrompt?.id ?: currentBody.first().id
                    turns.add(ChatTurn(id, currentPrompt, currentBody.toList()))
                }
                currentPrompt = entry
                currentBody = mutableListOf()
            } else {
                currentBody.add(entry)
            }
        }
        if (currentPrompt != null || currentBody.isNotEmpty()) {
            val id = currentPrompt?.id ?: currentBody.first().id
            turns.add(ChatTurn(id, currentPrompt, currentBody.toList()))
        }
        return turns
    }

    fun promptCount(entries: List<Entry>): Int = entries.count { it.kind is EntryKind.User }
}

/**
 * Built-in Demo Mode matching iOS `DemoData`: Studio + MacBook Air, zero network calls,
 * decoded through the exact same v2 wire types.
 */
object DemoData {
    const val ORIGIN = "demo"

    val studio = Computer(
        device = "demo-studio",
        name = "Studio",
        origins = emptyList(),
        fingerprint = Fingerprint.fromCertificateDer("demo-studio".toByteArray()),
        keyKind = Computer.KeyKind.SOFTWARE,
        tags = listOf("work"),
    )

    val laptop = Computer(
        device = "demo-laptop",
        name = "MacBook Air",
        origins = emptyList(),
        fingerprint = Fingerprint.fromCertificateDer("demo-laptop".toByteArray()),
        keyKind = Computer.KeyKind.SOFTWARE,
        tags = listOf("portable"),
    )

    val computers: List<Computer> = listOf(studio, laptop)

    fun owns(device: String): Boolean = computers.any { it.device == device }

    fun home(device: String, nowMs: Long = System.currentTimeMillis()): Home? {
        val raw = when (device) {
            studio.device -> studioHomeJson(nowMs)
            laptop.device -> laptopHomeJson()
            else -> return null
        }
        val event = SheprdJson.decodeFromString<LiveEvent>(raw)
        return (event as? LiveEvent.HomeEvent)?.home
    }

    fun transcript(pane: String, nowMs: Long = System.currentTimeMillis()): Transcript? {
        val raw = when (pane) {
            "c2" -> questionChatJson(nowMs)
            "c5" -> laptopChatJson()
            "c1" -> weatherChatJson()
            else -> return null
        }
        return SheprdJson.decodeFromString<ChatSnapshot>(raw).transcript
    }

    fun screen(pane: String): TermScreen? {
        if (pane != "p3") return null
        val event = SheprdJson.decodeFromString<LiveEvent>(terminalJson)
        return (event as? LiveEvent.TermScreenEvent)?.toScreen()
    }

    private const val QUESTION_JSON = """{"call_id":"call-push","id":7,"title":"Run `git push origin fix/widget-refresh`?","options":[{"id":"allow","kind":"allow_once","name":"Allow once"},{"id":"always","kind":"allow_always","name":"Always allow"},{"id":"reject","kind":"reject_once","name":"Deny"}]}"""

    private fun studioHomeJson(nowMs: Long): String {
        val started = nowMs - 95_000L
        val ago = nowMs - 184_000L
        return """
        {"type":"home","home":{
          "api":1,"computer":"Studio","fingerprint":"${studio.fingerprint.hex}","connected":true,
          "waiting":1,"working":2,"version":"demo",
          "load":{"cores":12,"cpu":38,"load5_tenths":31,"memory":54},
          "workspaces":[
            {"id":"w1","label":"forecast","labels":["Widgets"],"branch":"main","cwd":"/Users/demo/forecast","session":"default",
             "worktree":{"key":"/Users/demo/forecast/.git","label":"forecast","is_linked_worktree":false},
             "pull_request":{"number":412,"url":"https://example.com/forecast/pull/412","tone":"waiting"},
             "chats":[
               {"pane":"c2","tab":"t2","title":"Ship the widget fix","labels":["Release"],"agent":"Claude","status":"working",
                "summary":{"connected":true,"status":{"state":"working"},"question":$QUESTION_JSON,
                           "questions":1,"last_text":"Tests pass. Pushing the branch for review.",
                           "turn_started_ms":$started,"usage_percent":31}},
               {"pane":"c1","tab":"t1","title":"Weather widget","agent":"Claude","status":"idle",
                "favorite":true,"unread":true,
                "summary":{"connected":true,"status":{"state":"idle"},"questions":0,
                           "last_text":"The widget now reloads after a background fetch."}}
             ],
             "terminals":[
               {"tab":"t3","label":"zsh","cwd":"/Users/demo/forecast","zoomed":false,"actions":[],
                "panes":[{"pane":"p3","label":null,"cwd":"/Users/demo/forecast","focused":true}]}
             ]},
            {"id":"w4","label":"chart legend","labels":["Widgets"],"branch":"feat/chart-legend","cwd":"/Users/demo/forecast-legend",
             "session":"default","uncommitted":true,"unopened_commits":2,
             "worktree":{"key":"/Users/demo/forecast/.git","label":"forecast","is_linked_worktree":true},
             "chats":[
               {"pane":"c4","tab":"t4","title":"Show the chart legend","agent":"Claude","status":"working",
                "summary":{"connected":true,"status":{"state":"working"},"questions":0,
                           "last_text":"Two sub-agents are mapping the chart views.",
                           "turn_started_ms":$ago}}
             ],
             "terminals":[]}
          ]}}
        """.trimIndent()
    }

    private fun laptopHomeJson(): String = """
        {"type":"home","home":{
          "api":1,"computer":"MacBook Air","fingerprint":"${laptop.fingerprint.hex}","connected":true,
          "waiting":0,"working":0,"version":"demo",
          "load":{"cores":8,"cpu":12,"load5_tenths":9,"memory":41},
          "workspaces":[
            {"id":"w5","label":"website","branch":"main","cwd":"/Users/demo/website","session":"default",
             "worktree":{"key":"/Users/demo/website/.git","label":"website","is_linked_worktree":false},
             "chats":[
               {"pane":"c5","tab":"t5","title":"Landing page copy","agent":"Codex","status":"idle",
                "summary":{"connected":true,"status":{"state":"idle"},"questions":0,
                           "last_text":"Rewrote the hero and the three feature blurbs."}}
             ],
             "terminals":[]}
          ]}}
    """.trimIndent()

    private fun questionChatJson(nowMs: Long): String = """
        {"pane":"c2","connected":true,"cursor":null,"transcript":{
          "agent":"Claude","auto_accept":false,"clients":1,"commands":[
            {"name":"review","description":"Review current changes"},
            {"name":"test","description":"Run the test suite"}
          ],"modes":{"available":[{"id":"default","name":"Default"},{"id":"plan","name":"Plan"}],"current":"default"},
          "options":[{"id":"model","name":"Model","category":"model","kind":{"type":"select","choices":[{"id":"opus","name":"Claude Opus"},{"id":"sonnet","name":"Claude Sonnet"}],"current":"opus"}}],
          "plan":[
            {"content":"Fix Glance widget refresh scheduling","priority":"high","status":"completed"},
            {"content":"Run unit tests & verify formatting","priority":"medium","status":"completed"},
            {"content":"Push branch and open pull request","priority":"medium","status":"in_progress"}
          ],
          "activities":[
            {"call_id":"sub-1","kind":"subagent","label":"Widget test runner","detail":"148 tests passed","started_ms":${nowMs - 40_000L},"finished_ms":${nowMs - 10_000L},"state":"finished"}
          ],
          "queued":[],"read_only":false,"session":null,"truncated":false,
          "status":{"state":"working"},"turn":{"started_ms":${nowMs - 95_000L}},
          "usage":{"cost":null,"size":200000,"used":62000},
          "permissions":[$QUESTION_JSON],
          "entries":[
            {"id":1,"kind":{"type":"user","text":"The widget fix looks good. Run the tests, then push the branch and open a pull request."}},
            {"id":2,"kind":{"type":"tool","call_id":"call-test","kind":"execute","status":"completed","title":"Run ./gradlew test","locations":["app/src/main/kotlin/Widget.kt"],"content":[{"type":"text","text":"148 tests passed in 3.8s"}]}},
            {"id":3,"kind":{"type":"agent","text":"::confetti\nAll :big[**148 tests**] pass, including the two new widget tests.\n\n:::gentle\nI'll push `fix/widget-refresh` and open the pull request next.\n:::"}}
          ]}}
    """.trimIndent()

    private fun weatherChatJson(): String = """
        {"pane":"c1","connected":true,"cursor":null,"transcript":{
          "agent":"Claude","auto_accept":false,"clients":1,"commands":[],"modes":null,"options":[],
          "plan":[],"queued":[],"read_only":false,"session":null,"truncated":false,
          "status":{"state":"idle"},"permissions":[],
          "usage":{"cost":null,"size":200000,"used":44000},
          "entries":[
            {"id":1,"kind":{"type":"user","text":"Make sure the Glance widget updates after background fetches."}},
            {"id":2,"kind":{"type":"agent","text":"Updated `NeedsYouWidget` to call `updateAll(context)` right after `Fleet` refreshes.\n\n- Added WorkManager periodic sync fallback\n- Preserved existing widget dimensions"}}
          ]}}
    """.trimIndent()

    private fun laptopChatJson(): String = """
        {"pane":"c5","connected":true,"cursor":null,"transcript":{
          "agent":"Codex","auto_accept":false,"clients":1,"commands":[],"modes":null,"options":[],
          "plan":[],"queued":[],"read_only":false,"session":null,"truncated":false,
          "status":{"state":"idle"},"permissions":[],
          "usage":{"cost":null,"size":200000,"used":18000},
          "entries":[
            {"id":1,"kind":{"type":"user","text":"Make the landing page copy shorter and friendlier."}},
            {"id":2,"kind":{"type":"agent","text":"Rewrote the hero and the three feature blurbs:\n\n- **Hero:** \"Your forecast, at a glance.\"\n- Each blurb is now one sentence.\n- The call to action reads \"Get the app\"."}}
          ]}}
    """.trimIndent()

    private const val terminalJson = """
        {"type":"term_screen","pane":"p3","columns":44,"rows":[
          [{"text":"~/forecast","fg":"cyan"},{"text":" "},{"text":"❯","fg":"green","bold":true},{"text":" ./gradlew test"}],
          [{"text":"Building for debugging...","dim":true}],
          [{"text":"BUILD SUCCESSFUL","fg":"green"},{"text":" (4.12s)","dim":true}],
          [{"text":"✔","fg":"green"},{"text":" ForecastTests (96 tests)"}],
          [{"text":"✔","fg":"green"},{"text":" ForecastWidgetTests (52 tests)"}],
          [{"text":"✔","fg":"green","bold":true},{"text":" 148 tests passed","bold":true},{"text":" in 3.8s","dim":true}],
          [{"text":""}],
          [{"text":"~/forecast","fg":"cyan"},{"text":" "},{"text":"❯","fg":"green","bold":true},{"text":" "}]
        ]}
    """
}
