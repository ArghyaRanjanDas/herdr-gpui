import AppIntents
import SheprdRemoteCore
import SwiftUI

/// A Live Activity's answers: up to three of the waiting question's
/// options as buttons that answer without opening the app. "Always"
/// answers stay in the app, where they can ask for Face ID first.
struct AnswerButtons: View {
    let facts: ChatActivityFacts
    let state: ChatActivityState

    var body: some View {
        if state.phase == .question, let permission = state.permission, let question = state.question, !answers.isEmpty {
            if let failure {
                Text("Could not answer: \(failure)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
            HStack(spacing: 8) {
                ForEach(answers, id: \.id) { option in
                    Button(intent: AnswerIntent(computer: facts.computerId, pane: facts.pane, permission: permission, option: option, question: question, turn: state.startedAt)) {
                        Text(option.name)
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(option.kind.allows ? Palette.question : Color.white.opacity(0.2))
                    .foregroundStyle(option.kind.allows ? Color.black : Color.white)
                }
            }
        }
    }

    /// Why this phone's last answer to the question did not go, if it
    /// did not.
    private var failure: String? {
        guard let store = LiveActivityStyleSetting.store,
              case let .failed(reason)? = AnsweredQuestions.outcome(for: facts, state, in: AnsweredQuestions.load(from: store, now: .now))
        else { return nil }
        return reason
    }

    private var answers: [ChatActivityState.Option] {
        Array(state.options.filter { $0.kind != .allowAlways && $0.kind != .rejectAlways }.prefix(3))
    }
}
