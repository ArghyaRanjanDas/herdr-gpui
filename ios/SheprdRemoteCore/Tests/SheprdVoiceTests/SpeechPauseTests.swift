import Testing
@testable import SheprdVoice

/// Sending what was said once the person pauses.
@MainActor
struct SpeechPauseTests {
    @Test func theActionOutlivesCancellingTheWait() async throws {
        let pause = SpeechPause(wait: .milliseconds(10))
        let (ran, done) = AsyncStream.makeStream(of: Bool.self)
        pause.restart {
            // Sending cancels the wait first, as `submit` does.
            pause.cancel()
            let slept: Void? = try? await Task.sleep(for: .milliseconds(5))
            done.yield(!Task.isCancelled && slept != nil)
            done.finish()
        }
        var iterator = ran.makeAsyncIterator()
        #expect(await iterator.next() == true)
        #expect(!pause.waiting)
    }

    @Test func aRestartOrCancelBeforeThePauseStopsTheAction() async throws {
        let pause = SpeechPause(wait: .milliseconds(30))
        var runs = 0
        pause.restart { runs += 1 }
        pause.restart { runs += 10 }
        try await Task.sleep(for: .milliseconds(120))
        #expect(runs == 10)
        pause.restart { runs += 100 }
        pause.cancel()
        try await Task.sleep(for: .milliseconds(80))
        #expect(runs == 10)
    }
}
