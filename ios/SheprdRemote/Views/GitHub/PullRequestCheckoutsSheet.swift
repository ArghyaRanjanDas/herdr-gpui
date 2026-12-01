import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// The pull request screen's toolbar button: how many computers have a
/// workspace on it, opening the sheet that lists them.
struct PullRequestCheckoutsButton: View {
    let computers: Int
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                Image(systemName: "macbook.and.iphone")
                if computers > 0 {
                    Text(verbatim: "\(computers)").font(.subheadline.weight(.semibold).monospacedDigit())
                }
            }
        }
        .accessibilityLabel(computers == 1 ? "Checked out on 1 computer" : "Checked out on \(computers) computers")
    }
}

/// Every workspace on a pull request, under its computer, each opening its
/// workspace; at the bottom, checking it out on another computer.
struct PullRequestCheckoutsSheet: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let checkouts: PullRequestCheckouts
    let computers: [ComputerWorkspaces]
    let title: String?
    let open: (WorkspaceKey) -> Void
    @State private var checkingOut = false

    var body: some View {
        let places = checkouts.places(in: computers)
        NavigationStack {
            List {
                Section {
                    Text(summary(places))
                        .font(.subheadline).foregroundStyle(.secondary)
                        .listRowBackground(Color.clear)
                        .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
                }
                ForEach(places) { place in
                    Section {
                        ForEach(place.workspaces) { workspace in
                            Button {
                                dismiss()
                                open(WorkspaceKey(device: place.device, workspace: workspace.id))
                            } label: {
                                HStack(spacing: 8) {
                                    WorkspaceRow(workspace: workspace, repositoryLabel: workspace.repositoryName)
                                    Image(systemName: "chevron.forward")
                                        .font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                                        .accessibilityHidden(true)
                                }
                            }
                            .foregroundStyle(.primary)
                        }
                    } header: {
                        ComputerHeader(device: place.device)
                    }
                }
                Section {
                    Button {
                        checkingOut = true
                    } label: {
                        Label("Check Out on Another Computer", systemImage: "plus.rectangle.on.folder")
                            .font(.body.weight(.semibold)).frame(maxWidth: .infinity).padding(.vertical, 6)
                    }
                    .buttonStyle(.glassProminent)
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets())
                }
            }
            .listSectionSpacing(12)
            .navigationTitle("Checked Out On")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Close", systemImage: "xmark") { dismiss() }
                }
            }
            #if DEBUG
            .onAppear { if PullRequestDemo.mode == "detail-checkout" { checkingOut = true } }
            #endif
            .navigationDestination(isPresented: $checkingOut) {
                PullRequestCheckOutForm(checkouts: checkouts, computers: computers, title: title) { dismiss() }
            }
        }
    }

    private func summary(_ places: [ComputerCheckouts]) -> String {
        let count = places.reduce(0) { $0 + $1.workspaces.count }
        let branch = checkouts.branch
        switch (count, branch) {
        case (0, let branch?): return String(localized: "No workspace is on \(branch) yet.")
        case (0, nil): return String(localized: "No workspace is on this pull request yet.")
        case (1, let branch?): return String(localized: "1 workspace is on \(branch).")
        case (_, let branch?): return String(localized: "\(count) workspaces are on \(branch).")
        case (1, nil): return String(localized: "1 workspace is on this pull request.")
        case (_, nil): return String(localized: "\(count) workspaces are on this pull request.")
        }
    }
}

/// Checks a pull request out on a computer that has its repository and
/// not yet the pull request: a new worktree of its head, with a chat or a
/// terminal, as the new workspace form's Pull request start does.
struct PullRequestCheckOutForm: View {
    @Environment(AppModel.self) private var model
    let checkouts: PullRequestCheckouts
    let computers: [ComputerWorkspaces]
    let title: String?
    /// Closes the sheet this form is in.
    let done: () -> Void

