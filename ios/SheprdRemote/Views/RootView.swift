import SheprdRemoteCore
import SheprdNearby
import SwiftUI

enum RootTab: Hashable { case home, workspaces, pullRequests, settings }

/// Home B: attention first, with Workspaces and its search, and Settings,
/// as tabs, or
/// iPad B's split view when the window is wide: an iPad, or a foldable
/// iPhone opened flat.
struct RootView: View {
    @Environment(AppModel.self) private var model
    @State private var tab = RootTab.home
    @State private var homePath: [Route] = []
    @State private var workspacesPath = NavigationPath()
    @State private var workspacesQuery = ""
    @State private var selection: Route?
    @State private var windowWidth: CGFloat = 0
    @State private var window = WindowState()
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase

    /// The width from which a window gets the split view. An unfolded
    /// iPhone can report a compact size class while it has an iPad mini's
    /// width, so the window's own width decides too.
    static let wideWidth: CGFloat = 600

    private var wide: Bool { sizeClass == .regular || windowWidth >= Self.wideWidth }

    var body: some View {
        Group {
            if wide {
                // The split view collapses to one column in a compact size
                // class, and the chat lays out its header by it.
                IPadRoot(pairing: $window.pairing, selection: $selection)
                    .environment(\.horizontalSizeClass, .regular)
            } else {
                tabs
            }
        }
        .padding(.top, model.agents.guide == nil ? 0 : model.agents.guideHeight)
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: model.agents.guide == nil)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { windowWidth = $0 }
        #if DEBUG
        // The simulator loop's made-up pull request (`-githubDemo`).
        .overlay { PullRequestDemoRoot() }
        #endif
        .environment(window)
        // Along the top edge on every screen; sheets carry their own.
        .overlay(alignment: .top) { SyncBar().ignoresSafeArea(edges: .top) }
        // The split view reports its own.
        .onChange(of: wide ? nil : compactFront, initial: true) { _, front in
            if let front { model.agents.front = front }
        }
        // Folding or unfolding keeps the open chat or terminal open.
        .onChange(of: wide) { _, nowWide in
            if nowWide {
                if let route = homePath.last { selection = route }
                homePath = []
            } else if let route = selection {
                tab = .home
                homePath = [route]
            }
        }
        // The split view presents it itself, over whichever sheet is open.
        .sheet(isPresented: Binding(get: { window.pairing && !wide }, set: { window.pairing = $0 })) {
            PairView().environment(model)
        }
        .alert(model.noticeTitle ?? "Not sent", isPresented: Binding(get: { model.notice != nil }, set: { if !$0 { model.notice = nil; model.noticeTitle = nil } })) {
        } message: {
            Text(model.notice ?? "")
        }
        // A panel's sheet presents it over itself, as here it would be
        // behind it.
        .sheet(item: Binding(get: { window.panelOpen ? nil : model.creating }, set: { model.creating = $0 })) {
            CreatingSheet(creating: $0).environment(model)
        }
        .sheet(item: Bindable(model).voice, onDismiss: nil) { session in
            VoiceSheet(session: session).environment(model)
        }
        .sheet(item: Bindable(model).pendingPullRequest) { route in
            PullRequestSheet(route: route).environment(model)
        }
        // A panel's sheet draws it instead, as here it would be behind it.
        .nearbyCard(window, when: !window.panelOpen)
        // A first computer gets the card at once; later ones, the banner.
        .onChange(of: model.nearbyOffer?.id, initial: true) {
            if model.computers.isEmpty, window.nearby == nil { window.nearby = model.nearbyOffer }
        }
        .onChange(of: model.offeredNearby) { _, offered in
            model.dismissedNearby.formIntersection(offered)
            // Its dialog closed there. Once paired, the card finishes first.
            if let shown = window.nearby, !offered.contains(shown.fingerprintPrefix),
               !model.computers.contains(where: { shown.matches($0.fingerprint) }) {
                window.nearby = nil
            }
        }
        // Bluetooth looks for computers while pairing is likely, so its
        // permission prompt comes when the person is pairing, and once
        // allowed, whenever the app is in front, to offer new ones. Shared
        // by every window: each says whether it wants it.
        .onChange(of: lookingOverBluetooth, initial: true) { _, looking in
            model.bluetooth.look(looking, for: window)
        }
        .onDisappear { model.bluetooth.look(false, for: window) }
        #if DEBUG
        .task { await followLaunchArguments() }
        #endif
        // The microphone never stays open behind the app, or its lock.
        .onChange(of: scenePhase) { _, phase in
            if phase == .background { model.voice = nil; model.agents.clearGuide() }
        }
        .onChange(of: LockState.shared.locked) { _, locked in
            if locked { model.agents.clearGuide() }
            guard !locked, let talk = model.pendingTalk else { return }
            model.pendingTalk = nil
            model.talk(saying: talk.words)
        }
        // Forgetting the last computer leaves only Home, which offers pairing.
        .onChange(of: model.hasComputers) { _, has in
            if !has { tab = .home }
        }
        .onChange(of: model.pendingTab) { _, wanted in
            // The split view picks its sidebar's tab itself.
            guard let wanted, !wide else { return }
            if model.pendingTabRoot {
                switch wanted {
                case .home: homePath = []
                case .workspaces: workspacesPath = NavigationPath()
                case .pullRequests, .settings: break
                }
                model.pendingTabRoot = false
            }
            tab = wanted
            model.pendingTab = nil
        }
        .onChange(of: model.pendingRoute, initial: true) { _, route in
            guard let route else { return }
            let replaced = model.pendingRouteReplaces
            model.pendingRouteReplaces = nil
            if wide {
                selection = route
            } else if replaced != nil, tab == .workspaces, !workspacesPath.isEmpty {
                // The terminal being replaced is the one on screen, on top
                // of this tab's stack; the route takes its place there.
                workspacesPath.removeLast()
                workspacesPath.append(route)
            } else {
                tab = .home
                if let replaced { homePath.removeAll { $0.showsTerminal(replaced) } }
                if homePath.last?.opensSameTab(as: route) != true {
                    homePath.append(route)
                }
            }
            model.pendingRoute = nil
        }
        .onChange(of: model.pendingWorkspace) { _, key in
            // The split view opens it in its sidebar's Workspaces tab.
            guard let key, !wide else { return }
            showWorkspace(key)
            model.pendingWorkspace = nil
        }
    }

    /// What the tabs show, for agents asking (`AgentControl`): the
    /// Workspaces tab's stack holds pages no screen names.
    private var compactFront: AgentControl.Front {
        AgentControl.Front(
            tab: tab,
            route: tab == .home ? homePath.last : nil,
            // Pairing and the nearby card cover the tab.
            unnamed: (tab == .workspaces && !workspacesPath.isEmpty) || window.pairing || window.nearby != nil,
            settingsPage: model.agents.settingsPath.last
        )
    }

    /// Goes back to the workspace when it is in the stack, else makes it
    /// the whole stack, so Back from it returns to Home whatever was open.
    private func showWorkspace(_ key: WorkspaceKey) {
        let route = Route.workspace(key)
        if let index = homePath.firstIndex(of: route) {
            homePath.removeSubrange((index + 1)...)
        } else {
            homePath = [route]
        }
    }

    private var lookingOverBluetooth: Bool {
        NearbyScan(
            pairingLikely: window.pairing || model.computers.isEmpty,
            exchanging: window.exchanging,
            foreground: scenePhase == .active,
            allowed: NearbyBluetooth.allowed
        ).looking
    }

    private var tabs: some View {
        TabView(selection: $tab) {
            Tab("Home", systemImage: "house", value: RootTab.home) {
                NavigationStack(path: $homePath) {
                    HomeTab(pairing: $window.pairing).makesRoomForConnectionToast().withRoutes()
                }
                .environment(\.workspaceDestination, .pending)
                // No tabs until there is something to show in them.
                .slidesTabBar(hidden: !homePath.isEmpty || !model.hasComputers)
                .connectionToast(pairing: $window.pairing)
            }
            .badge(model.fleet.waiting)
            Tab("Workspaces", systemImage: "square.stack.3d.up", value: RootTab.workspaces) {
                NavigationStack(path: $workspacesPath) { WorkspacesTab(query: $workspacesQuery).makesRoomForConnectionToast().withRoutes() }
                    .slidesTabBar(hidden: !workspacesPath.isEmpty)
                    .connectionToast(pairing: $window.pairing)
            }
            Tab("PRs", systemImage: "arrow.triangle.pull", value: RootTab.pullRequests) {
                NavigationStack { PullRequestsTab().makesRoomForConnectionToast() }
                    .connectionToast(pairing: $window.pairing)
            }
            Tab("Settings", systemImage: "gearshape", value: RootTab.settings) {
                NavigationStack(path: Bindable(model.agents).settingsPath) { SettingsView().makesRoomForConnectionToast() }
                    .connectionToast(pairing: $window.pairing)
            }
        }
    }
}

