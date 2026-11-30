package org.sheprd.remote.data

import android.content.Context
import android.os.Build
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.sheprd.fleetlog.FleetStatus
import org.sheprd.github.GitHubClient
import org.sheprd.github.PullRequestDetail
import org.sheprd.github.PullRequestLists
import org.sheprd.model.ApiModels
import org.sheprd.model.ChangeList
import org.sheprd.model.ChangeScope
import org.sheprd.model.ChatCommand
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatSnapshot
import org.sheprd.model.Computer
import org.sheprd.model.Cursor
import org.sheprd.model.DemoData
import org.sheprd.model.FileDiff
import org.sheprd.model.Home
import org.sheprd.model.LiveEvent
import org.sheprd.model.LiveRequest
import org.sheprd.model.LiveView
import org.sheprd.model.NewChatRequest
import org.sheprd.model.NewOptions
import org.sheprd.model.NewProjectRequest
import org.sheprd.model.NewSources
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.PairingLink
import org.sheprd.model.PaneKey
import org.sheprd.model.PullRequestChecks
import org.sheprd.model.SheprdJson
import org.sheprd.model.TermAction
import org.sheprd.model.TermPrompt
import org.sheprd.model.TermScreen
import org.sheprd.model.TermSize
import org.sheprd.model.TerminalItem
import org.sheprd.model.Transcript
import org.sheprd.model.applyChange
import org.sheprd.remote.net.DeviceKey
import org.sheprd.remote.net.NearbyDiscovery
import org.sheprd.remote.net.RelayManager
import org.sheprd.remote.net.RemoteClient
import org.sheprd.remote.net.UnauthorizedDeviceException
import org.sheprd.remote.push.PushCoordinator
import org.sheprd.remote.system.NeedsYouWidget
import org.sheprd.remote.system.SheprdNotifications
import org.sheprd.voice.VoiceCatalog
import java.util.concurrent.ConcurrentHashMap

enum class MachineLinkState {
    ONLINE,
    CONNECTING,
    OFFLINE,
    REVOKED,
    OUTDATED,
}

data class MachineState(
    val computer: Computer,
    val status: MachineLinkState = MachineLinkState.CONNECTING,
    val activeOrigin: String? = null,
    val home: Home? = null,
    val diagnostic: String? = null,
) {
    val presentedStatus: MachineLinkState
        get() = if (home?.needsUpdate == true) MachineLinkState.OUTDATED else status
}

data class ChatViewState(
    val key: PaneKey,
    val transcript: Transcript? = null,
    val cursor: Cursor? = null,
    val connected: Boolean = false,
    val problem: String? = null,
)

data class TermViewState(
    val key: PaneKey,
    val screen: TermScreen? = null,
    val size: TermSize? = null,
    val problem: String? = null,
)

sealed class PairingState {
    data object Idle : PairingState()
    data class Claiming(val origin: String) : PairingState()
    data class WaitingApproval(val computerName: String, val code: String) : PairingState()
    data class Paired(val computer: Computer) : PairingState()
    data class Failed(val message: String) : PairingState()
}

data class FleetUiState(
    val machines: List<MachineState> = emptyList(),
    val demoMode: Boolean = false,
    val syncing: Boolean = false,
    val notice: String? = null,
    val fleetStatus: FleetStatus = FleetStatus(),
    val pullRequests: PullRequestLists? = null,
    val pullRequestsLoading: Boolean = false,
    val pullRequestsError: String? = null,
) {
    val hasComputers: Boolean get() = machines.isNotEmpty()
    val waitingCount: Int get() = machines.sumOf { it.home?.waiting ?: 0 }

    val chatItems: List<ChatItem>
        get() = machines.flatMap { m ->
            m.home?.workspaces.orEmpty().flatMap { ws ->
                ws.chats.map { ChatItem(m.computer, ws, it) }
            }
        }

    val terminalItems: List<TerminalItem>
        get() = machines.flatMap { m ->
            m.home?.workspaces.orEmpty().flatMap { ws ->
                ws.terminals.map { TerminalItem(m.computer, ws, it) }
            }
        }

    val agentTerminals: List<TerminalItem>
        get() = terminalItems.filter { it.agent != null }

    fun voiceCatalog(): VoiceCatalog = VoiceCatalog(
        computers = machines.map { VoiceCatalog.Host(it.computer.device, it.computer.name) },
        chats = chatItems.map { VoiceCatalog.Chat(it.key, it.chat.title, it.computer.name, it.question != null) },
        repositories = machines.flatMap { m ->
            m.home?.workspaces.orEmpty().map { ws ->
                VoiceCatalog.Repo(m.computer.device, ws.worktree?.label ?: ws.label, ws.cwd)
            }
        },
    )
}

