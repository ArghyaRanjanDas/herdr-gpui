import SheprdFleetLog
import SheprdRemoteCore
import SwiftUI

struct PublicRelaySheet: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @AppStorage("publicRelayDirectorySerial") private var newest = ""
    @State private var directory: PublicRelayDirectory?
    @State private var failure: String?
    @State private var addProblem: String?
    @State private var attempt = 0

    var body: some View {
        NavigationStack {
            List {
                if let directory {
                    Section {
                        if directory.relays.isEmpty {
                            Text("No public relays are available right now.").foregroundStyle(.secondary)
                        }
                        ForEach(directory.relays, id: \.endpoint) { relay in
                            HStack {
                                RelayLabelView(relay: relay.endpoint, label: relay.name.map { .init(name: $0) })
                                Spacer()
                                if model.savedRelays.typed.contains(relay.endpoint) {
                                    Label("Added", systemImage: "checkmark").font(.subheadline).foregroundStyle(.secondary)
                                } else {
                                    Button("Add") { add(relay, from: directory) }
                                        .buttonStyle(.bordered).buttonBorderShape(.capsule)
                                        .accessibilityLabel("Add \(relay.name ?? relay.endpoint.description)")
                                }
                            }
                        }
                    } footer: {
                        Text("From Sheprd’s signed directory. Choose a relay your paired computer listens on.")
                    }
                    if let addProblem { Text(addProblem).font(.footnote).foregroundStyle(.secondary) }
                } else if let failure {
                    Section {
                        Text(failure)
                        Button("Retry") { attempt += 1 }
                    }
                } else {
                    ProgressView("Loading public relays…")
                }
            }
            .navigationTitle("Public relays")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .task(id: attempt) {
            failure = nil
            do {
                let list = try await PublicRelayDownload.fetch(kept: UInt64(newest))
                try Task.checkCancellation()
                guard current(list) else { throw URLError(.cannotParseResponse) }
                newest = String(list.serial)
                directory = list
            } catch {
                guard !Task.isCancelled else { return }
                failure = "Couldn’t load a verified public relay directory."
            }
        }
    }

    private func current(_ list: PublicRelayDirectory) -> Bool {
        Date().timeIntervalSince1970 < Double(list.expires) && list.serial >= (UInt64(newest) ?? 0)
    }

    private func add(_ relay: PublicRelayDirectory.Entry, from list: PublicRelayDirectory) {
        guard current(list) else {
            directory = nil
            attempt += 1
            return
        }
        switch model.addRelay(relay.endpoint.description) {
        case .added, .known: addProblem = nil
        case .invalid: addProblem = "This relay has an invalid address."
        case .full: addProblem = "Remove a saved relay before adding another."
        }
    }
}
