package org.sheprd.remote.ui.chat

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.AttachFile
import androidx.compose.material.icons.filled.Build
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.launch
import org.sheprd.model.AgentActivityKind
import org.sheprd.model.AgentMessage
import org.sheprd.model.ChatCommand
import org.sheprd.model.ChatTurns
import org.sheprd.model.EntryKind
import org.sheprd.model.OptionCategory
import org.sheprd.model.OptionKind
import org.sheprd.model.PaneKey
import org.sheprd.model.PlanStatus
import org.sheprd.model.ScreenEffect
import org.sheprd.model.ToolContent
import org.sheprd.model.ToolStatus
import org.sheprd.model.Transcript
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.components.AnswerCard
import org.sheprd.remote.ui.components.ContextRing
import org.sheprd.remote.ui.components.WorkingOrbit
import org.sheprd.remote.ui.theme.SheprdColors

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ChatScreen(
    fleet: FleetController,
    key: PaneKey,
    fallbackTitle: String,
    activity: FragmentActivity?,
    showBack: Boolean = true,
    onBack: () -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
) {
    val fleetState by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val chatFlow = remember(key) { fleet.observeChat(key) }
    val chatState by chatFlow.collectAsState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val listState = rememberLazyListState()

    DisposableEffect(key) {
        onDispose { fleet.closeChat(key) }
    }

    val item = fleetState.chatItems.firstOrNull { it.key == key }
    val terminal = fleetState.terminalItems.firstOrNull { it.computer.device == key.device && it.agent?.pane == key.pane }
    val workspace = item?.workspace ?: terminal?.workspace
    val title = item?.chat?.title?.takeIf { it.isNotBlank() } ?: terminal?.title ?: fallbackTitle
    val transcript = chatState.transcript

    var promptsOnly by remember { mutableStateOf(false) }
    var showSessionSheet by remember { mutableStateOf(false) }
    var showActivityPanel by remember { mutableStateOf(false) }
    var activeScreenEffect by remember { mutableStateOf<ScreenEffect?>(null) }
    var draft by remember { mutableStateOf("") }
    var pickedImages by remember { mutableStateOf<List<Uri>>(emptyList()) }
    var sending by remember { mutableStateOf(false) }
    var sendError by remember { mutableStateOf<String?>(null) }

    val photoPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickMultipleVisualMedia(maxItems = 4),
    ) { uris -> if (uris.isNotEmpty()) pickedImages = uris }

    val turns = remember(transcript?.entries) { ChatTurns.split(transcript?.entries.orEmpty()) }

    LaunchedEffect(turns.size) {
        if (turns.isNotEmpty()) {
            listState.animateScrollToItem((listState.layoutInfo.totalItemsCount - 1).coerceAtLeast(0))
        }
    }

    Box(modifier = Modifier.fillMaxSize()) {
        Column(modifier = Modifier.fillMaxSize().imePadding()) {
            TopAppBar(
                title = {
                    Column {
                        Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
                        if (workspace != null) {
                            Text(
                                workspace.label,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.primary,
                                maxLines = 1,
                                modifier = Modifier.clickable { onOpenWorkspace(WorkspaceKey(key.device, workspace.id)) },
                            )
                        }
                    }
                },
                navigationIcon = {
                    if (showBack) {
                        IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") }
                    }
                },
                actions = {
                    if (terminal != null) {
                        IconButton(onClick = { onOpenTerm(key, terminal.title) }) {
                            Icon(Icons.Default.Terminal, contentDescription = "Open terminal")
                        }
                    }
                    if (turns.isNotEmpty()) {
                        IconButton(onClick = { promptsOnly = !promptsOnly }) {
                            Icon(
                                Icons.Default.FilterList,
                                contentDescription = "Prompts only",
                                tint = if (promptsOnly) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    if (transcript?.hasActivityPanel == true) {
                        IconButton(onClick = { showActivityPanel = true }) {
                            Icon(Icons.Default.Layers, contentDescription = "Agent activity panel")
                        }
                    }
                    transcript?.usage?.let { usage ->
                        ContextRing(percent = usage.percent, onClick = { showSessionSheet = true })
                    } ?: run {
                        if (terminal == null) {
                            IconButton(onClick = { showSessionSheet = true }) {
                                Icon(Icons.Default.Tune, contentDescription = "Session settings")
                            }
                        }
                    }
                },
            )

            // Session subtitle ribbon ("Claude Opus · Default")
            transcript?.let { tr ->
                val modelName = tr.options.firstOrNull { it.category == OptionCategory.MODEL }?.let { opt ->
                    (opt.kind as? OptionKind.Select)?.let { sel -> sel.choices.firstOrNull { it.id == sel.current }?.name ?: sel.current }
                }
                val modeName = tr.modes?.let { m -> m.available.firstOrNull { it.id == m.current }?.name }
                val ribbon = listOfNotNull(tr.agent, modelName, modeName).joinToString(" · ")
                Surface(
                    color = MaterialTheme.colorScheme.surfaceContainerLow,
                    modifier = Modifier.fillMaxWidth().clickable { if (terminal == null) showSessionSheet = true },
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (tr.answering) WorkingOrbit(size = 11.dp)
                        Text(ribbon, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (tr.runningActivities > 0) {
                            Text("${tr.runningActivities} running", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                        }
                    }
                }
            }

            // Transcript document body
            Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                when {
                    transcript == null && chatState.problem != null -> {
                        Column(
                            modifier = Modifier.fillMaxSize().padding(24.dp),
                            verticalArrangement = Arrangement.Center,
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Text("Can't show this conversation", style = MaterialTheme.typography.titleMedium)
                            Spacer(Modifier.height(6.dp))
                            Text(chatState.problem!!, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            if (terminal != null) {
                                Spacer(Modifier.height(12.dp))
                                Button(onClick = { onOpenTerm(key, terminal.title) }) { Text("Open Terminal") }
                            }
                        }
                    }

                    transcript == null -> {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                    }

                    else -> {
                        LazyColumn(
                            state = listState,
                            modifier = Modifier.fillMaxSize(),
                            contentPadding = PaddingValues(16.dp),
                            verticalArrangement = Arrangement.spacedBy(14.dp),
                        ) {
                            items(turns, key = { it.id }) { turn ->
                                TurnDocumentCard(
                                    turn = turn,
                                    promptsOnly = promptsOnly,
                                    onReplayEffect = { activeScreenEffect = it },
                                    onQuickReply = { reply ->
                                        scope.launch { fleet.sendChatCommand(key, ChatCommand.Prompt(reply)) }
                                    },
                                )
                            }

                            // Waiting permissions at bottom of document
                            if (transcript.permissions.isNotEmpty() && item != null) {
                                items(transcript.permissions, key = { "perm:${it.id}" }) { perm ->
                                    AnswerCard(
                                        item = item,
                                        question = perm,
                                        activity = activity,
                                        onOpenChat = {},
                                        onAnswer = { opt -> fleet.sendChatCommand(key, ChatCommand.Answer(perm.id, opt.id)) },
                                        onAnswerQuestion = { answers -> fleet.sendChatCommand(key, ChatCommand.AnswerQuestion(perm.id, answers)) },
                                    )
                                }
                            }

                            // Queued / steered prompts
                            if (transcript.queued.isNotEmpty()) {
                                item(key = "queued") {
                                    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh)) {
                                        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                            Text("Queued (${transcript.queued.size})", style = MaterialTheme.typography.labelLarge)
                                            transcript.queued.forEach { q ->
                                                Row(verticalAlignment = Alignment.CenterVertically) {
                                                    Text(q.text, style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f), maxLines = 2, overflow = TextOverflow.Ellipsis)
                                                    if (!q.steered) {
                                                        TextButton(onClick = { scope.launch { fleet.sendChatCommand(key, ChatCommand.SendNow(q.id)) } }) { Text("Send now") }
                                                        IconButton(onClick = { scope.launch { fleet.sendChatCommand(key, ChatCommand.Unqueue(q.id)) } }) {
                                                            Icon(Icons.Default.Close, contentDescription = "Withdraw", modifier = Modifier.size(16.dp))
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Slash command suggestions bar
            val slashMatches = remember(draft, transcript?.commands) {
                if (draft.startsWith("/")) {
                    val needle = draft.removePrefix("/").lowercase()
                    transcript?.commands.orEmpty().filter { needle.isEmpty() || needle in it.name.lowercase() }.take(6)
                } else emptyList()
            }
            if (slashMatches.isNotEmpty()) {
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(slashMatches, key = { it.name }) { cmd ->
                        AssistChip(
                            onClick = { draft = "/${cmd.name} " },
                            label = { Text("/${cmd.name}") },
                        )
                    }
                }
            }

            if (sendError != null) {
                Text(sendError!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
            }

            // Composer bar (Material 3 expressive)
            Surface(
                tonalElevation = 3.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                    if (pickedImages.isNotEmpty()) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text("${pickedImages.size} photo(s) ready", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                            TextButton(onClick = { pickedImages = emptyList() }) { Text("Clear") }
                        }
                    }
                    Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        IconButton(onClick = {
                            photoPicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                        }) {
                            Icon(Icons.Default.AttachFile, contentDescription = "Attach photos")
                        }
                        OutlinedTextField(
                            value = draft,
                            onValueChange = { next ->
                                draft = if (next.endsWith(" ")) settings.shortcuts.expand(next.dropLast(1)) + " " else next
                            },
                            placeholder = { Text(if (transcript?.readOnly == true) "Send to terminal…" else "Message ${transcript?.agent ?: "agent"}…") },
                            maxLines = 5,
                            shape = MaterialTheme.shapes.large,
                            modifier = Modifier.weight(1f),
                        )
                        if (transcript?.answering == true && draft.isBlank()) {
                            FilledIconButton(
                                onClick = { scope.launch { fleet.sendChatCommand(key, ChatCommand.Cancel) } },
                                colors = IconButtonDefaults.filledIconButtonColors(containerColor = SheprdColors.StatusBlocked),
                            ) {
                                Icon(Icons.Default.Stop, contentDescription = "Stop turn")
                            }
                        } else {
                            FilledIconButton(
                                enabled = !sending && (draft.isNotBlank() || pickedImages.isNotEmpty()),
                                onClick = {
                                    val text = draft.trim()
                                    val uris = pickedImages
                                    sending = true
                                    sendError = null
                                    scope.launch {
                                        val err = if (transcript?.readOnly == true) {
                                            fleet.sendTermPaste(key, text)
                                            fleet.sendTermKeys(key, listOf("Enter"))
                                            null
                                        } else {
                                            val imgs = uris.mapNotNull { u ->
                                                runCatching { context.contentResolver.openInputStream(u)?.use { it.readBytes() } }.getOrNull()
                                            }
                                            fleet.uploadAndPrompt(key, text, imgs)
                                        }
                                        if (err == null) {
                                            draft = ""
                                            pickedImages = emptyList()
                                        } else {
                                            sendError = err
                                        }
                                        sending = false
                                    }
                                },
                            ) {
                                Icon(Icons.AutoMirrored.Filled.Send, contentDescription = "Send")
                            }
                        }
                    }
                }
            }
        }

        ScreenEffectOverlay(effect = activeScreenEffect, onFinished = { activeScreenEffect = null })
    }

    if (showSessionSheet && transcript != null) {
        SessionSettingsSheet(
            transcript = transcript,
            onDismiss = { showSessionSheet = false },
            onCommand = { cmd -> scope.launch { fleet.sendChatCommand(key, cmd) } },
        )
    }

    if (showActivityPanel && transcript != null) {
        AgentActivityPanelSheet(
            transcript = transcript,
            onDismiss = { showActivityPanel = false },
            onStopActivity = { callId -> scope.launch { fleet.sendChatCommand(key, ChatCommand.StopActivity(callId)) } },
        )
    }
}

@Composable
private fun TurnDocumentCard(
    turn: org.sheprd.model.ChatTurn,
    promptsOnly: Boolean,
    onReplayEffect: (ScreenEffect) -> Unit,
    onQuickReply: (String) -> Unit,
) {
    var toolsExpanded by remember { mutableStateOf(false) }

    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        turn.prompt?.let { p ->
            val userText = (p.kind as? EntryKind.User)?.text.orEmpty()
            Surface(
                color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.55f),
                shape = MaterialTheme.shapes.large,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    text = userText,
                    style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
                    modifier = Modifier.padding(14.dp),
                )
            }
        }

        if (promptsOnly) return

        // Folded tool calls summary row (expandable)
        if (turn.tools.isNotEmpty()) {
            Card(
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                modifier = Modifier.fillMaxWidth().clickable { toolsExpanded = !toolsExpanded },
            ) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(Icons.Default.Build, contentDescription = null, modifier = Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
                        Text(
                            if (turn.tools.size == 1) turn.tools.first().title else "${turn.tools.size} tool steps · ${turn.tools.last().title}",
                            style = MaterialTheme.typography.labelLarge,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        Icon(if (toolsExpanded) Icons.Default.ExpandLess else Icons.Default.ExpandMore, contentDescription = null)
                    }
                    if (toolsExpanded) {
                        HorizontalDivider()
                        turn.tools.forEach { tool ->
                            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                    val statusColor = when (tool.status) {
                                        ToolStatus.COMPLETED -> SheprdColors.StatusDone
                                        ToolStatus.FAILED -> SheprdColors.StatusBlocked
                                        else -> SheprdColors.StatusWorking
                                    }
                                    Text("●", color = statusColor)
                                    Text(tool.title, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium)
                                }
                                tool.content.forEach { content ->
                                    when (content) {
                                        is ToolContent.Text -> Text(
                                            content.text.take(400),
                                            style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                        is ToolContent.Diff -> Text(
                                            "diff: ${content.path}",
                                            style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                            color = MaterialTheme.colorScheme.primary,
                                        )
                                        else -> {}
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Agent replies & notices
        turn.entries.forEach { entry ->
            when (val kind = entry.kind) {
                is EntryKind.Agent -> AgentMessageView(
                    text = kind.text,
                    onReplayScreenEffect = onReplayEffect,
                    onSendQuickReply = onQuickReply,
                )

                is EntryKind.NoticeEntry -> Surface(
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    shape = MaterialTheme.shapes.medium,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(kind.text, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(10.dp))
                }

                else -> {}
            }
        }

        turn.summary?.let { sum ->
            val secs = sum.durationMs / 1000.0
            val tok = sum.tokens?.let { " · ${it.total} tokens" }.orEmpty()
            Text(
                text = "%.1fs%s · %s".format(secs, tok, sum.end.wire),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun SessionSettingsSheet(
    transcript: Transcript,
    onDismiss: () -> Unit,
    onCommand: (ChatCommand) -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("Session Settings", style = MaterialTheme.typography.titleLarge)

            ListItem(
                headlineContent = { Text("Auto-accept tool calls") },
                supportingContent = { Text("Automatically approves permission prompts in this chat.") },
                trailingContent = {
                    Switch(checked = transcript.autoAccept, onCheckedChange = { onCommand(ChatCommand.SetAutoAccept(it)) })
                },
            )

            transcript.modes?.let { modes ->
                Text("Mode", style = MaterialTheme.typography.labelLarge)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    modes.available.forEach { mode ->
                        FilterChip(
                            selected = mode.id == modes.current,
                            onClick = { onCommand(ChatCommand.SetMode(mode.id)) },
                            label = { Text(mode.name) },
                        )
                    }
                }
            }

            transcript.options.forEach { opt ->
                Text(opt.name, style = MaterialTheme.typography.labelLarge)
                when (val k = opt.kind) {
                    is OptionKind.Select -> {
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            k.choices.forEach { choice ->
                                FilterChip(
                                    selected = choice.id == k.current,
                                    onClick = { onCommand(ChatCommand.SetOptionChoice(opt.id, choice.id)) },
                                    label = { Text(choice.name) },
                                )
                            }
                        }
                    }

                    is OptionKind.Toggle -> {
                        Switch(checked = k.current, onCheckedChange = { onCommand(ChatCommand.SetOptionToggle(opt.id, it)) })
                    }
                }
            }

            transcript.harnesses?.takeIf { it.available.size > 1 }?.let { harnesses ->
                Text("Switch Agent", style = MaterialTheme.typography.labelLarge)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    harnesses.available.forEach { h ->
                        FilterChip(
                            selected = h == harnesses.current,
                            enabled = !transcript.answering,
                            onClick = { onCommand(ChatCommand.SetAgent(h)) },
                            label = { Text(h.replaceFirstChar { it.uppercaseChar() }) },
                        )
                    }
                }
            }

            Spacer(Modifier.height(20.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AgentActivityPanelSheet(
    transcript: Transcript,
    onDismiss: () -> Unit,
    onStopActivity: (String) -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        LazyColumn(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp),
            contentPadding = PaddingValues(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item { Text("Agent Activity", style = MaterialTheme.typography.titleLarge) }

            val subagents = transcript.activityGroup(AgentActivityKind.SUBAGENT)
            if (!subagents.isEmpty) {
                item { Text("Sub-agents", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                items(subagents.running + subagents.ended, key = { it.callId }) { act ->
                    ListItem(
                        headlineContent = { Text(act.label) },
                        supportingContent = { Text(act.detail ?: act.state.wire) },
                        trailingContent = {
                            if (act.isRunning && act.stoppable) {
                                TextButton(onClick = { onStopActivity(act.callId) }) { Text("Stop") }
                            }
                        },
                    )
                }
            }

            if (transcript.plan.isNotEmpty()) {
                item { Text("Plan", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                items(transcript.plan) { step ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(
                            if (step.status == PlanStatus.COMPLETED) Icons.Default.CheckCircle else Icons.Default.Schedule,
                            contentDescription = null,
                            tint = if (step.status == PlanStatus.COMPLETED) SheprdColors.StatusDone else SheprdColors.StatusWorking,
                            modifier = Modifier.size(18.dp),
                        )
                        Text(step.content, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }

            val changed = transcript.changedFiles
            if (changed.isNotEmpty()) {
                item { Text("Changed Files (${changed.size})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                items(changed, key = { it.path }) { f ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(Icons.Default.Folder, contentDescription = null, modifier = Modifier.size(16.dp))
                        Text(f.path, style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace))
                    }
                }
            }

            if (transcript.pullRequests.isNotEmpty()) {
                item { Text("Pull Requests", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                items(transcript.pullRequests, key = { it.url }) { pr ->
                    Text("${pr.repo}#${pr.number}", style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
    }
}