    @State private var device: String?
    @State private var options: NewOptions?
    /// Whether the chosen computer can fetch a pull request; nil until it
    /// answers.
    @State private var fetches: Bool?
    @State private var loadedFrom: String?
    @State private var opens = NewWorkspaceRequest.Opens.chat
    @State private var agent = "claude"
    @State private var prompt = ""
    @State private var problem: String?
    @State private var creating = false

    /// A computer as the form offers it, and why it cannot take it.
    private struct Choice: Identifiable {
        var machine: Fleet.Machine
        var checkout: Home.Workspace?
        var blocked: String?
        var id: String { machine.id }
    }

    private var choices: [Choice] {
        let target = checkouts.target
        return model.fleet.machines.map { machine in
            let workspaces = computers.first { $0.device == machine.id }
                ?? ComputerWorkspaces(device: machine.id, computer: machine.computer.name, workspaces: [])
            let checkout = checkouts.checkout(on: workspaces)
            let blocked: String? = if workspaces.workspaces.contains(where: checkouts.carries) {
                String(localized: "Already checked out here")
            } else if case .online = machine.status {
                checkout == nil ? String(localized: "No checkout of \(target.owner)/\(target.repo)") : nil
            } else {
                String(localized: "Not connected")
            }
            return Choice(machine: machine, checkout: checkout, blocked: blocked)
        }
        .sorted { ($0.blocked == nil ? 0 : 1) < ($1.blocked == nil ? 0 : 1) }
    }

    /// The computer picked, else the one last used, else the first that
    /// can take it, as computers connect while the form is open.
    private var chosen: Choice? {
        let open = choices.filter { $0.blocked == nil }
        return open.first { $0.id == device } ?? open.first { $0.id == model.recentDevice } ?? open.first
    }

