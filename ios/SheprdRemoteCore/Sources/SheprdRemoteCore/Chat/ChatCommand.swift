import Foundation

/// What a phone asks of a chat (`POST /api/chat/{pane}/command`):
/// `sheprd_chat_protocol::Command` as serde writes it.
public enum ChatCommand: Encodable, Hashable, Sendable {
    /// `attachments` are ids the daemon gave uploaded pictures, never paths.
    /// `spoken` says the person said it aloud and hears the answer read
    /// aloud; the daemon keeps only that from the origin the phone sends.
    case prompt(text: String, attachments: [String] = [], spoken: Bool = false)
    /// Ends the running turn and declines its questions; the queue is held
    /// until a prompt in it is sent now or withdrawn.
    case cancel
    case answer(permission: PermissionId, option: String)
    /// Option labels, or the person's own words, for a permission that
    /// carries an `AskedQuestion`.
    case answerQuestion(permission: PermissionId, answers: [String])
    case setMode(String)
    case setOption(id: String, value: OptionValue)
    case unqueue(UUID)
    /// Sends a queued or held prompt ahead of the others: into the running
    /// turn when the agent steers, else in place of it.
    case sendNow(UUID)
    case setAutoAccept(Bool)
    /// Ends one running sub-agent, shell, or monitor the agent marked
    /// stoppable, leaving the turn and everything else running.
    case stopActivity(callId: String)
    /// Hands the chat to another agent its `Harnesses` offers, by name,
    /// keeping the conversation; refused while a turn runs.
    case setAgent(String)

    public enum OptionValue: Hashable, Sendable {
        case choice(String)
        case toggle(Bool)
    }

    enum CodingKeys: String, CodingKey { case command, text, attachments, option, permission, id, value, on, answers, agent, origin
        case callId = "call_id"
    }
    enum ValueKeys: String, CodingKey { case type, id, value }
    enum AttachmentKeys: String, CodingKey { case path }
    enum OriginKeys: String, CodingKey { case device, via, spoken }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .prompt(text, attachments, spoken):
            try c.encode("prompt", forKey: .command)
            try c.encode(text, forKey: .text)
            var list = c.nestedUnkeyedContainer(forKey: .attachments)
            for id in attachments {
                var item = list.nestedContainer(keyedBy: AttachmentKeys.self)
                try item.encode(id, forKey: .path)
            }
            if spoken {
                // The daemon sets the device and connection itself.
                var origin = c.nestedContainer(keyedBy: OriginKeys.self, forKey: .origin)
                try origin.encode("phone_app", forKey: .device)
                try origin.encode("other", forKey: .via)
                try origin.encode(true, forKey: .spoken)
            }
        case .cancel:
            try c.encode("cancel", forKey: .command)
        case let .answer(permission, option):
            try c.encode("answer", forKey: .command)
            try c.encode(option, forKey: .option)
            try c.encode(permission, forKey: .permission)
        case let .answerQuestion(permission, answers):
            try c.encode("answer_question", forKey: .command)
            try c.encode(answers, forKey: .answers)
            try c.encode(permission, forKey: .permission)
        case let .setMode(id):
            try c.encode("set_mode", forKey: .command)
            try c.encode(id, forKey: .id)
        case let .setOption(id, value):
            try c.encode("set_option", forKey: .command)
            try c.encode(id, forKey: .id)
            var nested = c.nestedContainer(keyedBy: ValueKeys.self, forKey: .value)
            switch value {
            case let .choice(choice):
                try nested.encode("choice", forKey: .type)
                try nested.encode(choice, forKey: .id)
            case let .toggle(on):
                try nested.encode("toggle", forKey: .type)
                try nested.encode(on, forKey: .value)
            }
        case let .unqueue(id):
            try c.encode("unqueue", forKey: .command)
            try c.encode(id, forKey: .id)
        case let .sendNow(id):
            try c.encode("send_now", forKey: .command)
            try c.encode(id, forKey: .id)
        case let .setAutoAccept(on):
            try c.encode("set_auto_accept", forKey: .command)
            try c.encode(on, forKey: .on)
        case let .stopActivity(callId):
            try c.encode("stop_activity", forKey: .command)
            try c.encode(callId, forKey: .callId)
        case let .setAgent(agent):
            try c.encode("set_agent", forKey: .command)
            try c.encode(agent, forKey: .agent)
        }
    }
}
