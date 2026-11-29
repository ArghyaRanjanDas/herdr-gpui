import Foundation
@testable import SheprdRemoteCore
import Testing

/// Following the answer to a prompt said aloud.
struct SpokenTurnTests {
    private func transcript(_ entries: [String], status: String = "working") throws -> Transcript {
        let json = #"{"agent":"Claude","status":{"state":"\#(status)"},"entries":[\#(entries.joined(separator: ","))]}"#
        return try JSONDecoder().decode(Transcript.self, from: Data(json.utf8))
    }

    private let earlier = #"{"id":1,"kind":{"type":"agent","text":"Earlier."}}"#
    private let prompt = #"{"id":2,"kind":{"type":"user","text":"Did CI pass?"}}"#
    private let tool = #"{"id":3,"kind":{"type":"tool","call_id":"a","title":"gh pr checks 1660"}}"#
    private let answer = #"{"id":4,"kind":{"type":"agent","text":"Almost."}}"#
    private let more = #"{"id":5,"kind":{"type":"agent","text":"Lint passed."}}"#
    private let turn = #"{"id":6,"kind":{"type":"turn","duration_ms":10,"end":"done"}}"#

    @Test func waitsForThePromptThenFollowsTheAnswer() throws {
        let before = SpokenTurn(in: try transcript([earlier]), after: 1)
        #expect(before == SpokenTurn())

        let working = SpokenTurn(in: try transcript([earlier, prompt, tool]), after: 1)
        #expect(working == SpokenTurn(arrived: true, doing: "gh pr checks 1660"))

        let saying = SpokenTurn(in: try transcript([earlier, prompt, tool, answer, more]), after: 1)
        #expect(saying == SpokenTurn(arrived: true, answer: "Almost.\n\nLint passed."))

        let done = SpokenTurn(in: try transcript([earlier, prompt, tool, answer, turn, more], status: "idle"), after: 1)
        #expect(done == SpokenTurn(arrived: true, answer: "Almost.", over: true))
    }

    @Test func anEmptyChatAndAStoppedChat() throws {
        let first = SpokenTurn(in: try transcript([prompt, answer]), after: nil)
        #expect(first.answer == "Almost.")
        let failed = SpokenTurn(in: try transcript([earlier], status: "exited\",\"message\":\"gone"), after: 1)
        #expect(failed.over)
    }
}
