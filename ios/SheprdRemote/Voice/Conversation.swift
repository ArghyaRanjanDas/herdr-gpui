import Foundation
import Observation
import SheprdRemoteCore
import SheprdVoice

/// Talking with a chat's agent: listen until the person pauses, send what
/// they said as a spoken prompt, read the answer aloud as it streams in,
/// then listen again. The chat keeps every word as text.
@MainActor
@Observable
final class Conversation {
    enum Phase: Equatable {
        case starting
        case listening
        /// The prompt is on its way, or the agent works and has said nothing.
        case working
        case speaking
        /// The microphone is off until the person turns it back on.
        case muted
        case failed(String)
    }

    /// A pause this long in speech ends the message.
    private let pause = SpeechPause(wait: .milliseconds(1300))

    private(set) var phase = Phase.starting
    /// What the person is saying, while listening.
    private(set) var heard = ""
    /// What the agent does while it has said nothing yet.
    private(set) var doing: String?
    /// Why the provider's words were not used, the phone's going instead.
    private(set) var notice: String?
    /// The cloud service that writes down what was said, if one was chosen.
    private let transcription = try? TranscriptionAccount.load()
    let listener = VoiceListener()
    let reply = SpokenReply()
    let started = Date()

    private let send: @MainActor (String) async -> String?
    /// The answer to the prompt sent, followed in the transcript.
    private var turn: SpokenTurn?
    private var lastEntry: EntryId?
    private var answering = false
    private var ended = false

    /// `send` sends a spoken prompt and says what went wrong, if anything.
    init(send: @escaping @MainActor (String) async -> String?) {
        self.send = send
    }

    func listen() async {
        guard !ended else { return }
        pause.cancel()
        heard = ""
        doing = nil
        phase = .starting
        do {
            try await listener.start(names: [], conversation: true, record: transcription != nil) { [weak self] words in
                self?.hear(words)
            }
            if phase == .starting { phase = .listening }
        } catch {
            phase = .failed(error.localizedDescription)
        }
    }

    private func hear(_ words: String) {
        guard phase == .listening || phase == .starting else { return }
        phase = .listening
        heard = words
        guard !words.trimmingCharacters(in: .whitespaces).isEmpty else {
            pause.cancel()
            return
        }
        pause.restart { [weak self] in await self?.submit() }
    }

    /// Sends what was heard now, without waiting for a pause.
    func submit() async {
        guard phase == .listening else { return }
        pause.cancel()
        phase = .working
        await listener.stop()
        var words = listener.text
        guard !words.isEmpty, !ended else {
            await listen()
            return
        }
        notice = nil
        if let transcription, let audio = listener.recorded {
            // The phone's words show while the provider's are on their way.
            heard = words
            do {
                let better = try await transcription.transcribe(audio)
                if !better.isEmpty { words = better }
            } catch {
                notice = "\(transcription.provider.name) could not transcribe, so the phone's words were sent. \(error.localizedDescription)"
            }
            guard !ended else { return }
        }
        heard = words
        turn = SpokenTurn(after: lastEntry)
        answering = false
        if let problem = await send(words) {
            turn = nil
            phase = .failed(problem)
        }
    }

    /// Follows the answer in the chat's transcript as it changes.
    func update(_ transcript: Transcript) {
        lastEntry = transcript.entries.last?.id
        guard var turn else { return }
        turn.update(transcript)
        self.turn = turn
        guard turn.arrived || turn.over else { return }
        if !answering {
            answering = true
            reply.begin(account: try? SpeechAccount.load()) { [weak self] in
                guard let self, !self.ended else { return }
                Task { await self.listen() }
            }
        }
        doing = turn.answer.isEmpty ? turn.doing : nil
        if turn.over {
            self.turn = nil
            reply.finish(turn.answer)
        } else {
            reply.feed(turn.answer)
        }
        if reply.speaking && phase == .working { phase = .speaking }
    }

    /// Stops the answer being read and listens at once.
    func interrupt() async {
        turn = nil
        reply.stop()
        await listen()
    }

    func toggleMute() async {
        if phase == .muted {
            await listen()
        } else if phase == .listening || phase == .starting {
            pause.cancel()
            await listener.stop()
            phase = .muted
        }
    }

    func end() async {
        ended = true
        pause.cancel()
        turn = nil
        reply.stop()
        await listener.stop()
    }
}