/**
 * Multi-computer connection coordinator (`Fleet` + `ComputerLink` + `DemoFleet` + `GitHubDirect`):
 * - Opens instantly from cached homes on disk
 * - Races saved origins per computer with capped exponential backoff
 * - Maintains one authenticated `/api/v2/live` WebSocket per computer
 * - Coalesces latest UI state via [StateFlow] and pushes updates to Glance Widget & Live Progress notifications.
 */
class FleetController(
    private val context: Context,
    val repository: AppRepository,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    val nearby = NearbyDiscovery(context)
    val github = GitHubClient()
    val push = PushCoordinator(context)
    val relayManager = RelayManager(context)

    val settings: StateFlow<UserSettings> = repository.settingsFlow
        .stateIn(scope, SharingStarted.Eagerly, UserSettings())

    private val _state = MutableStateFlow(FleetUiState())
    val state: StateFlow<FleetUiState> = _state.asStateFlow()

    private val _pairing = MutableStateFlow<PairingState>(PairingState.Idle)
    val pairing: StateFlow<PairingState> = _pairing.asStateFlow()

    private val chats = ConcurrentHashMap<PaneKey, MutableStateFlow<ChatViewState>>()
    private val terms = ConcurrentHashMap<PaneKey, MutableStateFlow<TermViewState>>()
    private val activeLinks = ConcurrentHashMap<String, LinkRunner>()
    private val cachedSessions = ConcurrentHashMap<String, Pair<RemoteClient, String>>()
    private val subscribedViews = ConcurrentHashMap<String, MutableSet<LiveView>>()

    init {
        val saved = repository.loadComputers()
        val cachedHomes = repository.loadCachedHomes()
        if (saved.isNotEmpty()) {
            _state.update {
                it.copy(
                    machines = saved.map { pc ->
                        MachineState(computer = pc, status = MachineLinkState.CONNECTING, home = cachedHomes[pc.device])
                    },
                )
            }
            saved.forEach { startLink(it) }
        }
        push.refreshFcmTokenIfAvailable { onFcmTokenRefreshed(it) }
    }

    fun startDemo() {
        stopAllLinks()
        val demoMachines = DemoData.computers.map { pc ->
            MachineState(
                computer = pc,
                status = MachineLinkState.ONLINE,
                activeOrigin = DemoData.ORIGIN,
                home = DemoData.home(pc.device),
            )
        }
        _state.update {
            it.copy(
                machines = demoMachines,
                demoMode = true,
                pullRequests = GitHubClient.demoLists,
            )
        }
        syncSystemSurfaces()
    }

    fun exitDemo() {
        val saved = repository.loadComputers()
        _state.update {
            it.copy(
                demoMode = false,
                machines = saved.map { pc -> MachineState(pc, MachineLinkState.CONNECTING) },
                pullRequests = null,
            )
        }
        saved.forEach { startLink(it) }
        syncSystemSurfaces()
    }

    fun clearNotice() {
        _state.update { it.copy(notice = null) }
    }

    fun resetPairing() {
        _pairing.value = PairingState.Idle
    }

    fun pairWithLink(rawLink: String) {
        scope.launch {
            try {
                val link = PairingLink.parse(rawLink)
                _pairing.value = PairingState.Claiming(link.origin)
                val key = DeviceKey.create()
                val relayKeys = relayManager.createEphemeralKeys()
                val client = RemoteClient(link.origin, link.fingerprint)
                val deviceName = "${Build.MANUFACTURER.replaceFirstChar { it.uppercaseChar() }} ${Build.MODEL}"
                val claim = client.claim(
                    ApiModels.ClaimRequest(
                        token = link.token,
                        name = deviceName,
                        publicKey = key.publicKeyBase64Url,
                        relay = relayKeys.wirePublic(),
                    ),
                )
                _pairing.value = PairingState.WaitingApproval("Computer", claim.code)

                // Poll for desktop dual-approval up to 3 minutes
                repeat(120) {
                    delay(1500)
                    val status = client.claimStatus(claim.claim)
                    when (status.state) {
                        "approved" -> {
                            val deviceId = status.device ?: error("Missing device id")
                            runCatching { relayManager.saveKeys(deviceId, relayKeys) }
                            val pc = Computer(
                                device = deviceId,
                                name = status.computer ?: "Computer",
                                origins = status.origins?.ifEmpty { listOf(link.origin) } ?: listOf(link.origin),
                                fingerprint = status.fingerprint ?: link.fingerprint,
                                keyKind = key.kind,
                                keyRef = key.keyRef,
                            )
                            addComputer(pc)
                            _pairing.value = PairingState.Paired(pc)
                            return@launch
                        }

                        "denied" -> {
                            _pairing.value = PairingState.Failed("Pairing was denied on the computer.")
                            return@launch
                        }

                        "expired" -> {
                            _pairing.value = PairingState.Failed("Pairing request expired. Try again.")
                            return@launch
                        }
                    }
                }
                _pairing.value = PairingState.Failed("Timed out waiting for approval on the computer.")
            } catch (e: Exception) {
                _pairing.value = PairingState.Failed(e.message ?: "Pairing failed")
            }
        }
    }

    fun addComputer(computer: Computer) {
        if (_state.value.demoMode) exitDemo()
        val updated = repository.loadComputers().filterNot { it.device == computer.device } + computer
        repository.saveComputers(updated)
        _state.update { st ->
            st.copy(machines = st.machines.filterNot { it.computer.device == computer.device } + MachineState(computer))
        }
        startLink(computer)
    }

    fun forgetComputer(computer: Computer) {
        if (DemoData.owns(computer.device)) {
            exitDemo()
            return
        }
        activeLinks.remove(computer.device)?.stop()
        cachedSessions.remove(computer.device)
        DeviceKey.delete(computer)
        push.onComputerRemoved(computer.device)
        relayManager.removeComputer(computer.device)
        val remaining = repository.loadComputers().filterNot { it.device == computer.device }
        repository.saveComputers(remaining)
        _state.update { st -> st.copy(machines = st.machines.filterNot { it.computer.device == computer.device }) }
        syncSystemSurfaces()
    }

    fun updateComputer(device: String, transform: (Computer) -> Computer) {
        val current = repository.loadComputers()
        val updated = current.map { if (it.device == device) transform(it) else it }
        repository.saveComputers(updated)
        _state.update { st ->
            st.copy(machines = st.machines.map { m -> if (m.computer.device == device) m.copy(computer = transform(m.computer)) else m })
        }
    }

    fun refreshAll() {
        if (_state.value.demoMode) return
        _state.value.machines.forEach { m ->
            activeLinks[m.computer.device]?.reconnectNow() ?: startLink(m.computer)
        }
    }

    fun observeChat(key: PaneKey): StateFlow<ChatViewState> {
        val flow = chats.getOrPut(key) { MutableStateFlow(ChatViewState(key)) }
        if (DemoData.owns(key.device)) {
            val transcript = DemoData.transcript(key.pane)
            flow.value = ChatViewState(
                key = key,
                transcript = transcript,
                connected = transcript != null,
                problem = if (transcript == null) "This demo chat has no sample transcript." else null,
            )
            return flow.asStateFlow()
        }
        subscribe(key.device, LiveView.Chat(key.pane))
        scope.launch {
            runCatching {
                val (client, bearer) = sessionFor(key.device)
                val snap: ChatSnapshot = client.getChat(key.pane, bearer)
                flow.update {
                    it.copy(transcript = snap.transcript, cursor = snap.cursor, connected = snap.connected, problem = null)
                }
            }.onFailure { err ->
                flow.update { if (it.transcript == null) it.copy(problem = err.message) else it }
            }
        }
        return flow.asStateFlow()
    }

    fun closeChat(key: PaneKey) {
        if (!DemoData.owns(key.device)) unsubscribe(key.device, LiveView.Chat(key.pane))
    }

    fun observeTerm(key: PaneKey, size: TermSize? = null): StateFlow<TermViewState> {
        val flow = terms.getOrPut(key) { MutableStateFlow(TermViewState(key, size = size)) }
        if (DemoData.owns(key.device)) {
            val screen = DemoData.screen(key.pane)
            flow.value = TermViewState(key, screen = screen, size = size)
            return flow.asStateFlow()
        }
        subscribe(key.device, LiveView.Term(key.pane), size = size)
        return flow.asStateFlow()
    }

    fun closeTerm(key: PaneKey) {
        if (!DemoData.owns(key.device)) unsubscribe(key.device, LiveView.Term(key.pane))
    }

    fun scrollTerm(key: PaneKey, lines: Int) {
        if (DemoData.owns(key.device)) return
        activeLinks[key.device]?.send(LiveRequest.TermScroll(key.pane, lines))
    }

    suspend fun sendChatCommand(key: PaneKey, command: ChatCommand): String? {
        if (DemoData.owns(key.device)) return "Demo mode — pair a real computer to send commands."
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.sendCommand(command, key.pane, bearer)
        }.getOrElse { it.message ?: "Command failed" }
    }

    suspend fun uploadAndPrompt(key: PaneKey, text: String, images: List<ByteArray>): String? {
        if (DemoData.owns(key.device)) return "Demo mode — pair a real computer to send prompts."
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            val ids = images.map { client.uploadChatImage(it, key.pane, bearer) }
            client.sendCommand(ChatCommand.Prompt(text, ids), key.pane, bearer)
        }.getOrElse { it.message ?: "Could not send prompt" }
    }

    suspend fun sendTermKeys(key: PaneKey, keys: List<String>) {
        if (DemoData.owns(key.device)) return
        runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termKeys(keys, key.pane, bearer)
        }
    }

    suspend fun sendTermPaste(key: PaneKey, text: String) {
        if (DemoData.owns(key.device)) return
        runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termPaste(text, key.pane, bearer)
        }
    }

    suspend fun sendTermAction(key: PaneKey, action: TermAction): String? {
        if (DemoData.owns(key.device)) return null
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termAction(action, key.pane, bearer)
        }.getOrNull()
    }

    suspend fun uploadTermFile(key: PaneKey, bytes: ByteArray, fileName: String? = null) {
        if (DemoData.owns(key.device)) return
        runCatching {
            val (client, bearer) = sessionFor(key.device)
            if (fileName == null) client.termUploadImage(bytes, key.pane, bearer)
            else client.termUploadFile(bytes, fileName, key.pane, bearer)
        }.onFailure { err -> _state.update { it.copy(notice = err.message) } }
    }

    suspend fun loadTermPrompt(key: PaneKey): TermPrompt? {
        if (DemoData.owns(key.device)) return null
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termPrompt(key.pane, bearer)
        }.getOrNull()
    }

    suspend fun chooseTermPrompt(key: PaneKey, prompt: TermPrompt, choice: TermPrompt.Choice, text: String?): String? {
        if (DemoData.owns(key.device)) return "Demo mode"
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termChoose(choice, prompt, text, key.pane, bearer)
            null
        }.getOrElse { it.message }
    }

    suspend fun convertTerminalToChat(device: String, offer: Home.TerminalRow.ConvertOffer): Result<String?> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.convertToChat(offer, bearer)
        }
    }

    fun setFavorite(key: PaneKey, favorite: Boolean) {
        if (DemoData.owns(key.device)) return
        scope.launch {
            runCatching {
                val (client, bearer) = sessionFor(key.device)
                client.setFavorite(favorite, key.pane, bearer)
            }
        }
    }

    fun setRead(device: String, panes: List<String>, read: Boolean) {
        if (DemoData.owns(device) || panes.isEmpty()) return
        scope.launch {
            runCatching {
                val (client, bearer) = sessionFor(device)
                client.setRead(read, panes, bearer)
            }
        }
    }

    fun summarizeChat(key: PaneKey) {
        if (DemoData.owns(key.device)) return
        scope.launch {
            runCatching {
                val (client, bearer) = sessionFor(key.device)
                client.summarize(key.pane, bearer)
            }.onFailure { err -> _state.update { it.copy(notice = err.message) } }
        }
    }

    suspend fun suggestWorkspaceTitle(key: PaneKey): Result<String> {
        if (DemoData.owns(key.device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.suggestTitle(key.pane, bearer)
        }
    }

    suspend fun renameWorkspace(device: String, workspaceId: String, label: String): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.renameWorkspace(workspaceId, label, bearer)
        }
    }

    suspend fun closeWorkspace(device: String, workspaceId: String): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.closeWorkspace(workspaceId, bearer)
        }
    }

    suspend fun removeWorktree(device: String, workspaceId: String, discard: Boolean): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.removeWorktree(workspaceId, discard, bearer)
        }
    }

    suspend fun newOptions(device: String): Result<NewOptions> {
        if (DemoData.owns(device)) {
            return Result.success(
                NewOptions(
                    agents = VoiceCatalog.defaultAgents,
                    recent = listOf("/Users/demo/sheprd"),
                    roots = listOf(NewOptions.Root(path = "/Users/demo", folders = listOf("/Users/demo/sheprd"))),
                ),
            )
        }
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.newOptions(bearer)
        }
    }

    suspend fun newSources(device: String, cwd: String): NewSources? {
        if (DemoData.owns(device)) return NewSources(branches = listOf("main", "feat/chart-legend"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.newSources(cwd, bearer)
        }.getOrNull()
    }

    suspend fun createProject(device: String, req: NewProjectRequest): Result<String> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.createProject(req, bearer)
        }
    }

    suspend fun createWorkspace(device: String, req: NewWorkspaceRequest): Result<PaneKey?> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            val created = client.createWorkspace(req, bearer)
            created.pane?.let { PaneKey(device, it) }
        }
    }

    suspend fun startChat(device: String, workspaceId: String, req: NewChatRequest): Result<PaneKey?> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            val created = client.startChat(req, workspaceId, bearer)
            created.pane?.let { PaneKey(device, it) }
        }
    }

    suspend fun startTerminal(device: String, workspaceId: String): Result<PaneKey> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            PaneKey(device, client.newTerminal(workspaceId, bearer))
        }
    }

    suspend fun loadChanges(device: String, workspaceId: String, scope: ChangeScope): Result<ChangeList> {
        if (DemoData.owns(device)) {
            return Result.success(
                ChangeList(
                    total = 2,
                    base = "main",
                    files = listOf(
                        org.sheprd.model.ChangedFile(path = "app/src/main/kotlin/NeedsYouWidget.kt", status = "modified", added = 48, removed = 12),
                        org.sheprd.model.ChangedFile(path = "app/src/test/kotlin/WidgetTest.kt", status = "added", added = 44, removed = 2),
                    ),
                ),
            )
        }
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.changes(workspaceId, scope, bearer)
        }
    }

    suspend fun loadFileDiff(device: String, workspaceId: String, path: String, scope: ChangeScope): Result<FileDiff> {
        if (DemoData.owns(device)) {
            return Result.success(
                FileDiff(
                    path = path,
                    lines = listOf(
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.HUNK, text = "@@ -12,6 +12,10 @@ class NeedsYouWidget : GlanceAppWidget() {"),
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.CONTEXT, old = 12, new = 12, text = "    override suspend fun provideGlance(context: Context, id: GlanceId) {"),
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.REMOVED, old = 13, text = "        val count = 0"),
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.ADDED, new = 13, text = "        val state = SheprdApp.from(context).fleet.state.value"),
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.ADDED, new = 14, text = "        val count = state.waitingCount"),
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.CONTEXT, old = 14, new = 15, text = "        provideContent { WidgetBody(count) }"),
                    ),
                ),
            )
        }
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.fileDiff(path, workspaceId, scope, bearer)
        }
    }

    suspend fun loadChecks(device: String, workspaceId: String): PullRequestChecks? {
        if (DemoData.owns(device)) return null
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.checks(workspaceId, bearer)
        }.getOrNull()
    }

    suspend fun sendFailingCheckLog(device: String, workspaceId: String, job: Long, targetPane: String): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            val excerpt = client.checkLog(job, workspaceId, bearer)
            val prompt = "The CI check `${excerpt.name ?: "job #$job"}` failed. Here is the log excerpt:\n\n```\n${excerpt.excerpt}\n```\n\nPlease investigate and fix it."
            client.sendCommand(ChatCommand.Prompt(prompt), targetPane, bearer)
            Unit
        }
    }

    fun refreshPullRequests() {
        if (_state.value.demoMode) {
            _state.update { it.copy(pullRequests = GitHubClient.demoLists, pullRequestsError = null) }
            return
        }
        scope.launch {
            _state.update { it.copy(pullRequestsLoading = true, pullRequestsError = null) }
            val cfg = settings.value
            var token = cfg.githubToken
            val host = cfg.githubHost.ifBlank { "github.com" }

            // Try leasing a GitHub token from any online paired computer if user has not signed in directly
            if (token.isBlank()) {
                for (m in _state.value.machines) {
                    if (m.status != MachineLinkState.ONLINE) continue
                    val leased = runCatching {
                        val (client, bearer) = sessionFor(m.computer.device)
                        client.githubTokenLease(host, bearer).token
                    }.getOrNull()
                    if (!leased.isNullOrBlank()) {
                        token = leased
                        break
                    }
                }
            }

            if (token.isBlank()) {
                _state.update { it.copy(pullRequestsLoading = false, pullRequestsError = null) }
                return@launch
            }

            runCatching { github.fetchPullLists(token, host) }
                .onSuccess { lists -> _state.update { it.copy(pullRequests = lists, pullRequestsLoading = false) } }
                .onFailure { err -> _state.update { it.copy(pullRequestsLoading = false, pullRequestsError = err.message) } }
        }
    }

    suspend fun loadPullRequestDetail(host: String, owner: String, repo: String, number: Long): Result<PullRequestDetail> {
        val cfg = settings.value
        val token = cfg.githubToken.ifBlank {
            _state.value.machines.firstNotNullOfOrNull { m ->
                runCatching {
                    val (c, b) = sessionFor(m.computer.device)
                    c.githubTokenLease(host, b).token
                }.getOrNull()
            }.orEmpty()
        }
        if (token.isBlank()) return Result.failure(IllegalStateException("Sign in to GitHub in Settings to inspect pull request details."))
        return runCatching { github.fetchPullDetail(token, host, owner, repo, number) }
    }

    fun clearCache() {
        repository.clearCache()
        _state.update { it.copy(notice = "Cache cleared") }
    }

    private suspend fun sessionFor(device: String): Pair<RemoteClient, String> {
        cachedSessions[device]?.let { return it }
        val machine = _state.value.machines.firstOrNull { it.computer.device == device }
            ?: error("Unknown computer")
        val key = DeviceKey.load(machine.computer)
        var lastError: Exception = IllegalStateException("Computer is offline")
        val directOrigins = machine.computer.sessionOrigins(machine.activeOrigin)
        val fallbackOrigins = relayManager.proxyOrigins(machine.computer)
        for (origin in (directOrigins + fallbackOrigins).distinct()) {
            try {
                val client = RemoteClient(origin, machine.computer.fingerprint)
                val session = client.startSession(machine.computer.device, key)
                val pair = client to session.token
                cachedSessions[device] = pair
                return pair
            } catch (e: UnauthorizedDeviceException) {
                updateMachineStatus(device, MachineLinkState.REVOKED, diagnostic = e.message)
                throw e
            } catch (e: Exception) {
                lastError = e
            }
        }
        throw lastError
    }

    private fun startLink(computer: Computer) {
        activeLinks.remove(computer.device)?.stop()
        val runner = LinkRunner(computer)
        activeLinks[computer.device] = runner
        runner.start()
    }

    private fun stopAllLinks() {
        activeLinks.values.forEach { it.stop() }
        activeLinks.clear()
        cachedSessions.clear()
        relayManager.closeAll()
    }

    private fun subscribe(device: String, view: LiveView, size: TermSize? = null) {
        subscribedViews.getOrPut(device) { ConcurrentHashMap.newKeySet() }.add(view)
        activeLinks[device]?.send(LiveRequest.Subscribe(view, size = size))
    }

    private fun unsubscribe(device: String, view: LiveView) {
        subscribedViews[device]?.remove(view)
        activeLinks[device]?.send(LiveRequest.Unsubscribe(view))
    }

    private fun updateMachineStatus(device: String, status: MachineLinkState, origin: String? = null, diagnostic: String? = null) {
        _state.update { st ->
            st.copy(
                machines = st.machines.map { m ->
                    if (m.computer.device == device) {
                        m.copy(
                            status = status,
                            activeOrigin = origin ?: m.activeOrigin,
                            diagnostic = diagnostic,
                        )
                    } else m
                },
            )
        }
    }

    private fun handleLiveEvent(device: String, event: LiveEvent) {
        when (event) {
            is LiveEvent.HomeEvent -> {
                _state.update { st ->
                    st.copy(
                        machines = st.machines.map { m ->
                            if (m.computer.device == device) m.copy(home = event.home, status = MachineLinkState.ONLINE, diagnostic = null) else m
                        },
                    )
                }
                val cacheMap = _state.value.machines.mapNotNull { m -> m.home?.let { m.computer.device to it } }.toMap()
                repository.saveCachedHomes(cacheMap)
                syncSystemSurfaces()
            }

            is LiveEvent.ChatSnapshotEvent -> {
                val key = PaneKey(device, event.pane)
                chats.getOrPut(key) { MutableStateFlow(ChatViewState(key)) }.value =
                    ChatViewState(key, event.transcript, event.cursor, event.connected, null)
            }

            is LiveEvent.ChatResumed -> {
                val key = PaneKey(device, event.pane)
                chats[key]?.update { it.copy(cursor = event.cursor, connected = event.connected, problem = null) }
            }

            is LiveEvent.ChatChanges -> {
                val key = PaneKey(device, event.pane)
                chats[key]?.update { st ->
                    var transcript = st.transcript ?: return@update st
                    var cursor = st.cursor
                    for (cc in event.changes) {
                        transcript = runCatching { transcript.applyChange(cc.change) }.getOrDefault(transcript)
                        cursor = cc.cursor
                    }
                    st.copy(transcript = transcript, cursor = cursor)
                }
            }

            is LiveEvent.ChatConnection -> {
                chats[PaneKey(device, event.pane)]?.update { it.copy(connected = event.connected) }
            }

            is LiveEvent.TermScreenEvent -> {
                val key = PaneKey(device, event.pane)
                terms.getOrPut(key) { MutableStateFlow(TermViewState(key)) }.update {
                    it.copy(screen = event.toScreen(), problem = null)
                }
            }

            is LiveEvent.ErrorEvent -> {
                when (val refused = event.refusedView()) {
                    is LiveView.Chat -> chats[PaneKey(device, refused.pane)]?.update { it.copy(problem = event.message) }
                    is LiveView.Term -> terms[PaneKey(device, refused.pane)]?.update { it.copy(problem = event.message) }
                    else -> _state.update { it.copy(notice = event.message) }
                }
            }

            is LiveEvent.Bye -> {
                cachedSessions.remove(device)
                if (event.reason == "revoked") {
                    updateMachineStatus(device, MachineLinkState.REVOKED, diagnostic = "Device was revoked on computer")
                }
            }

            is LiveEvent.Reload -> {
                val view = event.liveView()
                activeLinks[device]?.send(LiveRequest.Subscribe(view))
            }
        }
    }

    private fun syncSystemSurfaces() {
        val st = _state.value
        val cfg = settings.value
        scope.launch {
            runCatching { NeedsYouWidget.refresh(context) }
            runCatching { SheprdNotifications.syncLiveProgress(context, st, cfg) }
        }
    }

    /** Called when FCM issues or rotates this phone's registration token. */
    fun onFcmTokenRefreshed(token: String) {
        push.onFcmToken(token)
        syncAllPushRegistrations()
    }

    /** Turns Push Relay on or off across all paired computers (clearing & revoking handles when off). */
    fun setPushRelayEnabled(enabled: Boolean) {
        scope.launch {
            repository.updateSettings { it.copy(pushRelayEnabled = enabled) }
            if (!enabled) {
                val online = _state.value.machines.mapNotNull { m ->
                    val (client, bearer) = cachedSessions[m.computer.device] ?: return@mapNotNull null
                    Triple(m.computer, client, bearer)
                }
                push.disablePushRelay(online)
            } else {
                push.refreshFcmTokenIfAvailable { onFcmTokenRefreshed(it) }
                syncAllPushRegistrations()
            }
        }
    }

    /** Sends a sealed test push from the specified paired computer through the push relay. */
    fun sendComputerTestPush(deviceId: String) {
        scope.launch {
            val machine = _state.value.machines.firstOrNull { it.computer.device == deviceId } ?: return@launch
            val (client, bearer) = runCatching { sessionFor(deviceId) }.getOrNull() ?: return@launch
            push.sendComputerTestPush(machine.computer, client, bearer)
        }
    }

    /** Sends a self-test push straight from this phone through the push relay. */
    fun sendSelfTestPush() {
        scope.launch { push.sendSelfTestPush() }
    }

    private fun syncAllPushRegistrations() {
        if (_state.value.demoMode) return
        scope.launch {
            for (m in _state.value.machines) {
                val (client, bearer) = cachedSessions[m.computer.device] ?: continue
                push.syncComputerRegistration(
                    computer = m.computer,
                    client = client,
                    bearer = bearer,
                    isPushRelayEnabled = { settings.value.pushRelayEnabled },
                    liveStyle = { settings.value.liveStyle },
                )
            }
        }
    }

    private inner class LinkRunner(private val computer: Computer) {
        private var job: Job? = null
        @Volatile private var ws: WebSocket? = null

        fun start() {
            job?.cancel()
            job = scope.launch {
                var backoffMs = 1500L
                while (isActive) {
                    updateMachineStatus(computer.device, MachineLinkState.CONNECTING)
                    try {
                        val (client, bearer) = sessionFor(computer.device)
                        val done = kotlinx.coroutines.CompletableDeferred<Unit>()
                        val socket = client.openLiveSocket(
                            bearer,
                            object : WebSocketListener() {
                                override fun onOpen(webSocket: WebSocket, response: Response) {
                                    ws = webSocket
                                    backoffMs = 1500L
                                    updateMachineStatus(computer.device, MachineLinkState.ONLINE, origin = client.origin)
                                    webSocket.send(LiveRequest.Subscribe(LiveView.Home).toJsonObject().toString())
                                    subscribedViews[computer.device]?.forEach { v ->
                                        webSocket.send(LiveRequest.Subscribe(v).toJsonObject().toString())
                                    }
                                    scope.launch {
                                        val currentComputer = _state.value.machines
                                            .firstOrNull { it.computer.device == computer.device }
                                            ?.computer ?: computer
                                        push.syncComputerRegistration(
                                            computer = currentComputer,
                                            client = client,
                                            bearer = bearer,
                                            isPushRelayEnabled = { settings.value.pushRelayEnabled },
                                            liveStyle = { settings.value.liveStyle },
                                        )
                                        val updatedRelay = relayManager.syncRelayEnrollment(currentComputer, client, bearer)
                                        if (updatedRelay != null && updatedRelay != currentComputer.relay) {
                                            updateComputer(computer.device) { it.copy(relay = updatedRelay) }
                                        }
                                    }
                                }

                                override fun onMessage(webSocket: WebSocket, text: String) {
                                    runCatching { SheprdJson.decodeFromString<LiveEvent>(text) }
                                        .onSuccess { handleLiveEvent(computer.device, it) }
                                }

                                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                                    ws = null
                                    cachedSessions.remove(computer.device)
                                    updateMachineStatus(computer.device, MachineLinkState.OFFLINE, diagnostic = t.message)
                                    done.complete(Unit)
                                }

                                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                                    ws = null
                                    done.complete(Unit)
                                }
                            },
                        )
                        ws = socket
                        done.await()
                    } catch (e: UnauthorizedDeviceException) {
                        updateMachineStatus(computer.device, MachineLinkState.REVOKED, diagnostic = e.message)
                        return@launch
                    } catch (e: Exception) {
                        updateMachineStatus(computer.device, MachineLinkState.OFFLINE, diagnostic = e.message)
                    }
                    delay(backoffMs)
                    backoffMs = (backoffMs * 2).coerceAtMost(30_000L)
                }
            }
        }

        fun send(request: LiveRequest) {
            ws?.send(request.toJsonObject().toString())
        }

        fun reconnectNow() {
            ws?.close(1000, "reconnect")
            start()
        }

        fun stop() {
            job?.cancel()
            ws?.close(1000, "stopped")
            ws = null
        }
    }
}
