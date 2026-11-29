import Foundation

/// The answer to a prompt said aloud, followed as the transcript grows:
/// the person's message is the first one after `after`, the entry that was
/// last when it was sent, and the answer is the agent's text after it.
public struct SpokenTurn: Equatable, Sendable {
    /// Whether the person's message reached the chat.
    public var arrived = false
    /// The agent's words so far, its messages a paragraph apart.
    public var answer = ""
    /// What the agent is doing now, while it has said nothing.
    public var doing: String?
    /// The turn ended, or the chat stopped: no more words come.
    public var over = false

    public init(arrived: Bool = false, answer: String = "", doing: String? = nil, over: Bool = false) {
        self.arrived = arrived
        self.answer = answer
        self.doing = doing
        self.over = over
    }

    /// The turn in `transcript` for a prompt sent when `after` was the
    /// last entry, none when the chat was empty.
    public init(in transcript: Transcript, after: EntryId?) {
        let entries = transcript.entries
        let start = after.map { last in entries.firstIndex { $0.id > last } ?? entries.endIndex } ?? entries.startIndex
        guard let prompt = entries[start...].firstIndex(where: { if case .user = $0.kind { true } else { false } }) else {
            over = Self.stopped(transcript.status)
            return
        }
        arrived = true
        var parts: [String] = []
        for entry in entries[(prompt + 1)...] {
            switch entry.kind {
            case let .agent(text):
                parts.append(text)
                doing = nil
            case let .tool(tool):
                doing = tool.title
            case .turn:
                over = true
            case .user:
                // A later prompt starts another turn.
                over = true
            default:
                break
            }
            if over { break }
        }
        answer = parts.joined(separator: "\n\n")
        over = over || Self.stopped(transcript.status)
    }

    private static func stopped(_ status: Status) -> Bool {
        switch status {
        case .failed, .exited: true
        case .starting, .idle, .working: false
        }
    }
}
