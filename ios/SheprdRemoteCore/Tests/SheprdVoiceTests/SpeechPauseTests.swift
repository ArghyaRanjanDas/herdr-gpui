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
        let gate = SleepGate()
        let pause = SpeechPause(wait: .milliseconds(30)) { try await gate.sleep($0) }
        var runs = 0
        let (fired, yield) = AsyncStream.makeStream(of: Int.self)
        var started = gate.started.makeAsyncIterator()
        var exited = gate.exited.makeAsyncIterator()

        pause.restart {
            runs += 1
            yield.yield(1)
        }
        let first = await started.next()
        pause.restart {
            runs += 10
            yield.yield(10)
        }
        #expect(await exited.next() == first)
        let second = try #require(await started.next())
        await gate.release(second)
        #expect(await exited.next() == second)

        var iterator = fired.makeAsyncIterator()
        #expect(await iterator.next() == 10)
        #expect(runs == 10)

        pause.restart {
            runs += 100
            yield.yield(100)
        }
        let third = await started.next()
        pause.cancel()
        #expect(await exited.next() == third)
        await Task.yield()
        #expect(runs == 10)
        #expect(!pause.waiting)
    }
}

/// Sleeps that pause until released or cancelled, so tests never race wall time.
private actor SleepGate {
    private var waiters: [Int: CheckedContinuation<Void, Error>] = [:]
    private var cancelled: Set<Int> = []
    private var nextId = 0
    private let startStream: AsyncStream<Int>.Continuation
    private let exitStream: AsyncStream<Int>.Continuation
    let started: AsyncStream<Int>
    let exited: AsyncStream<Int>

    init() {
        let (started, startStream) = AsyncStream.makeStream(of: Int.self)
        let (exited, exitStream) = AsyncStream.makeStream(of: Int.self)
        self.started = started
        self.startStream = startStream
        self.exited = exited
        self.exitStream = exitStream
    }

    func sleep(_ duration: Duration) async throws {
        let id = nextId
        nextId += 1
        defer { exitStream.yield(id) }
        try Task.checkCancellation()
        try await withTaskCancellationHandler {
            try await self.wait(id: id)
        } onCancel: {
            Task { await self.cancel(id) }
        }
    }

    private func wait(id: Int) async throws {
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
            if Task.isCancelled || cancelled.remove(id) != nil {
                cont.resume(throwing: CancellationError())
            } else {
                waiters[id] = cont
                startStream.yield(id)
            }
        }
    }

    private func cancel(_ id: Int) {
        if let cont = waiters.removeValue(forKey: id) {
            cont.resume(throwing: CancellationError())
        } else {
            cancelled.insert(id)
        }
    }

    func release(_ id: Int) {
        if let cont = waiters.removeValue(forKey: id) {
            cont.resume()
        }
    }
}
