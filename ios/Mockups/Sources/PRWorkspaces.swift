import SwiftUI

// Where a pull request is checked out: every computer with a workspace on
// its branch, from the pull request's own screen.
// A: an "Open on" section under the title, grouped by computer.
// B: a toolbar button with a count, opening a sheet that also checks it
//    out on another computer.
// C: chips in the title card, one per computer, expanding in place.
// D: a glass bar at the bottom, its menu rising over the conversation.
// State 0 is the screen; state 1 the list open (A: no workspace yet).

private struct PRSpace: Identifiable {
    var id: String { computer + name }
    var computer: String
    var name: String
    var agent: Agent
    var status: Status
    var said: String
    var time: String
    var changed = 0
    var behind = 0
}

private struct PRSpot: Identifiable {
    var id: String { name }
    var name: String
    var symbol: String
    var online: Bool
    var asOf: String?
    var spaces: [PRSpace]
}

private enum Where {
    static let number = "#1783"
    static let title = "ci(ios): run the iOS checks on our macOS 27 runners"
    static let branch = "ci/ios-self-hosted-runners"

    static let spots: [PRSpot] = [
        PRSpot(name: "MacBook Pro", symbol: "laptopcomputer", online: true, asOf: nil, spaces: [
            PRSpace(computer: "MacBook Pro", name: "ios-self-hosted-runners", agent: .claude, status: .working,
                    said: "Running xcodebuild test on the 27.2 sim", time: "now", changed: 3),
        ]),
        PRSpot(name: "studio", symbol: "macstudio", online: true, asOf: nil, spaces: [
            PRSpace(computer: "studio", name: "sheprd", agent: .codex, status: .needsYou,
                    said: "Push to ci/ios-self-hosted-runners?", time: "4m"),
            PRSpace(computer: "studio", name: "review-1783", agent: .terminal, status: .idle,
                    said: "~/code/sheprd · zsh", time: "18m", behind: 2),
        ]),
        PRSpot(name: "mac-mini", symbol: "macmini", online: false, asOf: "7:23 AM", spaces: [
            PRSpace(computer: "mac-mini", name: "runner-check", agent: .claude, status: .done,
                    said: "Done in 12m · all eight VMs answer", time: "1h"),
        ]),
    ]

    static var spaceCount: Int { spots.reduce(0) { $0 + $1.spaces.count } }
    static let body = """
    **Why**

    The iOS workflow pinned both jobs to GitHub's `xcode-27` image, so they never used our tart runners. Those runners now run macOS 27.2 with Xcode 27.2; all eight VMs were replaced on 2026-11-30.

    **Change**

    - **Swift tests and simulator build** use `CI_MACOS_RUNNER` for members' code, the same expression as CI's checks job.
    - **TestFlight upload** stays on `xcode-27`: it imports signing keys.
    """
}

// MARK: - Shared screen

private struct PRScreen<Extra: View, Tool: View>: View {
    var chipsInCard = false
    var expanded = false
    @ViewBuilder var extra: Extra
    @ViewBuilder var tool: Tool

    var body: some View {
        NavigationStack {
            List {
                Section {
                    PRTitleCard(chips: chipsInCard, expanded: expanded)
                }
                extra
                Section("Conversation") {
                    HStack(alignment: .top, spacing: 10) {
                        GHAvatar(person: GHPerson(login: "penso", tint: .brown), size: 28)
                        VStack(alignment: .leading, spacing: 6) {
                            HStack {
                                Text("penso opened this").font(.subheadline.weight(.semibold))
                                Spacer()
                                Text("18m").font(.caption).foregroundStyle(.secondary)
                            }
                            GHMarkdown(text: Where.body)
                        }
                    }
                    .padding(.vertical, 4)
                }
            }
            .listSectionSpacing(14)
            .ghScreen(Where.number)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) { tool }
                ToolbarSpacer(.fixed, placement: .topBarTrailing)
                ToolbarItem(placement: .topBarTrailing) {
                    Button {} label: { Image(systemName: "safari") }
                }
            }
        }
    }
}

