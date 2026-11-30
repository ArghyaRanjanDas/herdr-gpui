package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.CreateNewFolder
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.NotificationsPaused
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.Computer
import org.sheprd.model.ComputerTags
import org.sheprd.model.Home
import org.sheprd.model.WorkspaceKey
import org.sheprd.model.sessionGroups
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.ui.components.LoadGauge
import org.sheprd.remote.ui.components.MachineStatusBadge
import org.sheprd.remote.ui.components.PullRequestPill
import org.sheprd.remote.ui.components.RepositoryAvatar
import org.sheprd.remote.ui.components.TagPill
import org.sheprd.remote.ui.components.UncommittedMark
import org.sheprd.remote.ui.components.UnopenedPrPill
import org.sheprd.remote.ui.components.WorkspaceStatusMark

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun WorkspacesScreen(
    fleet: FleetController,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenComputer: (String) -> Unit,
    onNewProject: (String) -> Unit,
    onNewWorkspace: (String?, String?) -> Unit,
) {
    val state by fleet.state.collectAsState()
    var query by remember { mutableStateOf("") }
    var selectedTag by remember { mutableStateOf<String?>(null) }
    var collapsed by remember { mutableStateOf(setOf<String>()) }
    var forgetting by remember { mutableStateOf<Computer?>(null) }

    val allTags = remember(state.machines) { ComputerTags.all(state.machines.map { it.computer }) }
    val machines = remember(state.machines, selectedTag) {
        if (selectedTag == null) state.machines
        else state.machines.filter { selectedTag in it.computer.tags }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("Workspaces", fontWeight = FontWeight.SemiBold) },
            actions = {
                IconButton(onClick = { onNewWorkspace(null, null) }, enabled = state.machines.isNotEmpty()) {
                    Icon(Icons.Default.Add, contentDescription = "New Workspace")
                }
            },
        )

        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = { Text("Filter workspaces, repos, branches…") },
            leadingIcon = { Icon(Icons.Default.Search, contentDescription = null) },
            singleLine = true,
            shape = MaterialTheme.shapes.large,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        )

        if (allTags.isNotEmpty()) {
            LazyRow(
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                item {
                    FilterChip(selected = selectedTag == null, onClick = { selectedTag = null }, label = { Text("All") })
                }
                items(allTags) { tag ->
                    FilterChip(
                        selected = selectedTag == tag,
                        onClick = { selectedTag = if (selectedTag == tag) null else tag },
                        label = { Text(tag) },
                    )
                }
            }
        }

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            items(machines, key = { it.computer.device }) { machine ->
                val isCollapsed = machine.computer.device in collapsed
                MachineWorkspacesCard(
                    machine = machine,
                    query = query,
                    collapsed = isCollapsed,
                    onToggleCollapse = {
                        collapsed = if (isCollapsed) collapsed - machine.computer.device else collapsed + machine.computer.device
                    },
                    onOpenWorkspace = { wsId -> onOpenWorkspace(WorkspaceKey(machine.computer.device, wsId)) },
                    onOpenComputer = { onOpenComputer(machine.computer.device) },
                    onNewProject = { onNewProject(machine.computer.device) },
                    onNewWorktree = { folder -> onNewWorkspace(machine.computer.device, folder) },
                    onTogglePresence = {
                        fleet.updateComputer(machine.computer.device) { it.copy(presence = !it.presence) }
                    },
                    onForget = { forgetting = machine.computer },
                )
            }
            item { Spacer(Modifier.height(64.dp)) }
        }
    }

    forgetting?.let { pc ->
        AlertDialog(
            onDismissRequest = { forgetting = null },
            title = { Text("Forget ${pc.name}?") },
            text = { Text("Removes this computer and its device key from this Android phone. Running daemons and terminals stay untouched.") },
            confirmButton = {
                TextButton(onClick = { fleet.forgetComputer(pc); forgetting = null }) {
                    Text("Forget", color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = { TextButton(onClick = { forgetting = null }) { Text("Cancel") } },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun MachineWorkspacesCard(
    machine: MachineState,
    query: String,
    collapsed: Boolean,
    onToggleCollapse: () -> Unit,
    onOpenWorkspace: (String) -> Unit,
    onOpenComputer: () -> Unit,
    onNewProject: () -> Unit,
    onNewWorktree: (String) -> Unit,
    onTogglePresence: () -> Unit,
    onForget: () -> Unit,
) {
    var menuOpen by remember { mutableStateOf(false) }
    val q = query.trim().lowercase()

    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth().clickable(onClick = onToggleCollapse),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    if (collapsed) Icons.Default.ExpandMore else Icons.Default.ExpandLess,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Icon(Icons.Default.Computer, contentDescription = null, modifier = Modifier.size(20.dp))
                Text(
                    machine.computer.name,
                    style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.SemiBold),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                MachineStatusBadge(machine.presentedStatus, machine.home?.waiting ?: 0)
                Box {
                    IconButton(onClick = { menuOpen = true }, modifier = Modifier.size(32.dp)) {
                        Icon(Icons.Default.MoreVert, contentDescription = "Computer actions")
                    }
                    DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                        DropdownMenuItem(
                            text = { Text("New Project…") },
                            leadingIcon = { Icon(Icons.Default.CreateNewFolder, contentDescription = null) },
                            onClick = { menuOpen = false; onNewProject() },
                        )
                        DropdownMenuItem(
                            text = { Text(if (machine.computer.presence) "Desk Presence: On" else "Hold Alerts at Desk") },
                            leadingIcon = { Icon(Icons.Default.NotificationsPaused, contentDescription = null) },
                            onClick = { menuOpen = false; onTogglePresence() },
                        )
                        DropdownMenuItem(
                            text = { Text("Computer Details") },
                            leadingIcon = { Icon(Icons.Default.Info, contentDescription = null) },
                            onClick = { menuOpen = false; onOpenComputer() },
                        )
                        DropdownMenuItem(
                            text = { Text("Forget ${machine.computer.name}", color = MaterialTheme.colorScheme.error) },
                            leadingIcon = { Icon(Icons.Default.Delete, contentDescription = null, tint = MaterialTheme.colorScheme.error) },
                            onClick = { menuOpen = false; onForget() },
                        )
                    }
                }
            }

            machine.home?.load?.let { load ->
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    LoadGauge("CPU", load.cpu)
                    LoadGauge("MEM", load.memory)
                }
            }

            if (machine.computer.tags.isNotEmpty()) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    machine.computer.tags.forEach { TagPill(it) }
                }
            }

            if (!collapsed) {
                val groups = machine.home?.sessionGroups().orEmpty()
                if (groups.isEmpty()) {
                    Text(
                        machine.diagnostic ?: "No open workspaces.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
                    groups.forEach { sessionGroup ->
                        if (sessionGroup.name != null) {
                            Text(
                                "Session: ${sessionGroup.name}",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.primary,
                            )
                        }
                        sessionGroup.repositories.forEach { repo ->
                            val matchingWs = if (q.isEmpty()) repo.workspaces else repo.workspaces.filter {
                                q in it.label.lowercase() || q in (it.branch.orEmpty().lowercase()) || q in repo.label.lowercase()
                            }
                            if (matchingWs.isNotEmpty()) {
                                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f))
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    RepositoryAvatar(repo.label, size = 22.dp)
                                    Text(
                                        repo.label,
                                        style = MaterialTheme.typography.titleSmall,
                                        modifier = Modifier.weight(1f),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    repo.ownCheckout?.let { own ->
                                        IconButton(onClick = { onNewWorktree(own.cwd) }, modifier = Modifier.size(28.dp)) {
                                            Icon(Icons.Default.Add, contentDescription = "New worktree", modifier = Modifier.size(18.dp))
                                        }
                                    }
                                }
                                matchingWs.forEach { ws ->
                                    WorkspaceRowItem(ws, repo.label) { onOpenWorkspace(ws.id) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun WorkspaceRowItem(
    ws: Home.Workspace,
    repoLabel: String,
    onClick: () -> Unit,
) {
    val showBranch = ws.worktree?.linked != true && ws.label == repoLabel && ws.branch != null
    val agentsCount = ws.chats.size + ws.terminals.count { it.agent != null }
    val shellsCount = ws.terminals.count { it.agent == null }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(vertical = 8.dp, horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        WorkspaceStatusMark(ws)
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = if (showBranch) ws.branch!! else ws.label,
                style = MaterialTheme.typography.bodyMedium.copy(
                    fontFamily = if (showBranch) FontFamily.Monospace else FontFamily.Default,
                    fontWeight = FontWeight.Medium,
                ),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (agentsCount > 0 || shellsCount > 0) {
                val parts = buildList {
                    if (agentsCount > 0) add(if (agentsCount == 1) "1 agent" else "$agentsCount agents")
                    if (shellsCount > 0) add(if (shellsCount == 1) "1 terminal" else "$shellsCount terminals")
                }
                Text(
                    parts.joinToString(" · "),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (ws.uncommitted == true) UncommittedMark()
        ws.pullRequest?.let { PullRequestPill(it) }
            ?: ws.unopenedCommits?.takeIf { it > 0 }?.let { UnopenedPrPill(it) }
    }
}
