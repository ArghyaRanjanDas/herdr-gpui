import AVFoundation
import Observation
import os
import SheprdVoice
import Speech

/// The microphone for spoken commands, transcribed on the phone. Unlike
/// `Dictation` it uses `DictationTranscriber`, the module that takes
/// contextual strings, so the transcriber is told the fleet's names: left
/// alone it hears "sheprd" as "shepherd".
@MainActor
@Observable
final class VoiceListener {
    /// How many recent levels the wave shows.
    static let bars = 14

    private(set) var levels = [Float](repeating: 0, count: VoiceListener.bars)
    private var settled = ""
    private var guess = ""
    private var analyzer: SpeechAnalyzer?
    private var feed: AudioFeed?
    private var reader: Task<Void, Never>?
    /// Which `start` is current; `stop` moves it on.
    private var attempt = 0
    /// What the microphone heard since `start`, when asked to keep it.
    private var recording: Recording?

    var text: String { (settled + guess).trimmingCharacters(in: .whitespaces) }

    /// Listens for `names` until `stop`, calling `heard` as the words come.
    /// `conversation` listens in the phone's language, for whole sentences,
    /// rather than for commands; `record` keeps the audio for `recorded`.
    func start(names: [String], conversation: Bool = false, record: Bool = false,
               heard: @escaping @MainActor (String) -> Void) async throws {
        attempt += 1
        let mine = attempt
        settled = ""
        guess = ""
        recording = nil
        guard await AVAudioApplication.requestRecordPermission() else { throw VoiceError.noMicrophone }
        let wanted = conversation || Locale.current.language.languageCode == .english || VoiceSettings.phoneLanguage
            ? Locale.current : Locale(identifier: "en-US")
        guard let locale = await DictationTranscriber.supportedLocale(equivalentTo: wanted) else { throw VoiceError.noLanguage }
        let transcriber = DictationTranscriber(
            locale: locale, preset: conversation ? .progressiveLongDictation : .progressiveShortDictation)
        if let install = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
            try await install.downloadAndInstall()
        }
        guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber]) else {
            throw DictationError.noFormat
        }
        guard mine == attempt else { return }
        let session = AVAudioSession.sharedInstance()
        Feedback.shared.holdAudio(self)
        // Effect sounds come back if listening fails to start; once it
        // runs, `finish` lets go.
        var listening = false
        defer { if !listening { Feedback.shared.releaseAudio(self) } }
        // AirPods and car kits are the point of talking without looking.
        try session.setCategory(.record, mode: .measurement, options: [.duckOthers, .allowBluetoothHFP])
        try session.setActive(true, options: .notifyOthersOnDeactivation)
        let (input, feeding) = AsyncStream.makeStream(of: AnalyzerInput.self)
        let analyzer = SpeechAnalyzer(modules: [transcriber])
        let context = AnalysisContext()
        context.contextualStrings[.general] = names
        try await analyzer.setContext(context)
        reader = Task { [weak self] in
            do {
                for try await result in transcriber.results {
                    guard let self else { return }
                    let words = String(result.text.characters)
                    if result.isFinal {
                        settled += words
                        guess = ""
                    } else {
                        guess = words
                    }
                    heard(text)
                }
            } catch {}
        }
        try await analyzer.start(inputSequence: input)
        self.analyzer = analyzer
        guard mine == attempt else {
            feeding.finish()
            await finish()
            return
        }
        let recording = record ? Recording(rate: Int(format.sampleRate)) : nil
        self.recording = recording
        let level: @Sendable (Float) -> Void = { [weak self] level in
            Task { @MainActor in self?.push(level) }
        }
        var recorded: (@Sendable (AVAudioPCMBuffer) -> Void)?
        if let recording { recorded = { buffer in recording.add(buffer) } }
        let feed = AudioFeed(format: format, into: feeding, level: level, recorded: recorded)
        try feed.start()
        self.feed = feed
        listening = true
    }

    /// What the microphone heard while recording, once stopped.
    var recorded: WAV? { recording?.wav }

    /// Stops listening and waits for the last words to settle.
    func stop() async {
        attempt += 1
        await finish()
    }

    private func push(_ level: Float) {
        levels.removeFirst()
        levels.append(level)
    }

    private func finish() async {
        feed?.stop()
        feed = nil
        if let analyzer { try? await analyzer.finalizeAndFinishThroughEndOfInput() }
        analyzer = nil
        await reader?.value
        reader = nil
        settled += guess
        guess = ""
        levels = [Float](repeating: 0, count: Self.bars)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        Feedback.shared.releaseAudio(self)
    }
}

/// Audio kept for a cloud transcription, as 16-bit samples: at most two
/// minutes, the rest dropped. Filled on the audio thread.
final class Recording: Sendable {
    let rate: Int
    private let samples = OSAllocatedUnfairLock(initialState: Data())
    private var limit: Int { rate * 2 * 120 }

    init(rate: Int) {
        self.rate = rate
    }

    func add(_ buffer: AVAudioPCMBuffer) {
        let count = Int(buffer.frameLength)
        var chunk = Data(capacity: count * 2)
        if let ints = buffer.int16ChannelData?[0] {
            chunk.append(UnsafeBufferPointer(start: ints, count: count))
        } else if let floats = buffer.floatChannelData?[0] {
            for index in 0..<count {
                let value = Int16(max(-1, min(1, floats[index])) * Float(Int16.max)).littleEndian
                withUnsafeBytes(of: value) { chunk.append(contentsOf: $0) }
            }
        }
        let limit = limit
        let taken = chunk
        samples.withLock { data in
            if data.count < limit { data.append(taken.prefix(limit - data.count)) }
        }
    }

    var wav: WAV? {
        let data = samples.withLock { $0 }
        return data.isEmpty ? nil : WAV(rate: rate, samples: data)
    }
}

enum VoiceError: Error, LocalizedError {
    case noLanguage
    case noMicrophone

    var errorDescription: String? {
        switch self {
        case .noLanguage: "Voice commands are not available on this phone yet."
        case .noMicrophone: "Allow the microphone in Settings to talk to Sheprd."
        }
    }
}