private struct PRTitleCard: View {
    var chips: Bool
    var expanded: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                GHStatePill(state: .open)
                Text(verbatim: "sheprd-labs/sheprd").font(.caption.monospaced()).foregroundStyle(.secondary)
            }
            Text(Where.title).font(.title3.weight(.semibold)).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 6) {
                GHAvatar(person: GHPerson(login: "penso", tint: .brown), size: 18)
                Text("penso · \(Where.branch) → main").font(.caption).foregroundStyle(.secondary)
                    .lineLimit(1).truncationMode(.middle)
            }
            Divider().padding(.vertical, 2)
            HStack(spacing: 5) {
                GHAvatar(person: GHPerson(login: "greptile-apps", tint: .gray), size: 18)
                Text("greptile-apps").font(.caption.weight(.medium))
                Image(systemName: "text.bubble").font(.caption2).foregroundStyle(.secondary)
            }
            .padding(.leading, 3).padding(.trailing, 8).padding(.vertical, 3)
            .background(.fill.tertiary, in: .capsule)
            if chips {
                Divider().padding(.vertical, 2)
                CardChips(expanded: expanded)
            }
        }
        .padding(.vertical, 4)
    }
}

/// A computer's symbol, struck through when it is offline.
private struct SpotIcon: View {
    var spot: PRSpot
    var size: CGFloat = 30

    var body: some View {
        Image(systemName: spot.symbol)
            .font(.system(size: size * 0.48, weight: .medium))
            .foregroundStyle(spot.online ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            .frame(width: size, height: size)
            .background(spot.online ? AnyShapeStyle(.tint.opacity(0.14)) : AnyShapeStyle(.fill.tertiary),
                        in: .rect(cornerRadius: size * 0.28))
    }
}

private struct OfflineTag: View {
    var asOf: String

    var body: some View {
        GHLabel("Offline · as of \(asOf)", systemImage: "wifi.slash")
            .font(.caption2).foregroundStyle(.orange).lineLimit(1)
    }
}

/// One workspace: its agent, what it last said, and how its branch stands.
private struct SpaceRow: View {
    var space: PRSpace
    var showsComputer = false
    var dim = false

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            AgentIcon(agent: space.agent, size: 26)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(space.name).font(.subheadline.weight(.semibold)).lineLimit(1)
                    if showsComputer {
                        Text(space.computer).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer(minLength: 4)
                    StatusMark(status: space.status)
                    Text(space.time).font(.caption).foregroundStyle(.secondary)
                }
                Text(space.said).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                if space.changed > 0 || space.behind > 0 {
                    HStack(spacing: 8) {
                        if space.changed > 0 {
                            GHLabel("\(space.changed) uncommitted", systemImage: "pencil")
                                .foregroundStyle(.yellow)
                        }
                        if space.behind > 0 {
                            GHLabel("\(space.behind) behind", systemImage: "arrow.down")
                                .foregroundStyle(.blue)
                        }
                    }
                    .font(.caption2.weight(.medium))
                }
            }
        }
        .opacity(dim ? 0.55 : 1)
    }
}

// MARK: - A: section under the title

struct PRWhereSection: View {
    var state: Int

    var body: some View {
        PRScreen {
            if state == 0 {
                ForEach(Where.spots) { spot in
                    Section {
                        ForEach(spot.spaces) { space in
                            NavigationLink {} label: { SpaceRow(space: space, dim: !spot.online) }
                        }
                    } header: {
                        if spot.id == Where.spots.first?.id {
                            VStack(alignment: .leading, spacing: 10) {
                                Text("Checked out on \(Where.spots.count) computers")
                                header(spot)
                            }
                        } else {
                            header(spot)
                        }
                    }
                }
            } else {
                Section("Checked out on") {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("No workspace is on \(Where.branch)").font(.subheadline.weight(.medium))
                        Text("Check it out in a new worktree to run or review it.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    Menu {
                        Button("MacBook Pro", systemImage: "laptopcomputer") {}
                        Button("studio", systemImage: "macstudio") {}
                    } label: {
                        Label("Check out on…", systemImage: "plus.rectangle.on.folder")
                    }
                }
            }
        } tool: {
            EmptyView()
        }
    }

