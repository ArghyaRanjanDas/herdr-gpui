import SheprdRemoteCore
import XCTest

final class InteractionRepliesTests: XCTestCase {
    private let modal = """
    Raising the version is a release decision.
    :::modal Merge #1760?
    choices: Yes, merge 1.0.1 | Use another version | No
    :::
    """

    private let secondModal = """
    :::modal Publish release notes?
    choices: Publish | Edit first
    :::
    """

    func testMapsAnInteractionToTheNextUserMessage() {
        let entries = [
            Entry(id: 1, kind: .agent(text: modal)),
            Entry(id: 2, kind: .thought(text: "waiting")),
            Entry(id: 3, kind: .user(text: "Yes, merge 1.0.1", files: 0)),
            Entry(id: 4, kind: .agent(text: "Merging.")),
            Entry(id: 5, kind: .user(text: "thanks", files: 0)),
        ]
        XCTAssertEqual(InteractionReplies.replies(in: entries), [1: "Yes, merge 1.0.1"])
    }

    func testLeavesAnUnansweredInteractionOut() {
        let entries = [
            Entry(id: 1, kind: .user(text: "ship it", files: 0)),
            Entry(id: 2, kind: .agent(text: modal)),
        ]
        XCTAssertEqual(InteractionReplies.replies(in: entries), [:])
    }

    func testFindsTheChosenChoice() {
        let choices = ["Yes, merge 1.0.1", "Use another version", "No"]
        XCTAssertEqual(InteractionReplies.chosen(" no\n", among: choices), "No")
        XCTAssertNil(InteractionReplies.chosen("Use 1.1.0 instead", among: choices))
    }

    func testRowCacheCachesInteractionRepliesWithoutReparsingHistory() {
        var parseCount = 0
        let cache = ChatRowCache { text in
            parseCount += 1
            return AgentMessage.parse(text)
        }
        var entries = [
            Entry(id: 1, kind: .agent(text: modal)),
            Entry(id: 2, kind: .user(text: "Yes, merge 1.0.1", files: 0)),
            Entry(id: 3, kind: .agent(text: "Merging...")),
        ]

        let first = cache.snapshot(entries: entries, shownTurns: 10, filter: TurnFilterState())
        XCTAssertEqual(parseCount, 2)
        XCTAssertEqual(first.interactionReplies, [1: .answered("Yes, merge 1.0.1")])
        XCTAssertEqual(first.unansweredInteractions, [])

        // Unchanged redraw reuses the cached snapshot and parses nothing.
        let redraw = cache.snapshot(entries: entries, shownTurns: 10, filter: TurnFilterState())
        XCTAssertEqual(parseCount, 2)
        XCTAssertEqual(redraw.interactionReplies, [1: .answered("Yes, merge 1.0.1")])

        // Streaming updates to the latest reply only re-parse that reply, never
        // historical interaction entries.
        entries[2] = Entry(id: 3, kind: .agent(text: "Merged.\n\n\(secondModal)"))
        let streamed = cache.snapshot(entries: entries, shownTurns: 10, filter: TurnFilterState())
        XCTAssertEqual(parseCount, 3)
        XCTAssertEqual(streamed.interactionReplies, [1: .answered("Yes, merge 1.0.1")])
        XCTAssertEqual(streamed.unansweredInteractions, [3])

        // Queued prompts overlay only onto unanswered interactions and clear
        // when removed from the queue, without touching the row cache.
        let queued = Queued(text: "Publish")
        XCTAssertEqual(
            streamed.interactionStates(queued: [queued]),
            [1: .answered("Yes, merge 1.0.1"), 3: .queued(id: queued.id, text: "Publish")]
        )
        XCTAssertEqual(
            streamed.interactionStates(queued: []),
            [1: .answered("Yes, merge 1.0.1")]
        )
        XCTAssertEqual(parseCount, 3)
    }