#if DEBUG
extension RootView {
    /// For the simulator loop (`ios/README.md`), which cannot tap:
    /// `-pairLink URL` pairs without the camera (the desktop still
    /// approves), `-openLink URL` opens a Live Activity's link as a tap on
    /// the activity would, `-openTerm PANE` opens the terminal pane of
    /// whichever computer lists it, `-tab workspaces|settings` picks
    /// that tab, `-openWorkspace ID` opens that workspace in the Workspaces
    /// tab, `-newWorkspace YES` opens the new workspace form,
    /// `-openComputer YES` opens the first computer's page from Workspaces,
    /// `-editComputers YES` opens Settings > Computers in Edit, and
    /// `-openRelays YES` opens Settings' relays, and `-openNotifications YES`
    /// Settings > Notifications. In a
    /// chat, `-session YES` opens its session sheet and `-draft TEXT`
    /// types into the composer. `-voiceSay TEXT` runs a spoken command as
    /// if it were heard, as the simulator has no microphone, and
    /// `-voiceThen TEXT` follows it with another. `-sampleChat YES` opens a
    /// made-up chat, for screenshots without anyone's real prompts, and
    /// `-sampleChat effects` one with text sizes and message effects, and
    /// `-sampleChat activity` one running sub-agents, shells, and a plan.
    func followLaunchArguments() async {
        let defaults = UserDefaults.standard
        // `-demo YES` explores the demo, as its button does, and
        // `-demoChat PANE` then opens one of its chats (`DemoData`).
        if defaults.bool(forKey: "demo") { model.startDemo() }
        if let pane = defaults.string(forKey: "demoChat"),
           let item = model.fleet.chatItems.first(where: { $0.key.pane == pane && DemoFleet.owns($0.key.device) }) {
            model.pendingRoute = .chat(item.key, title: item.chat.title)
        }
        if let link = defaults.string(forKey: "pairLink"),
           !model.computers.contains(where: { (try? PairingLink(link))?.fingerprint == $0.fingerprint }) {
            let pairing = PairingModel()
            pairing.pair(link, deviceName: "Simulator") { model.add($0) }
        }
        if let text = defaults.string(forKey: "openLink"), let url = URL(string: text) {
            // Lets the first home arrive, so the chat has its title.
            try? await Task.sleep(for: .seconds(2))
            model.open(url)
        }
        switch defaults.string(forKey: "tab") {
        case "workspaces": tab = .workspaces
        case "pullRequests": tab = .pullRequests
        case "settings": tab = .settings
        default: break
        }
        if let tags = defaults.string(forKey: "computerTags"), let computer = model.computers.first {
            model.setTags(tags.split(separator: ",").map(String.init), for: computer)
        }
        if let words = defaults.string(forKey: "voiceSay") {
            try? await Task.sleep(for: .seconds(3))
            model.talk(saying: words)
            // `-voiceConfirm YES` presses Start.
            if defaults.bool(forKey: "voiceConfirm") {
                try? await Task.sleep(for: .seconds(5))
                await model.voice?.confirm()
            }
            // `-voiceThen TEXT` says something next, as a follow-up.
            if let next = defaults.string(forKey: "voiceThen") {
                try? await Task.sleep(for: .seconds(8))
                model.voice = nil
                try? await Task.sleep(for: .seconds(1))
                model.talk(saying: next)
            }
        }
        if defaults.bool(forKey: "newWorkspace") {
            try? await Task.sleep(for: .seconds(2))
            model.creating = .workspace(device: nil)
        }
        if let workspace = defaults.string(forKey: "openWorkspace") {
            try? await Task.sleep(for: .seconds(2))
            if let machine = model.fleet.machines.first(where: { $0.home?.workspaces.contains { $0.id == workspace } == true }) {
                tab = .workspaces
                workspacesPath.append(WorkspaceKey(device: machine.id, workspace: workspace))
            }
        }
        if defaults.string(forKey: "sampleChat") == "activity" {
            model.pendingRoute = .chat(.activitySample, title: "Rail on iOS")
        } else if defaults.string(forKey: "sampleChat") == "effects" {
            model.pendingRoute = .chat(.effectsSample, title: "Release checks")
        } else if defaults.bool(forKey: "sampleChat") {
            model.pendingRoute = .chat(.sample, title: "Weather widget")
        }
        if let pane = defaults.string(forKey: "openTerm") {
            try? await Task.sleep(for: .seconds(2))
            if let item = model.fleet.terminalItems.first(where: { $0.terminal.panes.contains { $0.pane == pane } }) {
                model.pendingRoute = .term(PaneKey(device: item.computer.device, pane: pane), title: item.terminal.label)
            }
        }
        await PullRequestsBench.runIfAsked(model: model)
    }
}
#endif

