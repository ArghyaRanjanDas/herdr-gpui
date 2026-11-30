package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.sheprd.model.NewOptions
import org.sheprd.model.NewProjectRequest
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.PaneKey
import org.sheprd.remote.data.FleetController

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun NewWorkspaceSheet(
    fleet: FleetController,
    initialDevice: String? = null,
    initialFolder: String? = null,
    onDismiss: () -> Unit,
    onCreated: (PaneKey?) -> Unit,
) {
    val state by fleet.state.collectAsState()
    val scope = rememberCoroutineScope()

    var selectedDevice by remember { mutableStateOf(initialDevice ?: state.machines.firstOrNull()?.computer?.device.orEmpty()) }
    var options by remember { mutableStateOf<NewOptions?>(null) }
    var folder by remember { mutableStateOf(initialFolder.orEmpty()) }
    var name by remember { mutableStateOf("") }
    var worktree by remember { mutableStateOf(true) }
    var selectedAgent by remember { mutableStateOf("claude") }
    var prompt by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(selectedDevice) {
        if (selectedDevice.isNotEmpty()) {
            fleet.newOptions(selectedDevice).onSuccess { opt ->
                options = opt
                if (folder.isEmpty()) folder = opt.folders.firstOrNull().orEmpty()
                opt.agent(selectedAgent)?.id?.let { selectedAgent = it }
            }
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("New Workspace", style = MaterialTheme.typography.titleLarge)

            if (state.machines.size > 1) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    state.machines.forEach { m ->
                        FilterChip(
                            selected = m.computer.device == selectedDevice,
                            onClick = { selectedDevice = m.computer.device },
                            label = { Text(m.computer.name) },
                        )
                    }
                }
            }

            OutlinedTextField(
                value = folder,
                onValueChange = { folder = it },
                label = { Text("Repository or folder path") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )

            options?.folders?.take(5)?.takeIf { it.isNotEmpty() }?.let { folders ->
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    folders.forEach { path ->
                        FilterChip(
                            selected = folder == path,
                            onClick = { folder = path },
                            label = { Text(path.substringAfterLast('/').ifEmpty { path }) },
                        )
                    }
                }
            }

            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                label = { Text("Branch / workspace name (optional)") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Create linked Git worktree")
                Switch(checked = worktree, onCheckedChange = { worktree = it })
            }

            options?.agents?.takeIf { it.isNotEmpty() }?.let { list ->
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    list.forEach { a ->
                        FilterChip(
                            selected = selectedAgent == a.id,
                            onClick = { selectedAgent = a.id },
                            label = { Text(a.name) },
                        )
                    }
                }
            }

            OutlinedTextField(
                value = prompt,
                onValueChange = { prompt = it },
                label = { Text("First prompt (optional)") },
                minLines = 2,
                maxLines = 4,
                modifier = Modifier.fillMaxWidth(),
            )

            if (error != null) Text(error!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)

            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(onClick = onDismiss) { Text("Cancel") }
                Button(
                    enabled = !busy && selectedDevice.isNotEmpty() && folder.isNotBlank(),
                    onClick = {
                        busy = true
                        error = null
                        scope.launch {
                            val trimmedName = name.trim()
                            val branchName = when {
                                !worktree -> ""
                                trimmedName.isNotEmpty() -> trimmedName
                                else -> NewWorkspaceRequest.proposedBranch()
                            }
                            fleet.createWorkspace(
                                selectedDevice,
                                NewWorkspaceRequest(
                                    cwd = folder.trim(),
                                    branch = branchName,
                                    agent = selectedAgent.ifBlank { "claude" },
                                    prompt = prompt.trim(),
                                    title = trimmedName.takeIf { !worktree && it.isNotEmpty() },
                                ),
                            ).onSuccess { pane ->
                                onCreated(pane)
                                onDismiss()
                            }.onFailure {
                                error = it.message
                                busy = false
                            }
                        }
                    },
                ) { Text(if (busy) "Starting…" else "Create") }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NewProjectSheet(
    fleet: FleetController,
    device: String,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var parent by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var cloneUrl by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(device) {
        fleet.newOptions(device).onSuccess { opt ->
            if (parent.isEmpty()) parent = opt.rootPaths.firstOrNull().orEmpty()
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("New Project", style = MaterialTheme.typography.titleLarge)
            OutlinedTextField(value = parent, onValueChange = { parent = it }, label = { Text("Project root folder") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            OutlinedTextField(value = name, onValueChange = { name = it }, label = { Text("Repository name") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            OutlinedTextField(value = cloneUrl, onValueChange = { cloneUrl = it }, label = { Text("Clone URL (optional — leave blank for empty Git repo)") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            if (error != null) Text(error!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(onClick = onDismiss) { Text("Cancel") }
                Button(
                    enabled = !busy && parent.isNotBlank() && name.isNotBlank(),
                    onClick = {
                        busy = true
                        scope.launch {
                            fleet.createProject(
                                device,
                                NewProjectRequest(
                                    root = parent.trim(),
                                    name = name.trim(),
                                    clone = cloneUrl.trim().takeIf { it.isNotEmpty() },
                                ),
                            ).onSuccess { onDismiss() }
                                .onFailure { error = it.message; busy = false }
                        }
                    },
                ) { Text(if (busy) "Creating…" else "Create Project") }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}
