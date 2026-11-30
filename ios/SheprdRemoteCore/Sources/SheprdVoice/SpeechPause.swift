import Foundation

/// Waits for a pause in speech: each restart waits again, and the action
/// runs once the wait passes untouched. It runs in a task of its own, so
/// cancelling the wait from inside it, as sending does, cannot cancel the
/// send the action makes.
@MainActor
public final class SpeechPause {
    private let wait: Duration
    private let sleep: @Sendable (Duration) async throws -> Void
    private var timer: Task<Void, Never>?

    public init(
        wait: Duration,
        sleep: @escaping @Sendable (Duration) async throws -> Void = { try await Task.sleep(for: $0) }
    ) {
        self.wait = wait
        self.sleep = sleep
    }

    public var waiting: Bool { timer != nil }

    /// Waits again, then runs `action`.
    public func restart(_ action: @escaping @MainActor () async -> Void) {
        timer?.cancel()
        let wait = wait
        let sleep = sleep
        timer = Task { [weak self] in
            try? await sleep(wait)
            guard !Task.isCancelled, let self else { return }
            timer = nil
            Task { await action() }
        }
    }

    public func cancel() {
        timer?.cancel()
        timer = nil
    }
}
