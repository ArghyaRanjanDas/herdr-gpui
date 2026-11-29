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
        var spoken = SpokenTurn(after: 1)
        spoken.update(try transcript([earlier]))
        #expect(!spoken.arrived && !spoken.over)

        spoken.update(try transcript([earlier, prompt, tool]))
        #expect(spoken.arrived && spoken.doing == "gh pr checks 1660" && spoken.answer.isEmpty)

        spoken.update(try transcript([earlier, prompt, tool, answer, more]))
        #expect(spoken.answer == "Almost.\n\nLint passed." && spoken.doing == nil && !spoken.over)

        spoken.update(try transcript([earlier, prompt, tool, answer, more, turn], status: "idle"))
        #expect(spoken.over)
    }

    @Test func aTurnLongerThanTheKeptEntriesKeepsItsAnswerAndEnds() throws {
        var spoken = SpokenTurn(after: 1)
        spoken.update(try transcript([earlier, prompt, tool, answer]))
        // The prompt and the first answer fall out of the kept entries.
        spoken.update(try transcript([more]))
        #expect(spoken.answer == "Almost.\n\nLint passed." && !spoken.over)
        spoken.update(try transcript([more, turn], status: "idle"))
        #expect(spoken.over)
    }

    @Test func anIdleChatAfterWorkingEndsATurnWhoseEndWasDropped() throws {
        var spoken = SpokenTurn(after: 1)
        // Idle before the agent starts is not the end.
        spoken.update(try transcript([earlier, prompt], status: "idle"))
        #expect(spoken.arrived && !spoken.over)
        spoken.update(try transcript([earlier, prompt]))
        spoken.update(try transcript([earlier, prompt, answer], status: "idle"))
        #expect(spoken.over)
    }

    @Test func anEmptyChatAndAStoppedChat() throws {
        var first = SpokenTurn(after: nil)
        first.update(try transcript([prompt, answer]))
        #expect(first.answer == "Almost.")
        var failed = SpokenTurn(after: 1)
        failed.update(try transcript([earlier], status: "exited\",\"message\":\"gone"))
        #expect(failed.over)
    }
}
