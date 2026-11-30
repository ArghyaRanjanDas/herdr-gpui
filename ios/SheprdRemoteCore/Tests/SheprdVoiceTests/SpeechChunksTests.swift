import Testing
@testable import SheprdVoice

/// Reading an answer aloud while it is still arriving.
struct SpeechChunksTests {
    @Test func theFirstSentenceGoesAsSoonAsItEnds() {
        var chunks = SpeechChunks()
        #expect(chunks.next(in: "Almost. Lint") == ["Almost."])
        // The sentence may not be over at the end of the text.
        #expect(chunks.next(in: "Almost. Lint passed") == [])
        #expect(chunks.finish("Almost. Lint passed") == ["Lint passed"])
    }

    @Test func laterPiecesGatherSentencesUpToAParagraph() {
        var chunks = SpeechChunks()
        let first = "Yes. "
        #expect(chunks.next(in: first) == ["Yes."])
        let short = first + "One thing. Two things. "
        #expect(chunks.next(in: short) == [])
        let paragraph = short + "Three.\n\nNext part"
        #expect(chunks.next(in: paragraph) == ["One thing. Two things. Three."])
        let long = paragraph + String(repeating: " word word word.", count: 20) + " "
        let pieces = chunks.next(in: long)
        #expect(pieces.count == 1)
        #expect(pieces[0].hasPrefix("Next part word"))
        #expect(pieces[0].count >= SpeechChunks.gather)
    }

    @Test func numbersAndVersionsAreNotSentenceEnds() {
        var chunks = SpeechChunks()
        #expect(chunks.next(in: "Version 1.2 is out") == [])
        #expect(chunks.next(in: "Version 1.2 is out. Then") == ["Version 1.2 is out."])
    }

    @Test func aRunOnIsCutAtASpace() {
        var chunks = SpeechChunks()
        _ = chunks.next(in: "Hi. ")
        let pieces = chunks.next(in: "Hi. " + String(repeating: "word ", count: 200))
        #expect(!pieces.isEmpty)
        #expect(pieces.allSatisfy { $0.count <= SpeechChunks.longest + 1 && !$0.hasSuffix("wor") })
    }

    @Test func markdownReadsAsWords() {
        #expect(SpeechChunks.speakable("## Done\n- **Lint** passed, see [the PR](https://x.y/1).") == "Done Lint passed, see the PR.")
        #expect(SpeechChunks.speakable("Run this:\n```sh\nrm -rf x\n```\nThen `just ci`.") == "Run this: Then just ci.")
        #expect(SpeechChunks.speakable("Tests :big[pass].\n::confetti") == "Tests pass.")
        #expect(SpeechChunks.speakable("1. First\n2. Second") == "First Second")
        #expect(SpeechChunks.speakable("Open https://example.com/a now.") == "Open the link in the chat now.")
        #expect(SpeechChunks.speakable("```\ncode only\n```") == "")
    }

    @Test func replacedTextStartsFromWhereItStands() {
        var chunks = SpeechChunks()
        #expect(chunks.next(in: "A long first sentence here. ") == ["A long first sentence here."])
        // Shorter text than was taken: nothing is said twice or lost.
        #expect(chunks.next(in: "Short") == [])
        #expect(chunks.finish("Short") == [])
    }

    @Test func aCodeBlockCutAtABlankLineStaysUnread() {
        var chunks = SpeechChunks()
        let answer = "Here is the fix. Read it in the chat.\n\n```swift\nlet a = 1.\n\nlet b = 2. \n```\n\nIt passes the tests. "
        var pieces = chunks.next(in: answer)
        pieces += chunks.finish(answer + "Done.")
        let spoken = pieces.joined(separator: " ")
        #expect(!spoken.contains("let"))
        #expect(spoken.contains("Read it in the chat."))
        #expect(spoken.contains("It passes the tests."))
        #expect(spoken.hasSuffix("Done."))
    }
}
