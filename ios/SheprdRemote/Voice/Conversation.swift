import Foundation
import Observation
import SheprdRemoteCore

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

    /// How long a pause in speech ends the message.
    static let pause = Duration.milliseconds(1300)

    private(set) var phase = Phase.starting
    /// What the person is saying, while listening.
    private(set) var heard = ""
    /// What the agent does while it has said nothing yet.
    private(set) var doing: String?
    let listener = VoiceListener()
    let reply = SpokenReply()
    let started = Date()

    private let send: @MainActor (String) async -> String?
    private var waitForPause: Task<Void, Never>?
    /// The last entry when the prompt went, which the answer follows.
    private var sentAfter: EntryId??
    private var lastEntry: EntryId?
    private var answering = false
    private var ended = false

    /// `send` sends a spoken prompt and says what went wrong, if anything.
    init(send: @escaping @MainActor (String) async -> String?) {
        self.send = send
    }

    func listen() async {
        guard !ended else { return }
        waitForPause?.cancel()
        heard = ""
        doing = nil
        phase = .starting
        do {
            try await listener.start(names: [], conversation: true) { [weak self] words in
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
        waitForPause?.cancel()
        guard !words.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        waitForPause = Task { [weak self] in
            try? await Task.sleep(for: Self.pause)
            guard !Task.isCancelled else { return }
            await self?.submit()
        }
    }

    /// Sends what was heard now, without waiting for a pause.
    func submit() async {
        guard phase == .listening else { return }
        waitForPause?.cancel()
        phase = .working
        await listener.stop()
        let words = listener.text
        guard !words.isEmpty, !ended else {
            await listen()
            return
        }
        heard = words
        sentAfter = .some(lastEntry)
        answering = false
        if let problem = await send(words) {
            sentAfter = nil
            phase = .failed(problem)
        }
    }

    /// Follows the answer in the chat's transcript as it changes.
    func update(_ transcript: Transcript) {
        lastEntry = transcript.entries.last?.id
        guard case let .some(after) = sentAfter else { return }
        let turn = SpokenTurn(in: transcript, after: after)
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
            sentAfter = nil
            reply.finish(turn.answer)
        } else {
            reply.feed(turn.answer)
        }
        if reply.speaking && phase == .working { phase = .speaking }
    }

    /// Stops the answer being read and listens at once.
    func interrupt() async {
        sentAfter = nil
        reply.stop()
        await listen()
    }

    func toggleMute() async {
        if phase == .muted {
            await listen()
        } else if phase == .listening || phase == .starting {
            waitForPause?.cancel()
            await listener.stop()
            phase = .muted
        }
    }

    func end() async {
        ended = true
        waitForPause?.cancel()
        sentAfter = nil
        reply.stop()
        await listener.stop()
    }
}
