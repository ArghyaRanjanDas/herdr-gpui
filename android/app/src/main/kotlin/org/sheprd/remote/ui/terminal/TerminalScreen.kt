package org.sheprd.remote.ui.terminal

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ContentPaste
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import org.sheprd.model.PaneKey
import org.sheprd.model.TermAction
import org.sheprd.model.TermScreen
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.theme.SheprdColors
import org.sheprd.terminal.TermKeyEncoder
import org.sheprd.terminal.TermKeySpec

/**
 * Always-dark full-bleed ANSI terminal screen with pinch-to-zoom, customizable 2-row
 * Ctrl/Alt/Esc/Arrow accessory key bar, pane switcher chips, clipboard paste, photo/file upload,
 * Write Text dialog, and Sheprd terminal actions (Split, Zoom, Move Agent into Chat, Close).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TerminalScreen(
    fleet: FleetController,
    key: PaneKey,
    title: String,
    showBack: Boolean = true,
    onBack: () -> Unit,
    onSwitchPane: (PaneKey, String) -> Unit,
    onOpenConvertedChat: (PaneKey, String) -> Unit,
) {
    val settings by fleet.settings.collectAsState()
    val fleetState by fleet.state.collectAsState()
    val termFlow = remember(key) { fleet.observeTerm(key) }
    val termState by termFlow.collectAsState()
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current

    DisposableEffect(key) {
        onDispose { fleet.closeTerm(key) }
    }

    val termItem = fleetState.terminalItems.firstOrNull {
        it.computer.device == key.device && it.terminal.panes.any { p -> p.pane == key.pane }
    }

    var fontScale by remember { mutableFloatStateOf(1f) }
    var ctrlSticky by remember { mutableStateOf(false) }
    var altSticky by remember { mutableStateOf(false) }
    val sentinel = "\u200B"
    var inputBuffer by remember { mutableStateOf(TextFieldValue(text = sentinel, selection = TextRange(1))) }
    var showPlusMenu by remember { mutableStateOf(false) }
    var showActionsMenu by remember { mutableStateOf(false) }
    var showWriteDialog by remember { mutableStateOf(false) }
    var writeDraft by remember { mutableStateOf("") }

    val photoPicker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) {
            scope.launch {
                val bytes = runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull()
                if (bytes != null) fleet.uploadTermFile(key, bytes)
            }
        }
    }

    val filePicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            scope.launch {
                val bytes = runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull()
                val name = uri.lastPathSegment?.substringAfterLast('/') ?: "upload.bin"
                if (bytes != null) fleet.uploadTermFile(key, bytes, fileName = name)
            }
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(SheprdColors.TerminalBackground)
            .imePadding(),
    ) {
        TopAppBar(
            colors = TopAppBarDefaults.topAppBarColors(
                containerColor = SheprdColors.TerminalSurface,
                titleContentColor = SheprdColors.TerminalForeground,
                navigationIconContentColor = SheprdColors.TerminalForeground,
                actionIconContentColor = SheprdColors.TerminalForeground,
            ),
            title = { Text(termItem?.terminal?.label ?: title, maxLines = 1) },
            navigationIcon = {
                if (showBack) {
                    IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") }
                }
            },
            actions = {
                IconButton(onClick = {
                    val clip = clipboard.getText()?.text
                    if (!clip.isNullOrEmpty()) scope.launch { fleet.sendTermPaste(key, clip) }
                }) {
                    Icon(Icons.Default.ContentPaste, contentDescription = "Paste")
                }
                Box {
                    IconButton(onClick = { showPlusMenu = true }) {
                        Icon(Icons.Default.Add, contentDescription = "Send text, photo, or file")
                    }
                    DropdownMenu(expanded = showPlusMenu, onDismissRequest = { showPlusMenu = false }) {
                        DropdownMenuItem(text = { Text("Write Text…") }, onClick = { showPlusMenu = false; showWriteDialog = true })
                        DropdownMenuItem(
                            text = { Text("Photo Library") },
                            onClick = {
                                showPlusMenu = false
                                photoPicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("Choose File…") },
                            onClick = { showPlusMenu = false; filePicker.launch(arrayOf("*/*")) },
                        )
                    }
                }
                Box {
                    IconButton(onClick = { showActionsMenu = true }) {
                        Icon(Icons.Default.MoreVert, contentDescription = "Terminal actions")
                    }
                    DropdownMenu(expanded = showActionsMenu, onDismissRequest = { showActionsMenu = false }) {
                        if (termItem?.terminal?.offers("split") != false) {
                            DropdownMenuItem(text = { Text("Split Right") }, onClick = {
                                showActionsMenu = false
                                scope.launch { fleet.sendTermAction(key, TermAction.SPLIT_RIGHT) }
                            })
                            DropdownMenuItem(text = { Text("Split Down") }, onClick = {
                                showActionsMenu = false
                                scope.launch { fleet.sendTermAction(key, TermAction.SPLIT_DOWN) }
                            })
                        }
                        if (termItem?.terminal?.offers("zoom") != false) {
                            DropdownMenuItem(text = { Text(if (termItem?.terminal?.zoomed == true) "Unzoom" else "Zoom") }, onClick = {
                                showActionsMenu = false
                                scope.launch { fleet.sendTermAction(key, TermAction.ZOOM) }
                            })
                        }
                        termItem?.terminal?.convert?.let { offer ->
                            DropdownMenuItem(text = { Text("Move Agent into Chat") }, onClick = {
                                showActionsMenu = false
                                scope.launch {
                                    fleet.convertTerminalToChat(key.device, offer).onSuccess { newPane ->
                                        if (newPane != null) onOpenConvertedChat(PaneKey(key.device, newPane), offer.agent)
                                    }
                                }
                            })
                        }
                        DropdownMenuItem(text = { Text("Close Pane", color = SheprdColors.StatusBlocked) }, onClick = {
                            showActionsMenu = false
                            scope.launch { fleet.sendTermAction(key, TermAction.CLOSE_PANE); onBack() }
                        })
                    }
                }
            },
        )

        // Pane switcher chips when tab has multiple split panes
        val panes = termItem?.terminal?.panes.orEmpty()
        if (panes.size > 1) {
            LazyRow(
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                items(panes, key = { it.pane }) { p ->
                    FilterChip(
                        selected = p.pane == key.pane,
                        onClick = { onSwitchPane(PaneKey(key.device, p.pane), p.label ?: p.pane) },
                        label = { Text(p.label ?: p.pane) },
                    )
                }
            }
        }

        // ANSI Terminal Canvas Viewport
        Box(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .pointerInput(Unit) {
                    detectTransformGestures { _, pan, zoom, _ ->
                        if (zoom != 1f) fontScale = (fontScale * zoom).coerceIn(0.6f, 2.5f)
                        if (kotlin.math.abs(pan.y) > 24f) {
                            fleet.scrollTerm(key, if (pan.y > 0) 3 else -3)
                        }
                    }
                },
        ) {
            val screen = termState.screen
            if (screen == null) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        CircularProgressIndicator(color = SheprdColors.StatusDone)
                        Text(termState.problem ?: "Connecting to terminal…", color = Color(0xFF8B949E), style = MaterialTheme.typography.bodySmall)
                    }
                }
            } else {
                val fontSizeSp = (11.5f * fontScale).coerceIn(7f, 24f).sp
                LazyColumn(
                    modifier = Modifier.fillMaxSize().horizontalScroll(rememberScrollState()),
                    contentPadding = PaddingValues(8.dp),
                ) {
                    items(screen.rows.size) { rowIdx ->
                        TerminalAnsiRow(screen.rows[rowIdx], fontSizeSp)
                    }
                }
            }
        }

        // Quick command input + customizable 2-row key accessory bar
        Surface(color = SheprdColors.TerminalSurface, modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(horizontal = 8.dp, vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(
                        value = inputBuffer,
                        onValueChange = { next ->
                            val raw = next.text
                            if (!raw.startsWith(sentinel)) {
                                // Software keyboard Backspace deleted the leading sentinel character.
                                scope.launch {
                                    val encoded = TermKeyEncoder.applyModifiers("Backspace", ctrlSticky, altSticky)
                                    ctrlSticky = false
                                    altSticky = false
                                    fleet.sendTermKeys(key, listOf(encoded))
                                }
                                val remaining = raw.replace(sentinel, "")
                                if (remaining.isNotEmpty()) {
                                    scope.launch { fleet.sendTermPaste(key, remaining) }
                                }
                            } else {
                                val added = raw.removePrefix(sentinel)
                                if (added.isNotEmpty()) {
                                    scope.launch {
                                        if (ctrlSticky || altSticky) {
                                            val keys = added.map { TermKeyEncoder.encodeChar(it, ctrlSticky, altSticky) }
                                            fleet.sendTermKeys(key, keys)
                                            ctrlSticky = false
                                            altSticky = false
                                        } else {
                                            fleet.sendTermPaste(key, added)
                                        }
                                    }
                                }
                            }
                            inputBuffer = TextFieldValue(text = sentinel, selection = TextRange(1))
                        },
                        placeholder = { Text("Type into terminal…", color = Color(0xFF8B949E), fontSize = 13.sp) },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                        keyboardActions = KeyboardActions(onSend = {
                            scope.launch { fleet.sendTermKeys(key, listOf("Enter")) }
                        }),
                        modifier = Modifier
                            .weight(1f)
                            .onPreviewKeyEvent { ev ->
                                if (ev.type == KeyEventType.KeyDown && ev.key == Key.Backspace) {
                                    scope.launch {
                                        val encoded = TermKeyEncoder.applyModifiers("Backspace", ctrlSticky, altSticky)
                                        ctrlSticky = false
                                        altSticky = false
                                        fleet.sendTermKeys(key, listOf(encoded))
                                    }
                                    true
                                } else {
                                    false
                                }
                            },
                    )
                    Button(onClick = { scope.launch { fleet.sendTermKeys(key, listOf("Enter")) } }) {
                        Text("↵")
                    }
                }

                TermKeyRow(
                    keys = settings.termKeys.top,
                    ctrlActive = ctrlSticky,
                    altActive = altSticky,
                    onKeyTap = { spec ->
                        when (spec.key) {
                            "Ctrl" -> ctrlSticky = !ctrlSticky
                            "Alt" -> altSticky = !altSticky
                            else -> {
                                val encoded = TermKeyEncoder.applyModifiers(spec.key, ctrlSticky, altSticky)
                                ctrlSticky = false
                                altSticky = false
                                scope.launch { fleet.sendTermKeys(key, listOf(encoded)) }
                            }
                        }
                    },
                )
                TermKeyRow(
                    keys = settings.termKeys.bottom,
                    ctrlActive = ctrlSticky,
                    altActive = altSticky,
                    onKeyTap = { spec ->
                        val encoded = TermKeyEncoder.applyModifiers(spec.key, ctrlSticky, altSticky)
                        ctrlSticky = false
                        altSticky = false
                        scope.launch { fleet.sendTermKeys(key, listOf(encoded)) }
                    },
                )
            }
        }
    }

    if (showWriteDialog) {
        AlertDialog(
            onDismissRequest = { showWriteDialog = false },
            title = { Text("Paste Text to Terminal") },
            text = {
                OutlinedTextField(
                    value = writeDraft,
                    onValueChange = { writeDraft = it },
                    minLines = 3,
                    maxLines = 8,
                    placeholder = { Text("Multi-line text or command…") },
                )
            },
            confirmButton = {
                TextButton(
                    enabled = writeDraft.isNotEmpty(),
                    onClick = {
                        val toSend = writeDraft
                        writeDraft = ""
                        showWriteDialog = false
                        scope.launch { fleet.sendTermPaste(key, toSend) }
                    },
                ) { Text("Send") }
            },
            dismissButton = { TextButton(onClick = { showWriteDialog = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun TermKeyRow(
    keys: List<TermKeySpec>,
    ctrlActive: Boolean,
    altActive: Boolean,
    onKeyTap: (TermKeySpec) -> Unit,
) {
    LazyRow(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        items(keys, key = { it.id }) { spec ->
            val active = (spec.key == "Ctrl" && ctrlActive) || (spec.key == "Alt" && altActive)
            Surface(
                color = if (active) MaterialTheme.colorScheme.primary else Color(0xFF262D3B),
                shape = RoundedCornerShape(8.dp),
                modifier = Modifier.clickable { onKeyTap(spec) },
            ) {
                Text(
                    text = spec.label,
                    color = if (active) MaterialTheme.colorScheme.onPrimary else SheprdColors.TerminalForeground,
                    style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                )
            }
        }
    }
}

@Composable
private fun TerminalAnsiRow(runs: List<TermScreen.Run>, fontSize: androidx.compose.ui.unit.TextUnit) {
    val line = remember(runs) {
        buildAnnotatedString {
            for (run in runs) {
                val fgColor = resolveAnsiColor(run.fg) ?: SheprdColors.TerminalForeground
                val bgColor = resolveAnsiColor(run.bg) ?: Color.Transparent
                val finalFg = if (run.inverse) (if (bgColor == Color.Transparent) SheprdColors.TerminalBackground else bgColor) else fgColor
                val finalBg = if (run.inverse) fgColor else bgColor
                val style = SpanStyle(
                    color = if (run.hidden) Color.Transparent else finalFg.copy(alpha = if (run.dim) 0.55f else 1f),
                    background = finalBg,
                    fontWeight = if (run.bold) FontWeight.Bold else FontWeight.Normal,
                    fontStyle = if (run.italic) FontStyle.Italic else FontStyle.Normal,
                    textDecoration = when {
                        run.underline && run.strike -> TextDecoration.combine(listOf(TextDecoration.Underline, TextDecoration.LineThrough))
                        run.underline -> TextDecoration.Underline
                        run.strike -> TextDecoration.LineThrough
                        else -> TextDecoration.None
                    },
                )
                withStyle(style) { append(run.text) }
            }
        }
    }
    Text(
        text = if (line.isEmpty()) buildAnnotatedString { append(" ") } else line,
        fontFamily = FontFamily.Monospace,
        fontSize = fontSize,
        lineHeight = fontSize * 1.28f,
        maxLines = 1,
        softWrap = false,
    )
}

private fun resolveAnsiColor(name: String?): Color? {
    if (name.isNullOrEmpty()) return null
    if (name.startsWith("#") && name.length == 7) {
        return runCatching { Color(android.graphics.Color.parseColor(name)) }.getOrNull()
    }
    return when (name.lowercase()) {
        "black" -> Color(0xFF24292F)
        "red" -> Color(0xFFFF7B72)
        "green" -> Color(0xFF7EE787)
        "yellow" -> Color(0xFFE3B341)
        "blue" -> Color(0xFF79C0FF)
        "magenta" -> Color(0xFFD2A8FF)
        "cyan" -> Color(0xFF56D4DD)
        "white" -> Color(0xFFE6EDF3)
        "bright_black" -> Color(0xFF6E7681)
        "bright_red" -> Color(0xFFFFA198)
        "bright_green" -> Color(0xFF56D364)
        "bright_yellow" -> Color(0xFFF2CC60)
        "bright_blue" -> Color(0xFFA5D6FF)
        "bright_magenta" -> Color(0xFFE2C5FF)
        "bright_cyan" -> Color(0xFF76E3EA)
        "bright_white" -> Color(0xFFFFFFFF)
        else -> null
    }
}
