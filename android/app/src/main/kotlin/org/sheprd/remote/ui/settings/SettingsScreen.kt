package org.sheprd.remote.ui.settings

import android.Manifest
import android.os.Build
import android.text.format.Formatter
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ChatBubble
import androidx.compose.material.icons.filled.Code
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.Hub
import androidx.compose.material.icons.filled.Keyboard
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.Palette
import androidx.compose.material.icons.filled.Router
import androidx.compose.material.icons.filled.VolumeUp
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.launch
import org.sheprd.model.ActivityGrouping
import org.sheprd.model.AppAppearance
import org.sheprd.model.LinkOpening
import org.sheprd.model.LiveActivityStyle
import org.sheprd.model.RowLines
import org.sheprd.model.TextShortcut
import org.sheprd.relay.SavedRelay
import org.sheprd.remote.BuildConfig
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.system.BiometricGuard
import org.sheprd.remote.system.LiveSyncService
import org.sheprd.remote.system.SheprdNotifications
import org.sheprd.terminal.TermKeysLayout
import org.sheprd.voice.SpeechProvider
import java.util.UUID

enum class SettingsPage(val title: String) {
    HUB("Settings"),
    COMPUTERS("Computers"),
    FLEET("Fleet"),
    RELAYS("Relays"),
    GITHUB("GitHub"),
    NOTIFICATIONS("Notifications"),
    CHATS("Chats & Shortcuts"),
    VOICE("Voice & TTS"),
    TERMINAL_KEYS("Terminal Keys"),
    SOUNDS("Sounds & Haptics"),
    PRIVACY("Privacy & Storage"),
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(
    fleet: FleetController,
    activity: FragmentActivity?,
    initialPage: SettingsPage = SettingsPage.HUB,
    onOpenPair: () -> Unit,
    onOpenComputer: (String) -> Unit,
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var page by remember(initialPage) { mutableStateOf(initialPage) }

    fun update(transform: (UserSettings) -> UserSettings) {
        scope.launch { fleet.repository.updateSettings(transform) }
    }

    val notifPermLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}

    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text(page.title, fontWeight = FontWeight.SemiBold) },
            navigationIcon = {
                if (page != SettingsPage.HUB) {
                    IconButton(onClick = { page = SettingsPage.HUB }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
                    }
                }
            },
        )

        when (page) {
            SettingsPage.HUB -> {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    item {
                        SettingsGroupCard {
                            SettingsNavRow(Icons.Default.Computer, "Computers", "${state.machines.size} paired") { page = SettingsPage.COMPUTERS }
                            HorizontalDivider()
                            SettingsNavRow(Icons.Default.Hub, "Fleet", state.fleetStatus.summary) { page = SettingsPage.FLEET }
                            HorizontalDivider()
                            SettingsNavRow(Icons.Default.Router, "Relays", "${settings.relays.count { it.enabled }} enabled") { page = SettingsPage.RELAYS }
                            HorizontalDivider()
                            SettingsNavRow(Icons.Default.Code, "GitHub", if (settings.githubToken.isNotBlank()) "Signed in" else "Leased / Off") { page = SettingsPage.GITHUB }
                        }
                    }

                    item {
                        SettingsGroupCard {
                            SettingsNavRow(Icons.Default.Notifications, "Notifications & Live Progress", settings.liveStyle.title) { page = SettingsPage.NOTIFICATIONS }
                            HorizontalDivider()
                            SettingsNavRow(Icons.Default.ChatBubble, "Chats & Text Shortcuts", "${settings.shortcuts.shortcuts.size} shortcuts") { page = SettingsPage.CHATS }
                            HorizontalDivider()
                            SettingsNavRow(Icons.Default.GraphicEq, "Voice & Speaking", settings.speechAccount.provider.title) { page = SettingsPage.VOICE }
                            HorizontalDivider()
                            SettingsNavRow(Icons.Default.Keyboard, "Terminal Keys", "${settings.termKeys.top.size + settings.termKeys.bottom.size} keys") { page = SettingsPage.TERMINAL_KEYS }
                            HorizontalDivider()
                            SettingsNavRow(Icons.Default.VolumeUp, "Sounds & Haptics", if (settings.haptics) "On" else "Quiet") { page = SettingsPage.SOUNDS }
                        }
                    }

                    item {
                        SettingsGroupCard {
                            Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Icon(Icons.Default.Palette, contentDescription = null)
                                    Text("Appearance", style = MaterialTheme.typography.titleSmall)
                                }
                                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    AppAppearance.entries.forEach { app ->
                                        FilterChip(
                                            selected = settings.appearance == app,
                                            onClick = { update { it.copy(appearance = app) } },
                                            label = { Text(app.title) },
                                        )
                                    }
                                }
                                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                                    ListItem(
                                        headlineContent = { Text("Material You Dynamic Color") },
                                        supportingContent = { Text("Adapts app colors to your Android wallpaper.") },
                                        trailingContent = {
                                            Switch(checked = settings.dynamicColor, onCheckedChange = { on -> update { it.copy(dynamicColor = on) } })
                                        },
                                    )
                                }
                                Text("Open Links In", style = MaterialTheme.typography.labelLarge)
                                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    LinkOpening.entries.forEach { lo ->
                                        FilterChip(
                                            selected = settings.linkOpening == lo,
                                            onClick = { update { it.copy(linkOpening = lo) } },
                                            label = { Text(lo.title) },
                                        )
                                    }
                                }
                                Text("Terminals stay dark in either appearance.", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            HorizontalDivider()
                            SettingsNavRow(Icons.Default.Lock, "Privacy & Storage", if (settings.requireBiometricLock) "Locked" else "Unlocked") { page = SettingsPage.PRIVACY }
                        }
                    }

                    item {
                        SettingsGroupCard {
                            ListItem(
                                headlineContent = { Text("Version") },
                                trailingContent = { Text(BuildConfig.VERSION_NAME, fontFamily = FontFamily.Monospace) },
                            )
                        }
                    }
                    item { Spacer(Modifier.height(64.dp)) }
                }
            }

            SettingsPage.COMPUTERS -> {
                LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(state.machines, key = { it.computer.device }) { m ->
                        Card(
                            modifier = Modifier.fillMaxWidth().clickable { onOpenComputer(m.computer.device) },
                            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                        ) {
                            ListItem(
                                headlineContent = { Text(m.computer.name) },
                                supportingContent = { Text("${m.presentedStatus.name.lowercase()} · FP ${m.computer.fingerprint.short}") },
                                trailingContent = { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null) },
                            )
                        }
                    }
                    item {
                        Button(onClick = onOpenPair, modifier = Modifier.fillMaxWidth()) {
                            Icon(Icons.Default.Add, contentDescription = null)
                            Text(" Pair Another Computer")
                        }
                    }
                }
            }

            SettingsPage.FLEET -> {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text("Signed Fleet Log", style = MaterialTheme.typography.titleMedium)
                            Text("Status: ${state.fleetStatus.summary}", style = MaterialTheme.typography.bodyMedium)
                            Text(
                                "Uses the Rust sheprd-fleet-ffi reducer to verify fleet membership and relay routes with the same rules as your desktop computers.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }

            SettingsPage.RELAYS -> {
                var newRelayUrl by remember { mutableStateOf("") }
                LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(settings.relays, key = { it.endpoint }) { relay ->
                        Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                            ListItem(
                                headlineContent = { Text(relay.name.ifBlank { relay.endpoint }) },
                                supportingContent = { Text(relay.endpoint, fontFamily = FontFamily.Monospace) },
                                trailingContent = {
                                    Switch(
                                        checked = relay.enabled,
                                        onCheckedChange = { on ->
                                            update { s -> s.copy(relays = s.relays.map { if (it.endpoint == relay.endpoint) it.copy(enabled = on) else it }) }
                                        },
                                    )
                                },
                            )
                        }
                    }
                    item {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedTextField(
                                value = newRelayUrl,
                                onValueChange = { newRelayUrl = it },
                                label = { Text("Add custom relay (https://…)") },
                                singleLine = true,
                                modifier = Modifier.weight(1f),
                            )
                            FilledTonalButton(
                                enabled = newRelayUrl.startsWith("https://"),
                                onClick = {
                                    val url = newRelayUrl.trim()
                                    update { s -> s.copy(relays = s.relays + SavedRelay(url, name = "Custom Relay")) }
                                    newRelayUrl = ""
                                },
                            ) { Text("Add") }
                        }
                    }
                }
            }

            SettingsPage.GITHUB -> {
                var tokenInput by remember { mutableStateOf(settings.githubToken) }
                var hostInput by remember { mutableStateOf(settings.githubHost) }
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(
                        "Sign in directly with a GitHub personal access token, or leave blank to automatically lease tokens from paired computers.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    OutlinedTextField(value = hostInput, onValueChange = { hostInput = it }, label = { Text("GitHub Host") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    OutlinedTextField(
                        value = tokenInput,
                        onValueChange = { tokenInput = it },
                        label = { Text("Personal Access Token (ghp_…)") },
                        visualTransformation = PasswordVisualTransformation(),
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = {
                            update { it.copy(githubHost = hostInput.trim().ifBlank { "github.com" }, githubToken = tokenInput.trim()) }
                            fleet.refreshPullRequests()
                        }) { Text("Save & Refresh PRs") }
                        if (settings.githubToken.isNotBlank()) {
                            FilledTonalButton(onClick = {
                                tokenInput = ""
                                update { it.copy(githubToken = "") }
                            }) { Text("Sign Out") }
                        }
                    }
                }
            }

            SettingsPage.NOTIFICATIONS -> {
                val pushUi by fleet.push.ui.collectAsState()
                LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !SheprdNotifications.hasPermission(context)) {
                        item {
                            Button(
                                onClick = { notifPermLauncher.launch(Manifest.permission.POST_NOTIFICATIONS) },
                                modifier = Modifier.fillMaxWidth(),
                            ) { Text("Allow Android Notifications") }
                        }
                    }
                    item { Text("Push Relay (Sealed FCM)", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                    item {
                        SettingsGroupCard {
                            ListItem(
                                headlineContent = { Text("Push Relay") },
                                supportingContent = {
                                    Text(
                                        "Delivers notifications when Sheprd is closed. Your computers seal every alert to per-computer keys on this phone — the push relay (${pushUi.environment.host}) and Google FCM only ever see encrypted bytes.",
                                    )
                                },
                                trailingContent = {
                                    Switch(
                                        checked = settings.pushRelayEnabled,
                                        onCheckedChange = { on -> fleet.setPushRelayEnabled(on) },
                                    )
                                },
                            )
                            HorizontalDivider()
                            val statusText = when {
                                !settings.pushRelayEnabled -> "Off — handles cleared and revoked"
                                !pushUi.fcmTokenAvailable -> "Waiting for FCM registration token"
                                pushUi.attested -> "Attested · ${pushUi.environment.wireName} (${pushUi.environment.host})"
                                else -> "Ready to attest on next computer sync"
                            }
                            ListItem(
                                headlineContent = { Text("Relay Status") },
                                supportingContent = { Text(statusText) },
                            )
                            pushUi.lastError?.let { err ->
                                HorizontalDivider()
                                ListItem(
                                    headlineContent = { Text("Last Push Notice", color = MaterialTheme.colorScheme.error) },
                                    supportingContent = { Text(err) },
                                )
                            }
                            if (state.machines.isNotEmpty() && !state.demoMode) {
                                HorizontalDivider()
                                state.machines.forEach { m ->
                                    val delivery = pushUi.perComputerDelivery[m.computer.device] ?: "not synced"
                                    ListItem(
                                        headlineContent = { Text(m.computer.name) },
                                        supportingContent = { Text("Delivery: $delivery") },
                                        trailingContent = {
                                            FilledTonalButton(
                                                enabled = settings.pushRelayEnabled && m.status == org.sheprd.remote.data.MachineLinkState.ONLINE,
                                                onClick = { fleet.sendComputerTestPush(m.computer.device) },
                                            ) { Text("Test") }
                                        },
                                    )
                                }
                            }
                            pushUi.testStatus?.let { ts ->
                                HorizontalDivider()
                                val latency = ts.latencyMs
                                val detail = when {
                                    ts.error != null -> ts.error
                                    latency != null -> "Arrived in ${"%.2f".format(latency / 1000.0)}s"
                                    else -> "Sent — waiting for sealed FCM delivery…"
                                }
                                ListItem(
                                    headlineContent = { Text("Test Push (${ts.source})") },
                                    supportingContent = { Text(detail) },
                                )
                            }
                        }
                    }
                    item {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            FilledTonalButton(
                                enabled = settings.pushRelayEnabled,
                                onClick = { fleet.sendSelfTestPush() },
                                modifier = Modifier.weight(1f),
                            ) { Text("Self-Test Relay") }
                            FilledTonalButton(
                                onClick = { SheprdNotifications.postTestNotification(context, settings.liveStyle) },
                                modifier = Modifier.weight(1f),
                            ) { Text("Local Preview") }
                        }
                    }
                    item {
                        SettingsGroupCard {
                            ListItem(
                                headlineContent = { Text("Background Live Sync") },
                                supportingContent = { Text("Keeps an ongoing notification for real-time agent progress & instant question replies.") },
                                trailingContent = {
                                    Switch(
                                        checked = settings.backgroundSync,
                                        onCheckedChange = { on ->
                                            update { it.copy(backgroundSync = on) }
                                            LiveSyncService.setRunning(context, on)
                                        },
                                    )
                                },
                            )
                        }
                    }
                    item { Text("Live Progress Notification Style", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                    item {
                        SettingsGroupCard {
                            LiveActivityStyle.entries.forEach { st ->
                                ListItem(
                                    headlineContent = { Text(st.title) },
                                    supportingContent = { Text(st.summary) },
                                    leadingContent = { RadioButton(selected = settings.liveStyle == st, onClick = { update { it.copy(liveStyle = st) } }) },
                                    modifier = Modifier.clickable { update { it.copy(liveStyle = st) } },
                                )
                            }
                        }
                    }
                    item { Text("Grouping", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                    item {
                        SettingsGroupCard {
                            ActivityGrouping.entries.forEach { grp ->
                                ListItem(
                                    headlineContent = { Text(grp.title) },
                                    supportingContent = { Text(grp.summary) },
                                    leadingContent = { RadioButton(selected = settings.activityGrouping == grp, onClick = { update { it.copy(activityGrouping = grp) } }) },
                                    modifier = Modifier.clickable { update { it.copy(activityGrouping = grp) } },
                                )
                            }
                        }
                    }
                }
            }

            SettingsPage.CHATS -> {
                var trigger by remember { mutableStateOf("") }
                var expansion by remember { mutableStateOf("") }
                LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    item {
                        SettingsGroupCard {
                            Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                Text("Title Lines", style = MaterialTheme.typography.labelLarge)
                                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    RowLines.choices.forEach { n ->
                                        FilterChip(selected = settings.titleLines == n, onClick = { update { it.copy(titleLines = n) } }, label = { Text("$n") })
                                    }
                                }
                                Text("Detail Lines per Row", style = MaterialTheme.typography.labelLarge)
                                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    RowLines.choices.forEach { n ->
                                        FilterChip(selected = settings.detailLines == n, onClick = { update { it.copy(detailLines = n) } }, label = { Text("$n") })
                                    }
                                }
                            }
                        }
                    }
                    item { Text("Text Shortcuts", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                    item {
                        SettingsGroupCard {
                            Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                OutlinedTextField(value = trigger, onValueChange = { trigger = it }, label = { Text("Trigger (e.g. ;test)") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                                OutlinedTextField(value = expansion, onValueChange = { expansion = it }, label = { Text("Expansion") }, modifier = Modifier.fillMaxWidth())
                                FilledTonalButton(
                                    enabled = trigger.isNotBlank() && expansion.isNotBlank(),
                                    onClick = {
                                        val sc = TextShortcut(UUID.randomUUID().toString(), trigger.trim(), expansion.trim())
                                        update { s -> s.copy(shortcuts = s.shortcuts.copy(shortcuts = s.shortcuts.shortcuts + sc, updatedMs = System.currentTimeMillis())) }
                                        trigger = ""
                                        expansion = ""
                                    },
                                ) { Text("Add Shortcut") }
                            }
                        }
                    }
                    items(settings.shortcuts.shortcuts, key = { it.id }) { sc ->
                        Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                            ListItem(
                                headlineContent = { Text(sc.trigger, fontFamily = FontFamily.Monospace) },
                                supportingContent = { Text(sc.expansion) },
                                trailingContent = {
                                    IconButton(onClick = {
                                        update { s -> s.copy(shortcuts = s.shortcuts.copy(shortcuts = s.shortcuts.shortcuts.filterNot { it.id == sc.id })) }
                                    }) { Icon(Icons.Default.Delete, contentDescription = "Delete") }
                                },
                            )
                        }
                    }
                }
            }

            SettingsPage.VOICE -> {
                LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    item { Text("Speaking Voice Provider", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                    item {
                        SettingsGroupCard {
                            SpeechProvider.entries.forEach { prov ->
                                ListItem(
                                    headlineContent = { Text(prov.title) },
                                    leadingContent = {
                                        RadioButton(
                                            selected = settings.speechAccount.provider == prov,
                                            onClick = { update { it.copy(speechAccount = it.speechAccount.copy(provider = prov)) } },
                                        )
                                    },
                                    modifier = Modifier.clickable { update { it.copy(speechAccount = it.speechAccount.copy(provider = prov)) } },
                                )
                            }
                        }
                    }
                    item {
                        SettingsGroupCard {
                            ListItem(
                                headlineContent = { Text("Speak Results") },
                                trailingContent = { Switch(checked = settings.voiceSpeaks, onCheckedChange = { on -> update { it.copy(voiceSpeaks = on) } }) },
                            )
                            HorizontalDivider()
                            ListItem(
                                headlineContent = { Text("Confirm by Voice") },
                                supportingContent = { Text("Reads new worktree plans aloud and accepts a plain \"yes\".") },
                                trailingContent = { Switch(checked = settings.voiceConfirms, onCheckedChange = { on -> update { it.copy(voiceConfirms = on) } }) },
                            )
                            HorizontalDivider()
                            ListItem(
                                headlineContent = { Text("Use Phone Language") },
                                supportingContent = { Text("Experimental: uses your system locale instead of English.") },
                                trailingContent = { Switch(checked = settings.voicePhoneLanguage, onCheckedChange = { on -> update { it.copy(voicePhoneLanguage = on) } }) },
                            )
                        }
                    }
                }
            }

            SettingsPage.TERMINAL_KEYS -> {
                LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    item {
                        Text("Tap keys below to include or remove them from the top terminal row.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    item {
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            TermKeysLayout.allAvailable.forEach { spec ->
                                val selected = settings.termKeys.top.any { it.id == spec.id }
                                FilterChip(
                                    selected = selected,
                                    onClick = {
                                        update { s ->
                                            val nextTop = if (selected) s.termKeys.top.filterNot { it.id == spec.id } else s.termKeys.top + spec
                                            s.copy(termKeys = s.termKeys.copy(top = nextTop))
                                        }
                                    },
                                    label = { Text(spec.label, fontFamily = FontFamily.Monospace) },
                                )
                            }
                        }
                    }
                    item {
                        FilledTonalButton(onClick = { update { it.copy(termKeys = TermKeysLayout()) } }) {
                            Text("Reset to Defaults")
                        }
                    }
                }
            }

            SettingsPage.SOUNDS -> {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    SettingsGroupCard {
                        ListItem(
                            headlineContent = { Text("Effect Sounds") },
                            supportingContent = { Text("Plays sounds for agent message effects like slam and fireworks.") },
                            trailingContent = { Switch(checked = settings.effectSounds, onCheckedChange = { on -> update { it.copy(effectSounds = on) } }) },
                        )
                        HorizontalDivider()
                        ListItem(
                            headlineContent = { Text("Haptics") },
                            supportingContent = { Text("Tactile feedback on send, approvals, terminal keys, and effects.") },
                            trailingContent = { Switch(checked = settings.haptics, onCheckedChange = { on -> update { it.copy(haptics = on) } }) },
                        )
                    }
                }
            }

            SettingsPage.PRIVACY -> {
                var cacheBytes by remember { mutableStateOf(fleet.repository.cacheSizeBytes()) }
                var authError by remember { mutableStateOf<String?>(null) }
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    SettingsGroupCard {
                        ListItem(
                            headlineContent = { Text("Require Biometric Lock") },
                            supportingContent = {
                                Text(
                                    authError
                                        ?: "Locks Sheprd with Fingerprint/Face/PIN on open and hides content in Android Recents (FLAG_SECURE). \"Always\" approvals ask either way.",
                                    color = if (authError != null) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            },
                            trailingContent = {
                                Switch(
                                    checked = settings.requireBiometricLock,
                                    onCheckedChange = { on ->
                                        scope.launch {
                                            if (activity == null) {
                                                authError = "Device authentication is unavailable right now."
                                                return@launch
                                            }
                                            val unavailable = BiometricGuard.availabilityMessage(activity)
                                            if (unavailable != null) {
                                                authError = unavailable
                                                return@launch
                                            }
                                            authError = null
                                            val ok = BiometricGuard.confirm(
                                                activity,
                                                if (on) "Lock Sheprd" else "Disable App Lock",
                                                "Confirm your identity to change app lock.",
                                            )
                                            if (ok) update { it.copy(requireBiometricLock = on) }
                                        }
                                    },
                                )
                            },
                        )
                    }
                    SettingsGroupCard {
                        ListItem(
                            headlineContent = { Text("Cached chats & lists") },
                            trailingContent = { Text(Formatter.formatShortFileSize(context, cacheBytes)) },
                        )
                    }
                    Button(
                        onClick = {
                            fleet.clearCache()
                            cacheBytes = fleet.repository.cacheSizeBytes()
                        },
                        colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text("Clear Cache") }
                }
            }
        }
    }
}

@Composable
private fun SettingsGroupCard(content: @Composable () -> Unit) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        content()
    }
}

@Composable
private fun SettingsNavRow(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    title: String,
    value: String,
    onClick: () -> Unit,
) {
    ListItem(
        headlineContent = { Text(title) },
        leadingContent = { Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.primary) },
        trailingContent = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(value, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        modifier = Modifier.clickable(onClick = onClick),
    )
}
