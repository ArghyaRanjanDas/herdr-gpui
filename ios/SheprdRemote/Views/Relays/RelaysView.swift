import SheprdRemoteCore
import SheprdRelay
import SwiftUI
import UIKit

/// Relays saved on this phone, their reachability, and the two ways to add one.
struct RelaysView: View {
    @Environment(AppModel.self) private var model
    @AppStorage("relayDiagnosticHistory") private var historyData = Data()
    @State private var browsing = false
    @State private var address = ""
    @State private var problem: String?
    /// Whether each relay answered, for as long as the screen shows.
    @State private var reach: [RelayEndpoint: RelayDiagnostic] = [:]
    @FocusState private var typing: Bool
    /// A relay computers named, waiting for the user to confirm removing it.
    @State private var removing: RelayEndpoint?

    var body: some View {
        let relays = model.savedRelays.relays
        List {
            Section {
                if relays.isEmpty {
                    Text("Browse public relays or enter an address below. Relays shared by paired computers also appear here.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                ForEach(relays, id: \.self) { relay in
                    let naming = model.computers(naming: relay)
                    // What a computer naming it calls it, in `[remote] relays`.
                    let label = naming.lazy.compactMap { $0.relay?.label(for: relay) }.first
                    RelayRow(relay: relay, label: label, diagnostic: reach[relay], naming: naming.map(model.displayName))
                }
                .onDelete { offsets in
                    for relay in offsets.map({ relays[$0] }) {
                        // One a computer named is how that computer is
                        // reached away from home: asked first.
                        if model.computers(naming: relay).isEmpty {
                            model.removeRelay(relay)
                        } else {
                            removing = relay
                        }
                    }
                }
            } header: {
                Text("Saved relays")
            } footer: {
                if !relays.isEmpty {
                    Text("Each computer is tried on the relays it named, then on the ones you added. A relay sees only encrypted traffic. A relay you remove is not tried again until you add it back.")
                }
            }
            Section {
                Button { browsing = true } label: {
                    HStack {
                        Label("Browse public relays", systemImage: "globe")
                        Spacer()
                        Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                    }
                }
            }
            Section {
                // Verbatim: a localized key that is a URL is drawn as a link.
                TextField("Relay address", text: $address, prompt: Text(verbatim: "https://relay.example.org"))
                    .keyboardType(.URL)
                    .textContentType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.done)
                    .focused($typing)
                    .onSubmit(add)
                Button("Add Relay", systemImage: "plus", action: add)
                    .disabled(address.trimmingCharacters(in: .whitespaces).isEmpty)
                if let problem {
                    Label(problem, systemImage: "exclamationmark.triangle")
                        .font(.footnote)
                        .foregroundStyle(.orange)
                }
            } header: {
                Text("Add by address")
            } footer: {
                Text("Type the address of a relay a paired computer listens on, to reach that computer through it. A computer not paired yet is still paired nearby or on its network first.")
            }
            Section("Diagnostics") {
                Text("Checks are saved on this phone, including failures. Pull to refresh. Relay info reachability does not test a connection to a computer.")
                    .font(.footnote)
                if !history.entries.isEmpty {
                    ShareLink("Share relay diagnostics", item: history.report)
                    DisclosureGroup("Recent checks") {
                        ForEach(Array(history.entries.reversed().enumerated()), id: \.offset) { _, entry in
                            Text(entry.report).font(.caption).textSelection(.enabled)
                        }
                    }
                    Button("Clear diagnostics", role: .destructive) { historyData = Data() }
                }
            }
        }
        // An alert, not a confirmation dialog: on iPhone that one floats over
        // the bottom of the list, away from the row swiped.
        .alert(
            "Remove this relay?",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { relay in
            Button("Remove", role: .destructive) { model.removeRelay(relay) }
            Button("Cancel", role: .cancel) {}
        } message: { relay in
            let names = model.computers(naming: relay).map(model.displayName).formatted(.list(type: .and))
            Text("\(names) will no longer be reached through it, until you add it back.")
        }
        .sheet(isPresented: $browsing) { PublicRelaySheet() }
        .navigationTitle("Relays")
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await check(relays, again: true) }
        // Again whenever the list changes: a relay just added is checked.
        .task(id: relays) { await check(relays, again: false) }
    }

    private var history: RelayDiagnosticHistory {
        (try? JSONDecoder().decode(RelayDiagnosticHistory.self, from: historyData)) ?? RelayDiagnosticHistory()
    }

    private func add() {
        switch model.addRelay(address) {
        case .added:
            address = ""
            problem = nil
            typing = false
        case .known:
            address = ""
            problem = "That relay is already here."
        case .invalid:
            problem = "That is not a relay's address. Type one such as https://relay.example.org."
        case .full:
            problem = "Remove a relay before adding another: \(SavedRelays.limit) are kept at most."
        }
    }

    /// Asks every relay whether it answers, all at once.
    private func check(_ relays: [RelayEndpoint], again: Bool) async {
        if again { reach = [:] }
        await withTaskGroup(of: (RelayEndpoint, RelayDiagnostic).self) { group in
            for relay in relays where reach[relay] == nil {
                group.addTask { (relay, await RelayReach.diagnose(relay)) }
            }
            for await (relay, answer) in group {
                guard !Task.isCancelled else { continue }
                reach[relay] = answer
                var saved = history
                saved.append(answer)
                if let data = try? JSONEncoder().encode(saved) { historyData = data }
            }
        }
    }
}

/// One relay: a dot for whether it answers, its name or address, then that
/// in words and which computers named it, and its label's description and
/// tags.
private struct RelayRow: View {
    var relay: RelayEndpoint
    var label: RelayLabel?
    var diagnostic: RelayDiagnostic?
    private var reach: RelayReach? { diagnostic?.reach }
    var naming: [String]

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: "circle.fill")
                .font(.system(size: 9))
                .foregroundStyle(color)
                .accessibilityHidden(true)
            RelayLabelView(relay: relay, label: label, status: line)
        }
        .accessibilityElement(children: .combine)
    }

    private var color: Color {
        switch reach {
        case .reachable: .green
        case .noWebSocket, .notARelay, .unreachable, .banned: .red
        case nil: Color(.tertiaryLabel)
        }
    }

    private var status: String {
        switch reach {
        case .reachable: "Reachable"
        case .noWebSocket: "No WebSocket, which this \(UIDevice.current.model) needs"
        case .notARelay: diagnostic?.detail ?? "Invalid relay response"
        case .banned, .unreachable: diagnostic?.detail ?? "Check failed"
        case nil: "Checking…"
        }
    }

    private var line: String {
        guard !naming.isEmpty else { return status }
        return "\(status) · \(naming.formatted(.list(type: .and)))"
    }
}
