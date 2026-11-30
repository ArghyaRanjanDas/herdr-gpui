package org.sheprd.remote.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AccountTree
import androidx.compose.material.icons.filled.Fingerprint
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.launch
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.system.BiometricGuard
import org.sheprd.remote.ui.chat.ChatScreen
import org.sheprd.remote.ui.github.PullRequestsScreen
import org.sheprd.remote.ui.home.HomeScreen
import org.sheprd.remote.ui.pairing.PairSheet
import org.sheprd.remote.ui.settings.SettingsPage
import org.sheprd.remote.ui.settings.SettingsScreen
import org.sheprd.remote.ui.terminal.TerminalScreen
import org.sheprd.remote.ui.voice.VoiceCommandSheet
import org.sheprd.remote.ui.workspaces.ChangesScreen
import org.sheprd.remote.ui.workspaces.ComputerDetailScreen
import org.sheprd.remote.ui.workspaces.NewProjectSheet
import org.sheprd.remote.ui.workspaces.NewWorkspaceSheet
import org.sheprd.remote.ui.workspaces.WorkspaceDetailScreen
import org.sheprd.remote.ui.workspaces.WorkspacesScreen

enum class RootTab(val label: String, val icon: ImageVector) {
    HOME("Home", Icons.Default.Home),
    WORKSPACES("Workspaces", Icons.Default.Layers),
    PRS("PRs", Icons.Default.AccountTree),
    SETTINGS("Settings", Icons.Default.Settings),
}

sealed class DetailRoute {
    data class Chat(val key: PaneKey, val title: String) : DetailRoute()
    data class Term(val key: PaneKey, val title: String) : DetailRoute()
    data class Workspace(val key: WorkspaceKey) : DetailRoute()
    data class Changes(val key: WorkspaceKey) : DetailRoute()
    data class Computer(val device: String) : DetailRoute()
}

data class PendingDeepLink(
    val openVoice: Boolean = false,
    val openNewWorkspace: Boolean = false,
    val openChat: PaneKey? = null,
)

/**
 * Adaptive root layout à la Android:
 * - Compact phones (< 600dp): Material 3 bottom [NavigationBar] + predictive back detail stack
 * - Foldables & Tablets (>= 600dp): Material 3 [NavigationRail] + split List/Detail pane layout
 * - Biometric App Lock curtain when enabled in Settings
 */
