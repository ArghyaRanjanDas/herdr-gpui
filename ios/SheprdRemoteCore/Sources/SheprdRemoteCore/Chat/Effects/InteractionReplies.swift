import Foundation

/// The person's replies to agent messages that hold an interaction block,
/// so a card such as a `:::modal` with choices can show it was answered
/// after the chat reloads or the row scrolls back into view.
public enum InteractionReplies {
    /// Maps each agent entry with an interaction block to the text of the
    /// first user message after it. Agent entries nobody replied to yet are
    /// absent.
    public static func replies(in entries: [Entry]) -> [EntryId: String] {
        var replies: [EntryId: String] = [:]
        var nextUser: String?
        for entry in entries.reversed() {
            switch entry.kind {
            case let .user(text, _):
                nextUser = PastedEnvelope.unwrap(text)
            case let .agent(text):
                if let nextUser, text.contains(":::") {
                    replies[entry.id] = nextUser
                }
            default:
                break
            }
        }
        return replies
    }

    /// The choice a reply picked, if it is one of `choices`, ignoring
    /// surrounding whitespace and case.
    public static func chosen(_ reply: String, among choices: [String]) -> String? {
        let picked = reply.trimmingCharacters(in: .whitespacesAndNewlines)
        return choices.first { $0.trimmingCharacters(in: .whitespacesAndNewlines).caseInsensitiveCompare(picked) == .orderedSame }
    }
}