    private func header(_ spot: PRSpot) -> some View {
        HStack(spacing: 6) {
            Image(systemName: spot.symbol)
            Text(spot.name)
            if let asOf = spot.asOf {
                Spacer()
                OfflineTag(asOf: asOf).textCase(nil)
            }
        }
    }
}

// MARK: - B: toolbar button and sheet
// State 1: the sheet. 2: checking it out on another computer (4: its end).
// 3: back in the sheet, the new worktree being made.

struct PRWhereSheet: View {
    var state: Int

    var body: some View {
        PRScreen {} tool: {
            Button {} label: {
                HStack(spacing: 4) {
                    Image(systemName: "macbook.and.iphone")
                    Text("\(Where.spots.count)").font(.subheadline.weight(.semibold).monospacedDigit())
                }
            }
        }
        .sheet(isPresented: .constant(state >= 1)) {
            NavigationStack {
                if state == 2 || state == 4 { CheckOutForm(scrolled: state == 4) } else { WhereList(making: state == 3) }
            }
            .presentationDetents([.large])
        }
    }
}

private struct WhereList: View {
    var making: Bool

    var body: some View {
        List {
            Section {
                Text("\(Where.spaceCount + (making ? 1 : 0)) workspaces are on \(Where.branch).")
                    .font(.subheadline).foregroundStyle(.secondary)
                    .listRowBackground(Color.clear).listRowInsets(.init(top: 0, leading: 4, bottom: 0, trailing: 4))
            }
            if making {
                Section {
                    spotHeader(name: "build-01", symbol: "server.rack", caption: "Checking out…")
                    HStack(spacing: 10) {
                        ProgressView().frame(width: 26, height: 26)
                        VStack(alignment: .leading, spacing: 2) {
                            Text("pr-1783").font(.subheadline.weight(.semibold))
                            Text("Fetching #1783 into a new worktree").font(.caption).foregroundStyle(.secondary)
                            ProgressView(value: 0.4).tint(.accentColor).padding(.top, 4)
                        }
                    }
                }
            }
            ForEach(Where.spots) { spot in
                Section {
                    HStack(spacing: 10) {
                        SpotIcon(spot: spot)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(spot.name).font(.headline)
                            if let asOf = spot.asOf {
                                OfflineTag(asOf: asOf)
                            } else {
                                Text(spot.spaces.count == 1 ? "1 workspace" : "\(spot.spaces.count) workspaces")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                    ForEach(spot.spaces) { space in
                        NavigationLink {} label: { SpaceRow(space: space, dim: !spot.online) }
                    }
                }
            }
            Section {
                Button {} label: {
                    Label("Check out on another computer", systemImage: "plus.rectangle.on.folder")
                        .font(.body.weight(.semibold)).frame(maxWidth: .infinity).padding(.vertical, 6)
                }
                .buttonStyle(.glassProminent)
                .listRowBackground(Color.clear)
                .listRowInsets(.init())
            }
        }
        .listSectionSpacing(12)
        .navigationTitle("Checked out on")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button {} label: { Image(systemName: "xmark") }
            }
        }
    }

    private func spotHeader(name: String, symbol: String, caption: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: symbol)
                .font(.system(size: 14, weight: .medium)).foregroundStyle(.tint)
                .frame(width: 30, height: 30)
                .background(.tint.opacity(0.14), in: .rect(cornerRadius: 8))
            VStack(alignment: .leading, spacing: 1) {
                Text(name).font(.headline)
                Text(caption).font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}

/// Where to check it out, as what, and who starts in it.
private struct CheckOutForm: View {
    var scrolled = false

    private struct Target: Identifiable {
        var id: String { name }
        var name: String
        var symbol: String
        var note: String
        var online = true
        var has = false
    }

