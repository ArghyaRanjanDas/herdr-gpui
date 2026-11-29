import Foundation

/// The answer to a prompt said aloud, followed as the transcript changes:
/// the person's message is the first one after `after`, the entry that
/// was last when it was sent, and the answer is the agent's text after it.
/// What it has seen stays, as a long turn may push the prompt and early
/// answer out of the transcript's kept entries before the turn ends.
public struct SpokenTurn: Equatable, Sendable {
    /// The entry that was last when the prompt went; none in an empty chat.
    public let after: EntryId?
    /// The person's message, once it reached the chat.
    public private(set) var prompt: EntryId?
    /// The agent's messages by id, kept when the transcript drops them.
    private var said: [EntryId: String] = [:]
    /// What the agent is doing now, while it has said nothing.
    public private(set) var doing: String?
    /// The turn ended, or the chat stopped: no more words come.
    public private(set) var over = false
    /// Whether the chat was seen working after the prompt arrived, so an
    /// idle chat then means the turn ended even when its end was dropped.
    private var worked = false

    public init(after: EntryId?) {
        self.after = after
    }

    public var arrived: Bool { prompt != nil }

    /// The agent's words so far, its messages a paragraph apart.
    public var answer: String {
        said.keys.sorted().compactMap { said[$0] }.joined(separator: "\n\n")
    }

    /// Takes in the transcript as it is now.
    public mutating func update(_ transcript: Transcript) {
        guard !over else { return }
        let entries = transcript.entries
        if prompt == nil {
            prompt = entries.first { entry in
                guard case .user = entry.kind else { return false }
                return after.map { entry.id > $0 } ?? true
            }?.id
        }
        guard let prompt else {
            over = Self.stopped(transcript.status)
            return
        }
        for entry in entries where entry.id > prompt {
            switch entry.kind {
            case let .agent(text):
                said[entry.id] = text
                doing = nil
            case let .tool(tool):
                doing = tool.title
            case .turn, .user:
                // The turn ended, or a later prompt started another.
                over = true
            default:
                break
            }
            if over { break }
        }
        switch transcript.status {
        case .working: worked = true
        case .idle: over = over || worked
        case .starting: break
        case .failed, .exited: over = true
        }
    }

    private static func stopped(_ status: Status) -> Bool {
        switch status {
        case .failed, .exited: true
        case .starting, .idle, .working: false
        }
    }
}
