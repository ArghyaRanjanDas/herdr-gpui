package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.DeleteForever
import androidx.compose.material.icons.filled.Difference
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.filled.OpenInNew
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material.icons.filled.Send
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import org.sheprd.model.AgentChoice
import org.sheprd.model.ChangeList
import org.sheprd.model.ChangeScope
import org.sheprd.model.ChangedFile
import org.sheprd.model.DiffLine
import org.sheprd.model.FileDiff
import org.sheprd.model.Home
import org.sheprd.model.NewChatRequest
import org.sheprd.model.PaneKey
import org.sheprd.model.PullRequestChecks
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.components.AgentBadgeIcon
import org.sheprd.remote.ui.components.LoadGauge
import org.sheprd.remote.ui.components.MachineStatusBadge
import org.sheprd.remote.ui.components.PullRequestPill
import org.sheprd.remote.ui.components.TagPill
import org.sheprd.remote.ui.components.UncommittedMark
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.theme.SheprdColors

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun WorkspaceDetailScreen(
    fleet: FleetController,
    key: WorkspaceKey,
    onBack: () -> Unit,
    onOpenChat: (PaneKey, String) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
    onOpenChanges: (WorkspaceKey) -> Unit,
    onOpenComputer: (String) -> Unit,
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    val machine = state.machines.firstOrNull { it.computer.device == key.device }
    val workspace = machine?.home?.workspaces?.firstOrNull { it.id == key.workspace }

    var agents by remember { mutableStateOf<List<AgentChoice>>(emptyList()) }
    var changedCount by remember { mutableStateOf<Int?>(null) }
    var renaming by remember { mutableStateOf(false) }
    var newName by remember { mutableStateOf("") }
    var confirmingClose by remember { mutableStateOf(false) }
    var confirmingDelete by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(key, machine?.status) {
        fleet.newOptions(key.device).onSuccess { agents = it.agents }
        if (workspace?.branch != null) {
            fleet.loadChanges(key.device, key.workspace, ChangeScope.UNCOMMITTED).onSuccess { changedCount = it.total }
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text(workspace?.label ?: "Workspace", maxLines = 1, overflow = TextOverflow.Ellipsis) },
            navigationIcon = {
                IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") }
            },
            actions = {
                if (workspace != null) {
                    IconButton(onClick = { newName = workspace.label; renaming = true }) {
                        Icon(Icons.Default.Edit, contentDescription = "Rename workspace")
                    }
                }
            },
        )

        if (machine == null || workspace == null) {
            Column(
                modifier = Modifier.fillMaxSize().padding(32.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text("This workspace is gone", style = MaterialTheme.typography.titleMedium)
                Text("It was closed in Sheprd or its computer is offline.", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            return
        }

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Summary card
            item {
                Card(
                    modifier = Modifier.fillMaxWidth(),
                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                ) {
                    Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(workspace.cwd, style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace), color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            workspace.branch?.let { TagPill(it) }
                            if (workspace.uncommitted == true) UncommittedMark()
                            workspace.pullRequest?.let { pr ->
                                Box(modifier = Modifier.clickable { openWebLink(context, pr.url, settings.linkOpening) }) {
                                    PullRequestPill(pr)
                                }
                            }
                        }
                        ListItem(
                            headlineContent = { Text(machine.computer.name) },
                            leadingContent = { Icon(Icons.Default.Computer, contentDescription = null) },
                            trailingContent = { MachineStatusBadge(machine.presentedStatus) },
                            modifier = Modifier.clickable { onOpenComputer(machine.computer.device) },
                        )
                        if (workspace.branch != null) {
                            ListItem(
                                headlineContent = { Text("Review Changes") },
                                supportingContent = { Text(changedCount?.let { "$it changed file(s)" } ?: "Uncommitted & branch diff") },
                                leadingContent = { Icon(Icons.Default.Difference, contentDescription = null) },
                                modifier = Modifier.clickable { onOpenChanges(key) },
                            )
                        }
                    }
                }
            }

            // Tabs section
            item {
                val count = workspace.chats.size + workspace.terminals.size
                Text(
                    if (count == 1) "1 tab" else "$count tabs",
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
            }

            items(workspace.chats, key = { "c:${it.pane}" }) { chat ->
                Card(
                    modifier = Modifier.fillMaxWidth().clickable { onOpenChat(PaneKey(key.device, chat.pane), chat.title) },
                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                ) {
                    Row(modifier = Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        AgentBadgeIcon(chat.agent, chat.status, asking = chat.summary?.question != null)
                        Column(Modifier.weight(1f)) {
                            Text(chat.title.ifBlank { chat.agent ?: "Chat" }, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(chat.summary?.lastText ?: chat.status.label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
            }

            items(workspace.terminals, key = { "t:${it.tab}" }) { term ->
                val pane = term.agentPane?.pane ?: return@items
                Card(
                    modifier = Modifier.fillMaxWidth().clickable {
                        if (term.agent?.opensAsChat == true) onOpenChat(PaneKey(key.device, pane), term.agent?.title ?: term.label)
                        else onOpenTerm(PaneKey(key.device, pane), term.label)
                    },
                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                ) {
                    Row(modifier = Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        if (term.agent != null) AgentBadgeIcon(term.agent!!.name, term.agent!!.status)
                        else Icon(Icons.Default.Terminal, contentDescription = null, modifier = Modifier.size(32.dp))
                        Column(Modifier.weight(1f)) {
                            Text(term.agent?.title ?: term.label, style = MaterialTheme.typography.titleSmall, maxLines = 1)
                            Text(term.agent?.preview ?: term.cwd ?: "Terminal", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                        }
                    }
                }
            }

            // Start new tab launcher
            item {
                Text("Start a tab", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                Spacer(Modifier.height(6.dp))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilledTonalButton(
                        enabled = !busy,
                        onClick = {
                            busy = true
                            scope.launch {
                                fleet.startTerminal(key.device, key.workspace)
                                    .onSuccess { onOpenTerm(it, "Terminal") }
                                    .onFailure { error = it.message }
                                busy = false
                            }
                        },
                    ) {
                        Icon(Icons.Default.Terminal, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Terminal")
                    }
                    agents.forEach { agent ->
                        Button(
                            enabled = !busy,
                            onClick = {
                                busy = true
                                scope.launch {
                                    fleet.startChat(key.device, key.workspace, NewChatRequest(agent = agent.id))
                                        .onSuccess { pane -> if (pane != null) onOpenChat(pane, agent.name) }
                                        .onFailure { error = it.message }
                                    busy = false
                                }
                            },
                        ) {
                            Icon(Icons.Default.Add, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(4.dp))
                            Text(agent.name)
                        }
                    }
                }
            }

            if (error != null) {
                item { Text(error!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
            }

            // Danger zone: Close Workspace / Delete Linked Worktree
            item {
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    OutlinedButton(onClick = { confirmingClose = true }, enabled = !busy) {
                        Icon(Icons.Default.Close, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Close Workspace")
                    }
                    if (workspace.worktree?.linked == true) {
                        Button(
                            onClick = { confirmingDelete = true },
                            enabled = !busy,
                            colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                        ) {
                            Icon(Icons.Default.DeleteForever, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("Delete Worktree")
                        }
                    }
                }
            }
        }
    }

    if (renaming && workspace != null) {
        val namerPane = workspace.chats.firstOrNull { it.summary?.connected == true }?.pane
        AlertDialog(
            onDismissRequest = { renaming = false },
            title = { Text("Rename Workspace") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(value = newName, onValueChange = { newName = it }, singleLine = true, label = { Text("Name") })
                    if (namerPane != null) {
                        TextButton(onClick = {
                            scope.launch {
                                fleet.suggestWorkspaceTitle(PaneKey(key.device, namerPane))
                                    .onSuccess { suggested -> newName = suggested }
                            }
                        }) {
                            Icon(Icons.Default.AutoAwesome, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("Ask Agent for Name")
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = newName.isNotBlank(),
                    onClick = {
                        renaming = false
                        scope.launch {
                            fleet.renameWorkspace(key.device, key.workspace, newName.trim())
                                .onFailure { error = it.message }
                        }
                    },
                ) { Text("Rename") }
            },
            dismissButton = { TextButton(onClick = { renaming = false }) { Text("Cancel") } },
        )
    }

    if (confirmingClose) {
        AlertDialog(
            onDismissRequest = { confirmingClose = false },
            title = { Text("Close workspace?") },
            text = { Text("Closes all tabs in this workspace. Files on disk remain intact.") },
            confirmButton = {
                TextButton(onClick = {
                    confirmingClose = false
                    scope.launch { fleet.closeWorkspace(key.device, key.workspace).onSuccess { onBack() } }
                }) { Text("Close", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirmingClose = false }) { Text("Cancel") } },
        )
    }

    if (confirmingDelete) {
        AlertDialog(
            onDismissRequest = { confirmingDelete = false },
            title = { Text("Delete linked worktree?") },
            text = { Text("Removes this Git worktree directory and closes its tabs.") },
            confirmButton = {
                TextButton(onClick = {
                    confirmingDelete = false
                    scope.launch { fleet.removeWorktree(key.device, key.workspace, discard = false).onSuccess { onBack() }.onFailure { error = it.message } }
                }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirmingDelete = false }) { Text("Cancel") } },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChangesScreen(
    fleet: FleetController,
    key: WorkspaceKey,
    onBack: () -> Unit,
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var changeScope by remember { mutableStateOf(ChangeScope.UNCOMMITTED) }
    var changes by remember { mutableStateOf<ChangeList?>(null) }
    var checks by remember { mutableStateOf<PullRequestChecks?>(null) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var selectedFile by remember { mutableStateOf<ChangedFile?>(null) }
    var fileDiff by remember { mutableStateOf<FileDiff?>(null) }
    var diffLoading by remember { mutableStateOf(false) }

    val workspace = state.machines.firstOrNull { it.computer.device == key.device }
        ?.home?.workspaces?.firstOrNull { it.id == key.workspace }

    LaunchedEffect(key, changeScope) {
        loading = true
        error = null
        fleet.loadChanges(key.device, key.workspace, changeScope)
            .onSuccess { changes = it }
            .onFailure { error = it.message }
        checks = fleet.loadChecks(key.device, key.workspace)
        loading = false
    }

    if (selectedFile != null) {
        LaunchedEffect(selectedFile, changeScope) {
            diffLoading = true
            fileDiff = fleet.loadFileDiff(key.device, key.workspace, selectedFile!!.path, changeScope).getOrNull()
            diffLoading = false
        }
        Column(Modifier.fillMaxSize()) {
            TopAppBar(
                title = { Text(selectedFile!!.path.substringAfterLast('/'), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                navigationIcon = {
                    IconButton(onClick = { selectedFile = null; fileDiff = null }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back to files")
                    }
                },
            )
            if (diffLoading) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            } else {
                val diff = fileDiff
                val lines = diff?.lines.orEmpty()
                val note = diff?.note
                LazyColumn(
                    modifier = Modifier.fillMaxSize().background(SheprdColors.TerminalBackground).horizontalScroll(rememberScrollState()),
                    contentPadding = PaddingValues(12.dp),
                ) {
                    if (note != null) {
                        item {
                            Text(
                                text = note,
                                color = Color(0xFF8B949E),
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.padding(bottom = 8.dp),
                            )
                        }
                    }
                    items(lines) { line ->
                        val bg = when (line.kind) {
                            DiffLine.Kind.ADDED -> Color(0xFF133A23)
                            DiffLine.Kind.REMOVED -> Color(0xFF44181E)
                            DiffLine.Kind.HUNK -> Color(0xFF1A2A42)
                            DiffLine.Kind.CONTEXT, DiffLine.Kind.META -> Color.Transparent
                        }
                        val fg = when (line.kind) {
                            DiffLine.Kind.ADDED -> Color(0xFF7EE787)
                            DiffLine.Kind.REMOVED -> Color(0xFFFF7B72)
                            DiffLine.Kind.HUNK -> Color(0xFF79C0FF)
                            DiffLine.Kind.META -> Color(0xFF8B949E)
                            DiffLine.Kind.CONTEXT -> SheprdColors.TerminalForeground
                        }
                        val numPrefix = when (line.kind) {
                            DiffLine.Kind.HUNK, DiffLine.Kind.META -> ""
                            else -> {
                                val oldCol = line.old?.toString()?.padStart(4) ?: "    "
                                val newCol = line.new?.toString()?.padStart(4) ?: "    "
                                "$oldCol $newCol "
                            }
                        }
                        val rendered = "$numPrefix${line.mark}${line.text}"
                        Text(
                            text = rendered.ifEmpty { " " },
                            color = fg,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            modifier = Modifier.fillMaxWidth().background(bg).padding(horizontal = 4.dp, vertical = 1.dp),
                        )
                    }
                }
            }
        }
        return
    }

    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("Changes") },
            navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") } },
        )

        SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
            ChangeScope.entries.forEachIndexed { idx, sc ->
                SegmentedButton(
                    selected = sc == changeScope,
                    onClick = { changeScope = sc },
                    shape = SegmentedButtonDefaults.itemShape(index = idx, count = ChangeScope.entries.size),
                ) { Text(sc.label) }
            }
        }

        if (loading) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
        } else if (error != null) {
            Text(error!!, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(16.dp))
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                checks?.checks?.takeIf { it.isNotEmpty() }?.let { list ->
                    item { Text("Pull Request Checks", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                    items(list) { check ->
                        Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                            Row(
                                modifier = Modifier.fillMaxWidth().padding(12.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                val icon = when {
                                    check.failed -> Icons.Default.Error
                                    check.passed -> Icons.Default.CheckCircle
                                    else -> Icons.Default.Schedule
                                }
                                val tint = when {
                                    check.failed -> SheprdColors.PrAttention
                                    check.passed -> SheprdColors.PrReady
                                    else -> SheprdColors.PrWaiting
                                }
                                Icon(icon, contentDescription = null, tint = tint)
                                Column(Modifier.weight(1f)) {
                                    Text(check.name, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(check.state.wire, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                                if (check.failed && check.job != null && workspace?.chats?.isNotEmpty() == true) {
                                    IconButton(onClick = {
                                        val pane = workspace.chats.first().pane
                                        scope.launch { fleet.sendFailingCheckLog(key.device, key.workspace, check.job!!, pane) }
                                    }) {
                                        Icon(Icons.Default.Send, contentDescription = "Send failing log to agent")
                                    }
                                }
                                check.url?.let { url ->
                                    IconButton(onClick = { openWebLink(context, url, settings.linkOpening) }) {
                                        Icon(Icons.Default.OpenInNew, contentDescription = "Open check")
                                    }
                                }
                            }
                        }
                    }
                }

                item {
                    val total = changes?.total ?: 0
                    Text(if (total == 1) "1 changed file" else "$total changed files", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                }

                items(changes?.files.orEmpty(), key = { it.path }) { file ->
                    Card(
                        modifier = Modifier.fillMaxWidth().clickable { selectedFile = file },
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                    ) {
                        Row(modifier = Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                Text(file.path.substringAfterLast('/'), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(file.path, style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace), color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                val added = file.added ?: 0
                                val removed = file.removed ?: 0
                                if (added > 0) Text("+$added", color = SheprdColors.PrReady, style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace))
                                if (removed > 0) Text("-$removed", color = SheprdColors.PrAttention, style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace))
                                if (file.shown != org.sheprd.model.DiffShown.TEXT) {
                                    Text(file.shown.wire, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelSmall)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ComputerDetailScreen(
    fleet: FleetController,
    device: String,
    onBack: () -> Unit,
) {
    val state by fleet.state.collectAsState()
    val machine = state.machines.firstOrNull { it.computer.device == device }
    var tagInput by remember { mutableStateOf("") }

    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text(machine?.computer?.name ?: "Computer") },
            navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") } },
        )
        if (machine == null) return
        val pc = machine.computer

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item {
                Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                            Text("Connection", style = MaterialTheme.typography.titleSmall)
                            MachineStatusBadge(machine.presentedStatus, machine.home?.waiting ?: 0)
                        }
                        Text("CA Fingerprint: ${pc.fingerprint.short}", style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace))
                        machine.activeOrigin?.let { Text("Active route: $it", style = MaterialTheme.typography.bodySmall) }
                        machine.home?.version?.let { Text("Sheprd version: $it", style = MaterialTheme.typography.bodySmall) }
                        machine.home?.load?.let { load ->
                            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                                LoadGauge("CPU", load.cpu)
                                LoadGauge("MEM", load.memory)
                            }
                        }
                    }
                }
            }
            item {
                Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                    ListItem(
                        headlineContent = { Text("Hold Alerts at Desk") },
                        supportingContent = { Text("Uses Bluetooth presence to pause phone notifications while near this computer.") },
                        trailingContent = {
                            Switch(
                                checked = pc.presence,
                                onCheckedChange = { on -> fleet.updateComputer(pc.device) { it.copy(presence = on) } },
                            )
                        },
                    )
                }
            }
            item {
                Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Tags", style = MaterialTheme.typography.titleSmall)
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedTextField(
                                value = tagInput,
                                onValueChange = { tagInput = it },
                                label = { Text("Add tag") },
                                singleLine = true,
                                modifier = Modifier.weight(1f),
                            )
                            FilledTonalButton(
                                enabled = tagInput.isNotBlank(),
                                onClick = {
                                    val clean = org.sheprd.model.ComputerTags.normalize(tagInput)
                                    if (clean.isNotEmpty()) {
                                        fleet.updateComputer(pc.device) { it.copy(tags = (it.tags + clean).distinct()) }
                                        tagInput = ""
                                    }
                                },
                            ) { Text("Add") }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            pc.tags.forEach { t ->
                                Box(Modifier.clickable { fleet.updateComputer(pc.device) { it.copy(tags = it.tags - t) } }) {
                                    TagPill("$t ×")
                                }
                            }
                        }
                    }
                }
            }
            item {
                Button(
                    onClick = { fleet.forgetComputer(pc); onBack() },
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("Forget ${pc.name}") }
            }
        }
    }
}
