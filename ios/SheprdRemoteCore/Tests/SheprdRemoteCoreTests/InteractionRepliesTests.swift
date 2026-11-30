import SheprdRemoteCore
import XCTest

final class InteractionRepliesTests: XCTestCase {
    private let modal = """
    Raising the version is a release decision.
    :::modal Merge #1760?
    choices: Yes, merge 1.0.1 | Use another version | No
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
}