    private let targets = [
        Target(name: "build-01", symbol: "server.rack", note: "~/code/sheprd"),
        Target(name: "MacBook Pro", symbol: "laptopcomputer", note: "Has it · adds another worktree", has: true),
        Target(name: "studio", symbol: "macstudio", note: "Has it · adds another worktree", has: true),
        Target(name: "air", symbol: "macbook", note: "Offline · as of yesterday", online: false),
        Target(name: "linux-box", symbol: "server.rack", note: "No checkout of sheprd-labs/sheprd", online: false),
    ]

    var body: some View {
        ScrollViewReader { proxy in
            form.task {
                guard scrolled else { return }
                try? await Task.sleep(for: .milliseconds(300))
                proxy.scrollTo("end", anchor: .bottom)
            }
        }
    }

    private var form: some View {
        List {
            Section {
                HStack(spacing: 10) {
                    GHStatePill(state: .open)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(Where.title).font(.subheadline.weight(.semibold)).lineLimit(1)
                        Text("#1783 · \(Where.branch)").font(.caption.monospaced()).foregroundStyle(.secondary)
                            .lineLimit(1).truncationMode(.middle)
                    }
                }
            }
            Section("Computer") {
                ForEach(targets) { target in
                    HStack(spacing: 10) {
                        Image(systemName: target.symbol).font(.system(size: 14, weight: .medium))
                            .foregroundStyle(target.online ? AnyShapeStyle(.tint) : AnyShapeStyle(.tertiary))
                            .frame(width: 30, height: 30)
                            .background(target.online ? AnyShapeStyle(.tint.opacity(0.14)) : AnyShapeStyle(.fill.quaternary),
                                        in: .rect(cornerRadius: 8))
                        VStack(alignment: .leading, spacing: 1) {
                            Text(target.name).font(.subheadline.weight(.medium))
                            Text(target.note).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                        }
                        Spacer()
                        if target.name == "build-01" {
                            Image(systemName: "checkmark").font(.body.weight(.semibold)).foregroundStyle(.tint)
                        }
                    }
                    .opacity(target.online ? 1 : 0.45)
                }
            }
            Section {
                LabeledContent("Worktree", value: "pr-1783")
                LabeledContent("Branch") {
                    Text(Where.branch).font(.callout.monospaced()).lineLimit(1).truncationMode(.middle)
                }
            } header: {
                Text("New worktree")
            } footer: {
                Text("Fetches the pull request's head from GitHub, so it works on a fork's branch too.")
            }
            Section("Start in it") {
                HStack(spacing: 8) {
                    starter(.claude, selected: true)
                    starter(.codex, selected: false)
                    starter(.terminal, selected: false)
                }
                .listRowBackground(Color.clear)
                .listRowInsets(.init())
                Text("Review this pull request and run its tests")
                    .foregroundStyle(.secondary)
            }
            Section {
                Button {} label: {
                    Text("Check out on build-01").font(.body.weight(.semibold))
                        .frame(maxWidth: .infinity).padding(.vertical, 6)
                }
                .buttonStyle(.glassProminent)
                .listRowBackground(Color.clear)
                .listRowInsets(.init())
                .id("end")
            }
        }
        .listSectionSpacing(12)
        .navigationTitle("Check out #1783")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button {} label: { Image(systemName: "chevron.left") }
            }
        }
    }

    private func starter(_ agent: Agent, selected: Bool) -> some View {
        VStack(spacing: 6) {
            AgentIcon(agent: agent, size: 30)
            Text(agent.name).font(.caption.weight(.medium))
        }
        .frame(maxWidth: .infinity).padding(.vertical, 10)
        .background(.background, in: .rect(cornerRadius: 16))
        .overlay {
            RoundedRectangle(cornerRadius: 16)
                .strokeBorder(selected ? AnyShapeStyle(.tint) : AnyShapeStyle(.clear), lineWidth: 2)
        }
    }
}

// MARK: - C: chips in the title card

