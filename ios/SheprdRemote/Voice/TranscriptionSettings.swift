import SheprdVoice
import SwiftUI

/// Settings > Voice > Transcription: who writes down what is said in voice
/// mode. The phone always shows the words as they come; a provider, when
/// chosen, writes the message that is sent.
struct TranscriptionSettings: View {
    @State private var saved: TranscriptionAccount?
    @State private var problem = ""

    var body: some View {
        Section {
            NavigationLink {
                TranscriptionProviderPage(saved: $saved)
            } label: {
                LabeledContent("Transcribe With", value: saved?.provider.name ?? "Apple, on this phone")
            }
            .accessibilityIdentifier("transcription-provider")
            if !problem.isEmpty { Text(problem).font(.footnote) }
        } header: {
            Text("Transcription")
        } footer: {
            Text("For voice mode in chats. A cloud provider can catch names and code words the phone misses; it adds a moment before each message goes.")
        }
        .onAppear {
            do { saved = try TranscriptionAccount.load() }
            catch { problem = error.localizedDescription }
        }
    }
}

private struct TranscriptionProviderPage: View {
    @Environment(AppModel.self) private var app
    @Binding var saved: TranscriptionAccount?
    @State private var provider: TranscriptionProvider?
    @State private var key = ""
    @State private var model = ""
    @State private var address = ""
    @State private var message = ""
    @Environment(\.dismiss) private var dismiss

    private var account: TranscriptionAccount? {
        provider.map {
            TranscriptionAccount(provider: $0, model: model.trimmingCharacters(in: .whitespaces),
                                 key: key.trimmingCharacters(in: .whitespacesAndNewlines),
                                 address: $0.needsAddress ? address : nil)
        }
    }

    var body: some View {
        Form {
            Section {
                Picker("Provider", selection: $provider) {
                    Text("Apple, on this phone").tag(TranscriptionProvider?.none)
                    ForEach(TranscriptionProvider.allCases, id: \.self) { option in
                        Text(option.name).tag(Optional(option))
                    }
                }
                .pickerStyle(.inline)
                .labelsHidden()
            }
            if let provider {
                Section {
                    SecureField("API key", text: $key)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    if provider == .elevenlabs && ElevenLabsKey.looksLikeID(key) {
                        Label(ElevenLabsKey.notTheID, systemImage: "exclamationmark.triangle.fill")
                            .font(.footnote).foregroundStyle(.orange)
                    }
                    TextField("Model", text: $model, prompt: Text(provider.defaultModel))
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    if provider.needsAddress {
                        TextField("Address, such as https://example.com/v1", text: $address)
                            .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                    }
                } footer: {
                    VStack(alignment: .leading, spacing: 6) {
                        if provider == .elevenlabs { Text(ElevenLabsKey.listeningPermissions) }
                        Text("What you say in voice mode goes to \(provider.name) as audio and uses your credits. The key stays on this phone.")
                    }
                }
            }
            Section {
                Button(provider == nil ? "Use the Phone" : "Use \(provider?.name ?? "")") {
                    do {
                        try TranscriptionAccount.save(account)
                        saved = account
                        dismiss()
                    } catch {
                        message = error.localizedDescription
                        app.fleet.reportVoice("transcription \(provider?.name ?? "Apple") save: \(error.localizedDescription)")
                    }
                }
                .disabled(account == saved || (provider != nil && account?.valid != true))
                if !message.isEmpty { Text(message).font(.footnote) }
            }
        }
        .navigationTitle("Transcription")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            provider = saved?.provider
            fill()
        }
        .onChange(of: provider) { fill() }
    }

    /// The saved account's details for its provider, else the speaking
    /// voice's key when it is an account with the same provider.
    private func fill() {
        message = ""
        if let saved, saved.provider == provider {
            key = saved.key
            model = saved.model == saved.provider.defaultModel ? "" : saved.model
            address = saved.address ?? ""
            return
        }
        model = ""
        address = ""
        let speaking = try? SpeechAccount.load()
        key = speaking.flatMap { $0.provider.rawValue == provider?.rawValue ? $0.key : nil } ?? ""
    }
}