/// The form for a new workspace or chat, wherever it is presented.
struct CreatingSheet: View {
    let creating: Creating

    var body: some View {
        switch creating {
        case let .project(device): NewProjectSheet(device: device)
        case let .workspace(device, folder, session): NewWorkspaceSheet(device: device, folder: folder, session: session)
        case let .chat(device, workspace, label, agent): NewChatSheet(device: device, workspace: workspace, label: label, agent: agent)
        }
    }
}

extension View {
    func withRoutes() -> some View {
        navigationDestination(for: Route.self) { $0.screen.makesRoomForConnectionToast() }
    }

    /// Slides a tab's bar in and out with its stack. The screens pushed on
    /// the stack hide the bar themselves; on their own, it snaps back when
    /// they go.
    func slidesTabBar(hidden: Bool) -> some View {
        toolbar(hidden ? .hidden : .visible, for: .tabBar)
            .animation(.default, value: hidden)
    }
}

extension Route {
    @ViewBuilder var screen: some View {
        switch self {
        case let .chat(key, title): ChatScreen(key: key, title: title)
        case let .term(key, title): TerminalScreen(key: key, title: title)
        case let .workspace(key): WorkspaceScreen(key: key)
        case let .worktrees(key): WorktreesScreen(key: key)
        case let .changes(key): ChangesScreen(key: key)
        case let .browser(key, title): ServedBrowserScreen(key: key, title: title)
        }
    }
}