private struct CardChips: View {
    var expanded: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Checked out on").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                Spacer()
                Image(systemName: expanded ? "chevron.up" : "chevron.down")
                    .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            }
            if expanded {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(Where.spots) { spot in
                        VStack(alignment: .leading, spacing: 8) {
                            HStack(spacing: 6) {
                                Image(systemName: spot.symbol).font(.caption).foregroundStyle(.secondary)
                                Text(spot.name).font(.caption.weight(.semibold))
                                if let asOf = spot.asOf { Spacer(); OfflineTag(asOf: asOf) }
                            }
                            ForEach(spot.spaces) { space in
                                HStack {
                                    SpaceRow(space: space, dim: !spot.online)
                                    Image(systemName: "chevron.right").font(.caption2.weight(.semibold))
                                        .foregroundStyle(.tertiary)
                                }
                                .padding(10)
                                .background(.fill.quaternary, in: .rect(cornerRadius: 14))
                            }
                        }
                    }
                }
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(Where.spots) { spot in chip(spot) }
                    }
                }
            }
        }
    }

    private func chip(_ spot: PRSpot) -> some View {
        let status = spot.spaces.map(\.status)
        return HStack(spacing: 6) {
            Image(systemName: spot.symbol).font(.caption)
            Text(spot.name).font(.caption.weight(.medium)).lineLimit(1)
            if spot.spaces.count > 1 {
                Text("\(spot.spaces.count)").font(.caption2.weight(.bold).monospacedDigit())
                    .padding(.horizontal, 5).background(.fill.secondary, in: .capsule)
            }
            if status.contains(.needsYou) {
                StatusMark(status: .needsYou)
            } else if status.contains(.working) {
                StatusMark(status: .working)
            }
            if !spot.online {
                Image(systemName: "wifi.slash").font(.caption2).foregroundStyle(.orange)
            }
        }
        .foregroundStyle(spot.online ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
        .padding(.horizontal, 10).padding(.vertical, 6)
        .background(.fill.tertiary, in: .capsule)
    }
}

struct PRWhereChips: View {
    var state: Int

    var body: some View {
        PRScreen(chipsInCard: true, expanded: state == 1) {} tool: { EmptyView() }
    }
}

// MARK: - D: bottom bar with a rising menu

struct PRWhereBar: View {
    var state: Int

    var body: some View {
        PRScreen {} tool: { EmptyView() }
            .overlay {
                if state == 1 {
                    Color.black.opacity(0.18).ignoresSafeArea()
                }
            }
            .overlay(alignment: .bottom) {
                VStack(spacing: 10) {
                    if state == 1 { panel }
                    bar
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 6)
            }
    }

    private var bar: some View {
        HStack(spacing: 10) {
            HStack(spacing: -6) {
                ForEach(Where.spots) { spot in
                    SpotIcon(spot: spot, size: 26)
                        .background(.background, in: .rect(cornerRadius: 8))
                }
            }
            VStack(alignment: .leading, spacing: 0) {
                Text("Open a workspace").font(.subheadline.weight(.semibold))
                Text("\(Where.spaceCount) on \(Where.spots.count) computers · 1 needs you")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            Image(systemName: state == 1 ? "chevron.down" : "chevron.up")
                .font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .glassEffect(.regular.interactive(), in: .capsule)
    }

    private var panel: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Where.spots) { spot in
                HStack(spacing: 6) {
                    Image(systemName: spot.symbol)
                    Text(spot.name)
                    Spacer()
                    if let asOf = spot.asOf { OfflineTag(asOf: asOf) }
                }
                .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                .padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 6)
                ForEach(spot.spaces) { space in
                    SpaceRow(space: space, dim: !spot.online)
                        .padding(.horizontal, 16).padding(.vertical, 8)
                }
            }
            Divider().padding(.top, 6)
            Label("Check out on another computer", systemImage: "plus.rectangle.on.folder")
                .font(.subheadline).foregroundStyle(.tint)
                .padding(16)
        }
        .glassEffect(.regular, in: .rect(cornerRadius: 26))
    }
}