    func testWithdrawnQueuedReplyClearsLocalPickAndReenablesCard() {
        var state = InteractionCardState()
        let queued = InteractionReply.queued(id: UUID(), text: "Publish")

        // User taps while a turn is running; RPC succeeds before queue echoes.
        state.recordSend(choice: "Publish", confirmation: "Sent: Publish", currentReply: nil)
        XCTAssertTrue(state.isLocked(reply: nil))
        XCTAssertEqual(state.chosen(among: ["Publish", "Edit first"], reply: nil), "Publish")

        // Transcript reports the reply in the queue: queue now owns the state.
        state.sync(from: nil, to: queued)
        XCTAssertNil(state.picked)
        XCTAssertNil(state.feedback)
        XCTAssertTrue(state.isQueued(reply: queued))
        XCTAssertTrue(state.isLocked(reply: queued))
        XCTAssertEqual(state.chosen(among: ["Publish", "Edit first"], reply: queued), "Publish")

        // User removes the reply from the queue: card re-enables immediately.
        state.sync(from: queued, to: nil)
        XCTAssertNil(state.picked)
        XCTAssertNil(state.feedback)
        XCTAssertFalse(state.isLocked(reply: nil))
        XCTAssertFalse(state.isAnswered(reply: nil))
        XCTAssertFalse(state.isQueued(reply: nil))
    }

    func testQueuedReplyArrivingDuringSendClearsOnWithdrawal() {
        var state = InteractionCardState()
        let queued = InteractionReply.queued(id: UUID(), text: "Cancel the scheduled action.")

        // Queue event arrived before the send RPC returned (countdown / diff).
        state.sync(from: nil, to: queued)
        state.recordSend(
            choice: "Cancel",
            confirmation: "Cancelled",
            currentReply: queued,
            replyChangedWhileSending: true
        )
        XCTAssertNil(state.picked)
        XCTAssertNil(state.feedback)
        XCTAssertTrue(state.isLocked(reply: queued))

        // Withdrawing from the queue re-enables the button.
        state.sync(from: queued, to: nil)
        XCTAssertFalse(state.isLocked(reply: nil))
    }

    func testQueuedReplyPromotedToAnsweredStaysLocked() {
        var state = InteractionCardState()
        let queued = InteractionReply.queued(id: UUID(), text: "Approved proposed diff — proceed.")
        let answered = InteractionReply.answered("Approved proposed diff — proceed.")

        state.recordSend(choice: "Approve", confirmation: "Approved", currentReply: nil)
        state.sync(from: nil, to: queued)
        state.sync(from: queued, to: answered)

        XCTAssertNil(state.picked)
        XCTAssertNil(state.feedback)
        XCTAssertFalse(state.isQueued(reply: answered))
        XCTAssertTrue(state.isAnswered(reply: answered))
        XCTAssertTrue(state.isLocked(reply: answered))
    }

    func testHeldQueuedPromptsDoNotLockUnansweredCards() {
        let entries = [
            Entry(id: 1, kind: .agent(text: modal)),
            Entry(id: 2, kind: .user(text: "Yes, merge 1.0.1", files: 0)),
            Entry(id: 3, kind: .agent(text: secondModal)),
        ]
        let held = Queued(text: "Earlier prompt from stopped turn", held: true)
        let active = Queued(text: "Publish", held: false)

        let cache = ChatRowCache()
        let snapshot = cache.snapshot(entries: entries, shownTurns: 10, filter: TurnFilterState())

        // A held prompt alone does not mark the new unanswered card as queued.
        XCTAssertEqual(snapshot.interactionStates(queued: [held]), [1: .answered("Yes, merge 1.0.1")])
        XCTAssertEqual(InteractionReplies.states(in: entries, queued: [held]), [1: .answered("Yes, merge 1.0.1")])

        // When an active queued reply follows a held one, the active reply wins.
        let expected: [EntryId: InteractionReply] = [
            1: .answered("Yes, merge 1.0.1"),
            3: .queued(id: active.id, text: "Publish"),
        ]
        XCTAssertEqual(snapshot.interactionStates(queued: [held, active]), expected)
        XCTAssertEqual(InteractionReplies.states(in: entries, queued: [held, active]), expected)
    }
}
