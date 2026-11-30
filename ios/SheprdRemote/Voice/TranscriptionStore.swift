import Foundation
import SheprdVoice

/// The transcription provider chosen in Settings > Voice, kept in this
/// phone's Keychain only. None: the phone transcribes on the device.
extension TranscriptionAccount {
    private static let item = "transcription-account"

    static func load() throws -> Self? {
        guard let data = try Keychain.read(item, group: nil) else { return nil }
        let account = try JSONDecoder().decode(Self.self, from: data)
        guard account.valid else { throw TranscriptionFailure.invalid }
        return account
    }

    static func save(_ account: Self?) throws {
        guard let account else { return try Keychain.delete(item, group: nil) }
        guard account.valid else { throw TranscriptionFailure.invalid }
        try Keychain.write(JSONEncoder().encode(account), account: item, group: nil)
    }

    /// The language to name to the provider: the phone's.
    var language: String? {
        provider == .google ? Locale.current.identifier(.bcp47) : Locale.current.language.languageCode?.identifier
    }

    /// Transcribes `audio`, giving up after 20 seconds.
    func transcribe(_ audio: WAV) async throws -> String {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 20
        config.timeoutIntervalForResource = 30
        let session = URLSession(configuration: config, delegate: SpeechHTTP(), delegateQueue: nil)
        defer { session.invalidateAndCancel() }
        return try await transcribe(audio, language: language, session: session)
    }
}
