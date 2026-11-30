import AppIntents
import SheprdRemoteCore

/// Answers a chat's question from its Live Activity without opening the
/// app. iOS runs a `LiveActivityIntent` in the app's process, which signs
/// in to the computer with this phone's device key and sends the answer;
/// the widget extension only needs the type to draw the button.
struct AnswerIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Answer a Question"
    static let isDiscoverable = false

    /// The computer's CA fingerprint, as the activity carries it.
    @Parameter(title: "Computer") var computer: String
    @Parameter(title: "Chat") var pane: String
    @Parameter(title: "Question") var permission: Int
    @Parameter(title: "Answer") var option: String
    /// The answer's name and kind as the button showed them, which must
    /// match the chat's.
    @Parameter(title: "Answer name") var optionName: String
    @Parameter(title: "Answer kind") var optionKind: String
    /// The question as the activity showed it, which must still be waiting
    /// on that chat (`ActivityAnswer`).
    @Parameter(title: "Question text") var question: String
    /// When the question's turn began, in seconds since 1970: a chat that
    /// restarts numbers its questions from zero again.
    @Parameter(title: "Turn") var turn: Int

    init() {}

    init(computer: String, pane: String, permission: PermissionId, option: ChatActivityState.Option, question: String, turn: Date) {
        self.computer = computer
        self.pane = pane
        self.permission = Int(clamping: permission.value)
        self.option = option.id
        self.optionName = option.name
        self.optionKind = option.kind.rawValue
        self.question = question
        self.turn = AnsweredQuestion.turn(turn)
    }

    func perform() async throws -> some IntentResult {
        #if !WIDGET_EXTENSION
        let permission = PermissionId(UInt64(max(0, permission)))
        let outcome: AnsweredQuestion.Outcome?
        var failure: Error?
        do {
            try await BackgroundCommands.answerFromActivity(
                computer: computer,
                pane: pane,
                permission: permission,
                option: ChatActivityState.Option(id: option, name: optionName, kind: PermissionKind(rawValue: optionKind) ?? .other),
                question: question
            )
            outcome = .answered
        } catch BackgroundCommands.Failure.notWaiting {
            // Answered already, or an activity another computer started
            // naming this chat: either way, leave the card to the
            // computer's own pushes, so no card can hide a real question.
            outcome = nil
            failure = BackgroundCommands.Failure.notWaiting
        } catch {
            outcome = .failed(error.localizedDescription)
            failure = error
        }
        // The activity shows the outcome at once (`AnsweredQuestions`),
        // rather than when the computer's next push arrives.
        if let outcome, let store = LiveActivityStyleSetting.store {
            let answer = AnsweredQuestion(computer: computer, pane: pane, permission: permission, question: question, turn: turn, outcome: outcome, at: .now)
            AnsweredQuestions.record(answer, in: store)
            await ActivityTokens.redraw()
        }
        if let failure { throw failure }
        #endif
        return .result()
    }
}
