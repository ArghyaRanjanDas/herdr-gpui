import XCTest
@testable import SheprdRemoteCore

/// A question answered from the lock screen stops showing as waiting at
/// once, before the computer's next push arrives.
final class AnsweredQuestionsTests: XCTestCase {
    private let facts = ChatActivityFacts(computer: "studio", computerId: "AB", workspace: "repo", chatTitle: "Fix ci", agent: "Agent", pane: "w1-p3")
    private let now = Date(timeIntervalSince1970: 1_800_000_000)
    private var defaults: UserDefaults!

    override func setUp() {
        defaults = UserDefaults(suiteName: "AnsweredQuestionsTests")
        defaults.removePersistentDomain(forName: "AnsweredQuestionsTests")
    }

    private func asking(_ permission: PermissionId, startedAt: Date? = nil) -> ChatActivityState {
        ChatActivityState(
            phase: .question,
            step: "gh api graphql",
            startedAt: startedAt ?? now,
            question: "gh api graphql",
            waiting: 1,
            permission: permission,
            options: [.init(id: "allow", name: "Allow", kind: .allowOnce)]
        )
    }

    private func record(_ outcome: AnsweredQuestion.Outcome, permission: PermissionId = 7, pane: String = "w1-p3", question: String = "gh api graphql", at: Date? = nil) {
        AnsweredQuestions.record(
            AnsweredQuestion(computer: "AB", pane: pane, permission: permission, question: question, turn: AnsweredQuestion.turn(now), outcome: outcome, at: at ?? now),
            in: defaults
        )
    }

    private func drawn(_ state: ChatActivityState, at: Date? = nil) -> ChatActivityState {
        SealedChatActivity.Opened(facts: facts, state: state)
            .applying(AnsweredQuestions.load(from: defaults, now: at ?? now))
            .state
    }

    func testAnsweredQuestionShowsAsWorking() {
        record(.answered)
        let state = drawn(asking(7))
        XCTAssertEqual(state.phase, .working)
        XCTAssertNil(state.question)
        XCTAssertNil(state.permission)
        XCTAssertTrue(state.options.isEmpty)
        XCTAssertEqual(state.waiting, 0)
    }

    func testANewQuestionStillAsks() {
        record(.answered, permission: 7)
        XCTAssertEqual(drawn(asking(8)), asking(8))
    }

    func testAnotherChatsQuestionStillAsks() {
        record(.answered, pane: "w1-p4")
        XCTAssertEqual(drawn(asking(7)), asking(7))
    }

    /// Another computer's activity can name this chat and permission, but
    /// not show its question; answering it hides nothing on the real one.
    func testADifferentQuestionStillAsks() {
        record(.answered, question: "rm -rf build")
        XCTAssertEqual(drawn(asking(7)), asking(7))
    }

    /// A chat that restarts numbers its questions from zero again, in a
    /// new turn.
    func testTheSameNumberInALaterTurnStillAsks() {
        record(.answered)
        let restarted = asking(7, startedAt: now.addingTimeInterval(120))
        XCTAssertEqual(drawn(restarted, at: now.addingTimeInterval(130)), restarted)
    }

    func testAnswersFinishingTogetherAreAllKept() {
        DispatchQueue.concurrentPerform(iterations: 16) { index in
            record(.answered, permission: PermissionId(UInt64(index)))
        }
        XCTAssertEqual(AnsweredQuestions.load(from: defaults, now: now).count, 16)
    }

    func testAFailedAnswerKeepsTheButtonsAndSaysWhy() {
        record(.failed("This phone is not paired with that computer."))
        XCTAssertEqual(drawn(asking(7)), asking(7))
        let outcome = AnsweredQuestions.outcome(for: facts, asking(7), in: AnsweredQuestions.load(from: defaults, now: now))
        XCTAssertEqual(outcome, .failed("This phone is not paired with that computer."))
    }

    func testALaterOutcomeReplacesAnEarlierOne() {
        record(.failed("offline"))
        record(.answered, at: now.addingTimeInterval(2))
        XCTAssertEqual(AnsweredQuestions.load(from: defaults, now: now.addingTimeInterval(2)).count, 1)
        XCTAssertEqual(drawn(asking(7), at: now.addingTimeInterval(2)).phase, .working)
    }

    func testOutcomesExpire() {
        record(.answered)
        XCTAssertEqual(drawn(asking(7), at: now.addingTimeInterval(16 * 60)), asking(7))
    }

    func testOnlyRecentOutcomesAreKept() {
        for permission in 0 ..< UInt64(AnsweredQuestions.limit + 5) {
            record(.answered, permission: PermissionId(permission))
        }
        let kept = AnsweredQuestions.load(from: defaults, now: now)
        XCTAssertEqual(kept.count, AnsweredQuestions.limit)
        XCTAssertEqual(kept.first?.permission, PermissionId(5))
    }
}
