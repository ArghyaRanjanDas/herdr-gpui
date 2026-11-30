import Foundation

/// Whether an interaction card has a delivered reply in the transcript or a
/// reply waiting in the chat's queue.
public enum InteractionReply: Equatable, Sendable {
    case answered(String)
    case queued(id: UUID, text: String)

    /// The reply text, whether delivered or still queued.
    public var text: String {
        switch self {
        case let .answered(text), let .queued(_, text): text
        }
    }

    public var isAnswered: Bool {
        if case .answered = self { true } else { false }
    }

    public var isQueued: Bool {
        if case .queued = self { true } else { false }
    }
}

/// Local reply state for a single-reply interaction card (`:::modal`,
/// `:::diff`, `:::countdown`) before the transcript echoes a reply or while
/// a queued reply is waiting in the chat queue.
public struct InteractionCardState: Equatable, Sendable {
    /// Choice tapped locally before the transcript reflects it.
    public private(set) var picked: String?
    /// Transient confirmation text shown after a direct send succeeds.
    public private(set) var feedback: String?

    public init(picked: String? = nil, feedback: String? = nil) {
        self.picked = picked
        self.feedback = feedback
    }

    /// Records a successful send from this card. If the transcript already
    /// queued the reply (or changed while the send was in flight), the
    /// transcript owns the state so withdrawing a queued reply re-enables the
    /// card cleanly.
    public mutating func recordSend(
        choice: String,
        confirmation: String,
        currentReply: InteractionReply?,
        replyChangedWhileSending: Bool = false
    ) {
        if replyChangedWhileSending {
            picked = nil
            feedback = currentReply?.isAnswered == true ? confirmation : nil
            return
        }
        switch currentReply {
        case nil:
            picked = choice
            feedback = confirmation
        case .answered:
            picked = nil
            feedback = confirmation
        case .queued:
            picked = nil
            feedback = nil
        }
    }

    /// Reconciles local state whenever the transcript's reply for this card
    /// changes (delivered, queued, or withdrawn from the queue).
    public mutating func sync(from previous: InteractionReply?, to current: InteractionReply?) {
        if current != nil || previous?.isQueued == true {
            picked = nil
        }
        if current?.isQueued == true || previous?.isQueued == true {
            feedback = nil
        }
    }

    /// Whether the card has a confirmed reply in the transcript or an
    /// in-flight local pick waiting for the transcript echo.
    public func isAnswered(reply: InteractionReply?) -> Bool {
        reply?.isAnswered == true || picked != nil
    }

    /// Whether the card's reply is currently waiting in the chat's queue.
    public func isQueued(reply: InteractionReply?) -> Bool {
        reply?.isQueued == true
    }

    /// Whether single-reply controls should be muted and disabled.
    public func isLocked(reply: InteractionReply?) -> Bool {
        isAnswered(reply: reply) || isQueued(reply: reply)
    }

    /// The selected modal choice, from the local pick or the transcript reply.
    public func chosen(among choices: [String], reply: InteractionReply?) -> String? {
        picked ?? reply.flatMap { InteractionReplies.chosen($0.text, among: choices) }
    }
}

/// The person's replies to agent messages that hold an interaction block,
/// so a card such as a `:::modal` with choices can show it was answered
/// after the chat reloads or the row scrolls back into view.
public enum InteractionReplies {
    /// Maps each agent entry with an interaction block to the text of the
    /// first user message after it. Agent entries nobody replied to yet are
    /// absent.
    public static func replies(in entries: [Entry]) -> [EntryId: String] {
        var replies: [EntryId: String] = [:]
        var nextUserRaw: String?
        var nextUserUnwrapped: String?
        for entry in entries.reversed() {
            switch entry.kind {
            case let .user(text, _):
                nextUserRaw = text
                nextUserUnwrapped = nil
            case let .agent(text):
                if let raw = nextUserRaw, text.contains(":::"), AgentMessage.parse(text).hasInteraction {
                    let unwrapped = nextUserUnwrapped ?? PastedEnvelope.unwrap(raw)
                    nextUserUnwrapped = unwrapped
                    replies[entry.id] = unwrapped
                }
            default:
                break
            }
        }
        return replies
    }

    /// The first queued prompt that will be delivered automatically, ignoring
    /// prompts held back after an earlier turn was stopped.
    public static func nextQueuedReply(in queued: [Queued]) -> InteractionReply? {
        queued.first(where: { !$0.held }).map {
            .queued(id: $0.id, text: PastedEnvelope.unwrap($0.text))
        }
    }

    /// Maps each interaction entry to either its delivered `.answered` reply
    /// from `entries`, or the first non-held `.queued` prompt waiting to follow
    /// it.
    public static func states(in entries: [Entry], queued: [Queued] = []) -> [EntryId: InteractionReply] {
        var result: [EntryId: InteractionReply] = [:]
        let queuedReply = nextQueuedReply(in: queued)
        var nextUserRaw: String?
        var nextUserUnwrapped: String?
        for entry in entries.reversed() {
            switch entry.kind {
            case let .user(text, _):
                nextUserRaw = text
                nextUserUnwrapped = nil
            case let .agent(text):
                guard text.contains(":::"), AgentMessage.parse(text).hasInteraction else { continue }
                if let raw = nextUserRaw {
                    let unwrapped = nextUserUnwrapped ?? PastedEnvelope.unwrap(raw)
                    nextUserUnwrapped = unwrapped
                    result[entry.id] = .answered(unwrapped)
                } else if let queuedReply {
                    result[entry.id] = queuedReply
                }
            default:
                break
            }
        }
        return result
    }

    /// The choice a reply picked, if it is one of `choices`, ignoring
    /// surrounding whitespace and case.
    public static func chosen(_ reply: String, among choices: [String]) -> String? {
        let picked = reply.trimmingCharacters(in: .whitespacesAndNewlines)
        return choices.first { $0.trimmingCharacters(in: .whitespacesAndNewlines).caseInsensitiveCompare(picked) == .orderedSame }
    }
}