    var body: some View {
        Form {
            Section {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "#\(checkouts.target.number) \(title ?? "")").font(.subheadline.weight(.semibold)).lineLimit(2)
                    if let branch = checkouts.branch {
                        Text(branch).font(.caption.monospaced()).foregroundStyle(.secondary)
                            .lineLimit(1).truncationMode(.middle)
                    }
                }
            } footer: {
                if checkouts.source == nil {
                    Text("Its branch is not known yet: sign in to GitHub on this phone, or share a computer's GitHub sign-in with it.")
                } else {
                    Text("The computer fetches the pull request's branch into a new worktree.")
                }
            }
            Section("Computer") {
                ForEach(choices) { choice in computerRow(choice) }
            }
            if fetches == true {
                Section("Opens in") {
                    Picker("Opens in", selection: $opens.animation()) {
                        Text("Chat").tag(NewWorkspaceRequest.Opens.chat)
                        Text("Terminal").tag(NewWorkspaceRequest.Opens.shell)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                }
                if opens == .chat {
                    Section("Agent") {
                        AgentGrid(agents: options?.agents ?? [], selection: $agent)
                        if let name = options?.agents.first(where: { $0.id == agent })?.name {
                            StartChoiceRow(agent: name)
                        }
                    }
                    Section("First prompt") {
                        FirstPromptField(prompt: $prompt)
                    }
                }
            }
            Section {
                Button(action: create) {
                    Group {
                        if creating {
                            ProgressView()
                        } else if let chosen {
                            Text("Check Out on \(model.displayName(chosen.machine.computer))")
                        } else {
                            Text("Check Out")
                        }
                    }
                    .font(.body.weight(.semibold)).frame(maxWidth: .infinity).padding(.vertical, 6)
                }
                .buttonStyle(.glassProminent)
                .disabled(!ready || creating)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
            } footer: {
                if let problem { Text(problem).foregroundStyle(.red) }
            }
        }
        .followsFirstPrompt(prompt)
        .navigationTitle(Text(verbatim: "Check Out #\(checkouts.target.number)"))
        .navigationBarTitleDisplayMode(.inline)
        .interactiveDismissDisabled(creating)
        .task(id: chosen?.id) { await load() }
    }

    private func computerRow(_ choice: Choice) -> some View {
        Button {
            device = choice.id
        } label: {
            HStack(spacing: 10) {
                Image(systemName: choice.machine.computer.via == nil ? "laptopcomputer" : "server.rack")
                    .font(.system(size: 14, weight: .medium)).foregroundStyle(Color.accentColor)
                    .frame(width: 30, height: 30)
                    .background(Color.accentColor.opacity(0.14), in: .rect(cornerRadius: 8))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 1) {
                    Text(model.displayName(choice.machine.computer)).foregroundStyle(.primary).lineLimit(1)
                    Text(choice.blocked ?? choice.checkout?.cwd ?? "")
                        .font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.head)
                }
                Spacer(minLength: 4)
                if choice.id == chosen?.id {
                    Image(systemName: "checkmark").font(.body.weight(.semibold)).foregroundStyle(Color.accentColor)
                }
            }
        }
        .tint(.primary)
        .disabled(choice.blocked != nil)
        .accessibilityAddTraits(choice.id == chosen?.id ? .isSelected : [])
    }

    private var ready: Bool {
        chosen != nil && checkouts.source != nil && fetches == true && loadedFrom == chosen?.id
            && (opens == .shell || !agent.isEmpty)
    }

    /// Reads the agents the computer runs, and whether it can fetch a pull
    /// request: one too old to list sources would make a plain worktree.
    private func load() async {
        guard let chosen, let checkout = chosen.checkout, chosen.id != loadedFrom else { return }
        let device = chosen.id
        // What was read belongs to the computer read: forgotten with it, so
        // returning to that computer before this read ends reads it again.
        loadedFrom = nil
        options = nil
        fetches = nil
        problem = nil
        do {
            let loaded = try await model.fleet.call(device) { client, token in try await client.newOptions(bearer: token) }
            let sources = try await model.fleet.call(device) { client, token in
                try await client.newSources(cwd: checkout.cwd, bearer: token)
            }
            guard !Task.isCancelled else { return }
            options = loaded
            agent = loaded.agent(preferring: agent)?.id ?? ""
            fetches = sources?.repository != nil
            loadedFrom = device
            if sources == nil {
                problem = String(localized: "Update Sheprd on this computer to check out pull requests from the phone.")
            } else if sources?.repository == nil {
                problem = String(localized: "This computer's checkout names no GitHub repository to fetch from.")
            }
        } catch where !Task.isCancelled {
            problem = error.localizedDescription
        } catch {}
    }

    private func create() {
        guard let chosen, let checkout = chosen.checkout, let source = checkouts.source else { return }
        let device = chosen.id
        let chatTitle = opens == .shell ? "Terminal" : options?.agents.first { $0.id == agent }?.name ?? "Chat"
        let name = WorkspaceStart.Picks.bounded("#\(checkouts.target.number) \(title ?? "")".trimmingCharacters(in: .whitespaces))
        let request = NewWorkspaceRequest(
            cwd: checkout.cwd,
            agent: agent,
            prompt: opens == .chat ? prompt.trimmingCharacters(in: .whitespacesAndNewlines) : "",
            start: opens == .chat ? model.startChoice(for: chatTitle).start : nil,
            session: checkout.session,
            title: name,
            source: source,
            opens: opens == .shell ? .shell : nil
        )
        creating = true
        problem = nil
        Task {
            defer { creating = false }
            do {
                let created = try await model.fleet.call(device) { client, token in
                    try await client.createWorkspace(request, bearer: token)
                }
                done()
                if request.opens == .shell {
                    if let pane = created.pane {
                        model.pendingRoute = .term(PaneKey(device: device, pane: pane), title: name)
                    }
                    return
                }
                model.recentAgent = request.agent
                model.opened(created, prompt: request.prompt, start: request.start, device: device, title: chatTitle)
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
