import AVFoundation
import Observation
import SheprdVoice

/// Reads an agent's answer aloud while it is still arriving: each piece
/// `SpeechChunks` cuts goes to the speaking voice as soon as it is
/// complete, and the next piece downloads while this one plays, so speech
/// starts with the first sentence and runs on without gaps. Without a
/// voice account the phone's own voice reads the pieces, queued as they come.
@MainActor
@Observable
final class SpokenReply: NSObject, AVSpeechSynthesizerDelegate {
    /// The piece being read now.
    private(set) var saying: String?
    /// Everything read so far, for the caption.
    private(set) var said = ""
    private(set) var problem: String?

    /// True from the first piece until the last is read.
    var speaking: Bool { saying != nil || !waiting.isEmpty || playing != nil || !utterances.isEmpty }

    private struct Piece {
        var text: String
        var audio: AsyncThrowingStream<Data, Error>?
    }

    /// How many pieces download ahead of the one playing.
    private static let ahead = 2

    private var chunks = SpeechChunks()
    private var waiting: [Piece] = []
    private var playing: Task<Void, Never>?
    private var complete = false
    private var account: SpeechAccount?
    private var http: URLSession?
    private let synth = AVSpeechSynthesizer()
    /// The phone voice's utterances still queued or speaking.
    private var utterances: Set<ObjectIdentifier> = []
    private var ownsAudio = false
    private var finished: (@MainActor () -> Void)?

    override init() {
        super.init()
        synth.delegate = self
    }

    /// Starts a new answer, read with `account`'s voice, else the phone's;
    /// `finished` runs once its last piece has been read.
    func begin(account: SpeechAccount?, finished: @escaping @MainActor () -> Void) {
        stop()
        self.account = account
        self.finished = finished
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 30
        config.timeoutIntervalForResource = 300
        http = URLSession(configuration: config, delegate: SpeechHTTP(), delegateQueue: nil)
    }

    /// The answer so far.
    func feed(_ answer: String) {
        guard finished != nil else { return }
        add(chunks.next(in: answer))
    }

    /// The whole answer: what is left of it is read too.
    func finish(_ answer: String) {
        guard finished != nil else { return }
        add(chunks.finish(answer))
        complete = true
        endIfDone()
    }

    /// Stops reading at once and forgets the answer.
    func stop() {
        finished = nil
        complete = false
        chunks = SpeechChunks()
        playing?.cancel()
        playing = nil
        waiting.removeAll()
        http?.invalidateAndCancel()
        http = nil
        utterances.removeAll()
        synth.stopSpeaking(at: .immediate)
        saying = nil
        said = ""
        releaseAudio()
    }

    private func add(_ pieces: [String]) {
        guard !pieces.isEmpty else { return }
        if account == nil {
            for text in pieces { speakWithPhone(text) }
            return
        }
        waiting += pieces.map { Piece(text: $0) }
        prefetch()
        if playing == nil { playNext() }
    }

    private func prefetch() {
        guard let account, let http else { return }
        for index in waiting.indices.prefix(Self.ahead) where waiting[index].audio == nil {
            do {
                let request = try account.speechRequest(waiting[index].text, fast: true)
                waiting[index].audio = StreamingSpeech.fetch(request, session: http)
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    private func playNext() {
        guard !waiting.isEmpty else {
            saying = nil
            endIfDone()
            return
        }
        let piece = waiting.removeFirst()
        prefetch()
        saying = piece.text
        playing = Task { [weak self] in
            guard let self else { return }
            if let audio = piece.audio {
                let player = StreamingSpeech { [weak self] in try self?.holdAudio() }
                do {
                    try await withTaskCancellationHandler {
                        try await player.play(audio)
                    } onCancel: {
                        Task { @MainActor in player.stop() }
                    }
                } catch is CancellationError {
                    return
                } catch {
                    guard !Task.isCancelled else { return }
                    // The provider failed: the phone's voice says the rest.
                    problem = error.localizedDescription
                    account = nil
                    let rest = [piece.text] + waiting.map(\.text)
                    waiting.removeAll()
                    playing = nil
                    saying = nil
                    for text in rest { speakWithPhone(text) }
                    return
                }
            }
            guard !Task.isCancelled else { return }
            said += (said.isEmpty ? "" : " ") + piece.text
            playing = nil
            playNext()
        }
    }

    private func speakWithPhone(_ text: String) {
        do { try holdAudio() } catch { problem = error.localizedDescription }
        let utterance = AVSpeechUtterance(string: text)
        utterances.insert(ObjectIdentifier(utterance))
        synth.speak(utterance)
    }

    private func endIfDone() {
        guard complete, waiting.isEmpty, playing == nil, utterances.isEmpty else { return }
        let done = finished
        finished = nil
        saying = nil
        releaseAudio()
        done?()
    }

    private func holdAudio() throws {
        guard !ownsAudio else { return }
        Feedback.shared.holdAudio(self)
        ownsAudio = true
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playback, mode: .spokenAudio, options: .duckOthers)
        try session.setActive(true)
    }

    private func releaseAudio() {
        guard ownsAudio else { return }
        ownsAudio = false
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        Feedback.shared.releaseAudio(self)
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didStart utterance: AVSpeechUtterance) {
        let id = ObjectIdentifier(utterance)
        let text = utterance.speechString
        Task { @MainActor in if self.utterances.contains(id) { self.saying = text } }
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        let id = ObjectIdentifier(utterance)
        let text = utterance.speechString
        Task { @MainActor in self.phoneSaid(id, text) }
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) {
        let id = ObjectIdentifier(utterance)
        Task { @MainActor in self.phoneSaid(id, nil) }
    }

    private func phoneSaid(_ id: ObjectIdentifier, _ text: String?) {
        guard utterances.remove(id) != nil else { return }
        if let text { said += (said.isEmpty ? "" : " ") + text }
        if utterances.isEmpty { saying = nil }
        endIfDone()
    }
}
