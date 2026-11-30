import Foundation

/// What became of the answers this phone sent from a Live Activity's
/// buttons. ActivityKit redraws an activity only when it is updated, and
/// iOS may hold back the computer's next push for minutes, so without
/// these the lock screen keeps asking a question already answered, or
/// says nothing when an answer failed. The app records each outcome in
/// the app group, and the widget draws the activity through it.
public struct AnsweredQuestion: Codable, Hashable, Sendable {
    public enum Outcome: Codable, Hashable, Sendable {
        /// The chat took the answer.
        case answered
        /// The answer did not go, for this reason.
        case failed(String)
    }

    /// The computer's CA fingerprint, as `ChatActivityFacts.computerId`.
    public var computer: String
    public var pane: String
    public var permission: PermissionId
    /// The question as the activity showed it: another computer's activity
    /// naming the same chat and permission shows a different one.
    public var question: String
    /// The question's turn start (`turn(_:)`): a chat that restarts
    /// numbers its questions from zero again.
    public var turn: Int
    public var outcome: Outcome
    public var at: Date

    public init(computer: String, pane: String, permission: PermissionId, question: String, turn: Int, outcome: Outcome, at: Date) {
        self.computer = computer
        self.pane = pane
        self.permission = permission
        self.question = question
        self.turn = turn
        self.outcome = outcome
        self.at = at
    }

    /// `ChatActivityState.startedAt` in whole seconds, as the daemon sends it.
    public static func turn(_ startedAt: Date) -> Int {
        Int(startedAt.timeIntervalSince1970.rounded())
    }

    func names(_ facts: ChatActivityFacts, _ state: ChatActivityState) -> Bool {
        guard let permission = state.permission, let question = state.question else { return false }
        return computer == facts.computerId && pane == facts.pane && self.permission == permission
            && self.question == question && turn == Self.turn(state.startedAt)
    }

    func sameQuestion(as other: AnsweredQuestion) -> Bool {
        computer == other.computer && pane == other.pane && permission == other.permission
            && question == other.question && turn == other.turn
    }
}

public enum AnsweredQuestions {
    static let key = "liveActivityAnswers"
    /// Long enough for the computer's own update to arrive.
    static let keep: TimeInterval = 15 * 60
    static let limit = 32

    /// Only the app writes; answers finishing together take turns, so one
    /// cannot write over the other.
    private static let writing = NSLock()

    /// Records `answer`, replacing any earlier outcome for its question.
    public static func record(_ answer: AnsweredQuestion, in defaults: UserDefaults) {
        writing.withLock {
            var answers = load(from: defaults, now: answer.at).filter { !$0.sameQuestion(as: answer) }
            answers.append(answer)
            let kept = Array(answers.suffix(limit))
            if let data = try? JSONEncoder().encode(kept) {
                defaults.set(data, forKey: key)
            }
        }
    }

    /// The outcomes recorded in the last `keep`.
    public static func load(from defaults: UserDefaults, now: Date) -> [AnsweredQuestion] {
        guard let data = defaults.data(forKey: key),
              let answers = try? JSONDecoder().decode([AnsweredQuestion].self, from: data)
        else { return [] }
        return answers.filter { now.timeIntervalSince($0.at) < keep && $0.at <= now.addingTimeInterval(60) }
    }

    /// The latest outcome for the question `state` asks in `facts`' chat.
    public static func outcome(
        for facts: ChatActivityFacts,
        _ state: ChatActivityState,
        in answers: [AnsweredQuestion]
    ) -> AnsweredQuestion.Outcome? {
        guard state.phase == .question else { return nil }
        return answers.last { $0.names(facts, state) }?.outcome
    }
}

extension ChatActivityState {
    /// This state once its question is answered: working again, with no
    /// question or buttons, until the computer says what comes next.
    public func answered() -> ChatActivityState {
        var state = self
        state.phase = .working
        state.question = nil
        state.permission = nil
        state.options = []
        state.waiting = max(0, waiting - 1)
        state.working = max(working, 1)
        return state
    }
}

extension SealedChatActivity.Opened {
    /// What to draw given the answers this phone sent: a question it
    /// answered shows as working again.
    public func applying(_ answers: [AnsweredQuestion]) -> Self {
        guard case .answered = AnsweredQuestions.outcome(for: facts, state, in: answers) else { return self }
        return Self(facts: facts, state: state.answered())
    }
}