@Composable
fun RootScreen(
    fleet: FleetController,
    activity: FragmentActivity?,
    deepLink: PendingDeepLink?,
    onDeepLinkConsumed: () -> Unit,
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }

    var tab by remember { mutableStateOf(RootTab.HOME) }
    var settingsPage by remember { mutableStateOf(SettingsPage.HUB) }
    var detailStack by remember { mutableStateOf<List<DetailRoute>>(emptyList()) }
    var showPair by remember { mutableStateOf(false) }
    var showVoice by remember { mutableStateOf(false) }
    var newWorkspaceTarget by remember { mutableStateOf<Pair<String?, String?>?>(null) }
    var newProjectDevice by remember { mutableStateOf<String?>(null) }
    var unlocked by remember(settings.requireBiometricLock) { mutableStateOf(!settings.requireBiometricLock) }
    var lockMessage by remember { mutableStateOf<String?>(null) }
    val lifecycleOwner = LocalLifecycleOwner.current

    // Re-lock whenever Sheprd leaves the foreground while app lock is enabled.
    DisposableEffect(lifecycleOwner, settings.requireBiometricLock) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP && settings.requireBiometricLock) {
                unlocked = false
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    fun push(route: DetailRoute) {
        detailStack = detailStack + route
    }

    fun pop() {
        if (detailStack.isNotEmpty()) detailStack = detailStack.dropLast(1)
    }

    LaunchedEffect(state.notice) {
        val msg = state.notice ?: return@LaunchedEffect
        snackbar.showSnackbar(msg)
        fleet.clearNotice()
    }

    LaunchedEffect(deepLink) {
        if (deepLink == null) return@LaunchedEffect
        if (deepLink.openVoice) showVoice = true
        if (deepLink.openNewWorkspace) newWorkspaceTarget = null to null
        deepLink.openChat?.let { key -> push(DetailRoute.Chat(key, "Chat")) }
        onDeepLinkConsumed()
    }

    // Biometric lock screen
    if (settings.requireBiometricLock && !unlocked) {
        LaunchedEffect(settings.requireBiometricLock, unlocked) {
            if (activity != null) {
                val unavailable = BiometricGuard.availabilityMessage(activity)
                if (unavailable != null) {
                    lockMessage = unavailable
                } else {
                    lockMessage = null
                    unlocked = BiometricGuard.confirm(activity, "Unlock Sheprd", "Verify your identity to access your computers.")
                }
            }
        }
        Surface(modifier = Modifier.fillMaxSize()) {
            Column(
                modifier = Modifier.fillMaxSize().padding(32.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(Icons.Default.Fingerprint, contentDescription = null, modifier = Modifier.size(64.dp), tint = MaterialTheme.colorScheme.primary)
                Spacer(Modifier.height(16.dp))
                Text("Sheprd is locked", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                lockMessage?.let { msg ->
                    Spacer(Modifier.height(8.dp))
                    Text(
                        msg,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                        textAlign = TextAlign.Center,
                    )
                }
                Spacer(Modifier.height(16.dp))
                Button(onClick = {
                    scope.launch {
                        if (activity != null) {
                            val unavailable = BiometricGuard.availabilityMessage(activity)
                            if (unavailable != null) {
                                lockMessage = unavailable
                            } else {
                                lockMessage = null
                                unlocked = BiometricGuard.confirm(activity, "Unlock Sheprd", "Verify your identity to access your computers.")
                            }
                        }
                    }
                }) { Text("Unlock") }
            }
        }
        return
    }

    BackHandler(enabled = detailStack.isNotEmpty()) { pop() }

    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val isWide = maxWidth >= 600.dp && state.hasComputers

        if (isWide) {
            // Foldable / Tablet Adaptive Split View: NavigationRail + List Pane + Detail Pane
            Scaffold(snackbarHost = { SnackbarHost(snackbar) }) { padding ->
                Row(modifier = Modifier.fillMaxSize().padding(padding)) {
                    NavigationRail {
                        RootTab.entries.forEach { t ->
                            NavigationRailItem(
                                selected = tab == t,
                                onClick = { tab = t },
                                label = { Text(t.label) },
                                icon = {
                                    if (t == RootTab.HOME && state.waitingCount > 0) {
                                        BadgedBox(badge = { Badge { Text("${state.waitingCount}") } }) {
                                            Icon(t.icon, contentDescription = t.label)
                                        }
                                    } else {
                                        Icon(t.icon, contentDescription = t.label)
                                    }
                                },
                            )
                        }
                    }
                    VerticalDivider()
                    Box(modifier = Modifier.width(360.dp).fillMaxHeight()) {
                        TabRootContent(
                            tab = tab,
                            settingsPage = settingsPage,
                            fleet = fleet,
                            activity = activity,
                            onOpenChat = { k, t -> detailStack = listOf(DetailRoute.Chat(k, t)) },
                            onOpenTerm = { k, t -> detailStack = listOf(DetailRoute.Term(k, t)) },
                            onOpenWorkspace = { k -> detailStack = listOf(DetailRoute.Workspace(k)) },
                            onOpenComputer = { d -> detailStack = listOf(DetailRoute.Computer(d)) },
                            onOpenPair = { showPair = true },
                            onOpenVoice = { showVoice = true },
                            onNewWorkspace = { d, f -> newWorkspaceTarget = d to f },
                            onNewProject = { d -> newProjectDevice = d },
                            onOpenGitHubSettings = { tab = RootTab.SETTINGS; settingsPage = SettingsPage.GITHUB },
                        )
                    }
                    VerticalDivider()
                    Box(modifier = Modifier.weight(1f).fillMaxHeight()) {
                        val current = detailStack.lastOrNull()
                        if (current == null) {
                            Column(
                                modifier = Modifier.fillMaxSize().padding(32.dp),
                                verticalArrangement = Arrangement.Center,
                                horizontalAlignment = Alignment.CenterHorizontally,
                            ) {
                                Text("Pick a chat or workspace", style = MaterialTheme.typography.titleLarge)
                                Spacer(Modifier.height(6.dp))
                                Text("Agents waiting on you appear at the top of Home.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        } else {
                            DetailContent(
                                route = current,
                                fleet = fleet,
                                activity = activity,
                                showBack = detailStack.size > 1,
                                onBack = ::pop,
                                onPush = ::push,
                            )
                        }
                    }
                }
            }
        } else {
            // Compact Phone Layout: Material 3 NavigationBar + Full-screen Detail Stack
            val currentDetail = detailStack.lastOrNull()
            Scaffold(
                snackbarHost = { SnackbarHost(snackbar) },
                bottomBar = {
                    if (currentDetail == null && state.hasComputers) {
                        NavigationBar {
                            RootTab.entries.forEach { t ->
                                NavigationBarItem(
                                    selected = tab == t,
                                    onClick = {
                                        tab = t
                                        if (t != RootTab.SETTINGS) settingsPage = SettingsPage.HUB
                                    },
                                    label = { Text(t.label) },
                                    icon = {
                                        if (t == RootTab.HOME && state.waitingCount > 0) {
                                            BadgedBox(badge = { Badge { Text("${state.waitingCount}") } }) {
                                                Icon(t.icon, contentDescription = t.label)
                                            }
                                        } else {
                                            Icon(t.icon, contentDescription = t.label)
                                        }
                                    },
                                )
                            }
                        }
                    }
                },
            ) { padding ->
                Box(modifier = Modifier.fillMaxSize().padding(padding)) {
                    if (currentDetail != null) {
                        DetailContent(
                            route = currentDetail,
                            fleet = fleet,
                            activity = activity,
                            showBack = true,
                            onBack = ::pop,
                            onPush = ::push,
                        )
                    } else {
                        TabRootContent(
                            tab = tab,
                            settingsPage = settingsPage,
                            fleet = fleet,
                            activity = activity,
                            onOpenChat = { k, t -> push(DetailRoute.Chat(k, t)) },
                            onOpenTerm = { k, t -> push(DetailRoute.Term(k, t)) },
                            onOpenWorkspace = { k -> push(DetailRoute.Workspace(k)) },
                            onOpenComputer = { d -> push(DetailRoute.Computer(d)) },
                            onOpenPair = { showPair = true },
                            onOpenVoice = { showVoice = true },
                            onNewWorkspace = { d, f -> newWorkspaceTarget = d to f },
                            onNewProject = { d -> newProjectDevice = d },
                            onOpenGitHubSettings = { tab = RootTab.SETTINGS; settingsPage = SettingsPage.GITHUB },
                        )
                    }
                }
            }
        }
    }

    if (showPair) {
        PairSheet(fleet = fleet, onDismiss = { showPair = false })
    }

    if (showVoice) {
        VoiceCommandSheet(
            fleet = fleet,
            onDismiss = { showVoice = false },
            onOpenChat = { key, title -> push(DetailRoute.Chat(key, title)) },
        )
    }

    newWorkspaceTarget?.let { (dev, folder) ->
        NewWorkspaceSheet(
            fleet = fleet,
            initialDevice = dev,
            initialFolder = folder,
            onDismiss = { newWorkspaceTarget = null },
            onCreated = { pane -> if (pane != null) push(DetailRoute.Chat(pane, "New Chat")) },
        )
    }

    newProjectDevice?.let { dev ->
        NewProjectSheet(fleet = fleet, device = dev, onDismiss = { newProjectDevice = null })
    }
}

@Composable
private fun TabRootContent(
    tab: RootTab,
    settingsPage: SettingsPage,
    fleet: FleetController,
    activity: FragmentActivity?,
    onOpenChat: (PaneKey, String) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenComputer: (String) -> Unit,
    onOpenPair: () -> Unit,
    onOpenVoice: () -> Unit,
    onNewWorkspace: (String?, String?) -> Unit,
    onNewProject: (String) -> Unit,
    onOpenGitHubSettings: () -> Unit,
) {
    when (tab) {
        RootTab.HOME -> HomeScreen(
            fleet = fleet,
            activity = activity,
            onOpenChat = onOpenChat,
            onOpenTerm = onOpenTerm,
            onOpenWorkspace = onOpenWorkspace,
            onOpenPair = onOpenPair,
            onOpenVoice = onOpenVoice,
            onNewWorkspace = { onNewWorkspace(null, null) },
        )

        RootTab.WORKSPACES -> WorkspacesScreen(
            fleet = fleet,
            onOpenWorkspace = onOpenWorkspace,
            onOpenComputer = onOpenComputer,
            onNewProject = onNewProject,
            onNewWorkspace = onNewWorkspace,
        )

        RootTab.PRS -> PullRequestsScreen(
            fleet = fleet,
            onOpenGitHubSettings = onOpenGitHubSettings,
        )

        RootTab.SETTINGS -> SettingsScreen(
            fleet = fleet,
            activity = activity,
            initialPage = settingsPage,
            onOpenPair = onOpenPair,
            onOpenComputer = onOpenComputer,
        )
    }
}

@Composable
private fun DetailContent(
    route: DetailRoute,
    fleet: FleetController,
    activity: FragmentActivity?,
    showBack: Boolean,
    onBack: () -> Unit,
    onPush: (DetailRoute) -> Unit,
) {
    when (route) {
        is DetailRoute.Chat -> ChatScreen(
            fleet = fleet,
            key = route.key,
            fallbackTitle = route.title,
            activity = activity,
            showBack = showBack,
            onBack = onBack,
            onOpenWorkspace = { onPush(DetailRoute.Workspace(it)) },
            onOpenTerm = { k, t -> onPush(DetailRoute.Term(k, t)) },
        )

        is DetailRoute.Term -> TerminalScreen(
            fleet = fleet,
            key = route.key,
            title = route.title,
            showBack = showBack,
            onBack = onBack,
            onSwitchPane = { k, t -> onPush(DetailRoute.Term(k, t)) },
            onOpenConvertedChat = { k, t -> onPush(DetailRoute.Chat(k, t)) },
        )

        is DetailRoute.Workspace -> WorkspaceDetailScreen(
            fleet = fleet,
            key = route.key,
            onBack = onBack,
            onOpenChat = { k, t -> onPush(DetailRoute.Chat(k, t)) },
            onOpenTerm = { k, t -> onPush(DetailRoute.Term(k, t)) },
            onOpenChanges = { onPush(DetailRoute.Changes(it)) },
            onOpenComputer = { onPush(DetailRoute.Computer(it)) },
        )

        is DetailRoute.Changes -> ChangesScreen(
            fleet = fleet,
            key = route.key,
            onBack = onBack,
        )

        is DetailRoute.Computer -> ComputerDetailScreen(
            fleet = fleet,
            device = route.device,
            onBack = onBack,
        )
    }
}
