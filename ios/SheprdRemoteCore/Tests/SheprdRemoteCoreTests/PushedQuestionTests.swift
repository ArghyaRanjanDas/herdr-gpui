import Foundation
import Testing
@testable import SheprdRemoteCore

@Suite struct PushedQuestionTests {
    private static let epoch1 = UUID(uuidString: "00000000-0000-0000-0000-000000000001")!
    private static let epoch2 = UUID(uuidString: "00000000-0000-0000-0000-000000000002")!

    private static func permission(_ id: UInt64, title: String = "Run git push?") -> Permission {
        Permission(
            id: PermissionId(id),
            title: title,
            options: [PermissionOption(id: "allow", kind: .allowOnce, name: "Allow once")]
        )
    }

    private static func transcript(permissions: [Permission] = []) throws -> Transcript {
        let data = try JSONEncoder().encode(permissions)
        let permsJson = String(decoding: data, as: UTF8.self)
        let json = #"{"agent":"claude","permissions":\#(permsJson)}"#
        return try JSONDecoder().decode(Transcript.self, from: Data(json.utf8))
    }

    @Test func staleChatSeedsImmediatelyAndClearsOnSnapshotOrResume() throws {
        var state = PushedQuestion(cursor: Cursor(epoch: Self.epoch1, seq: 5))
        let perm = Self.permission(7)

        let outcome = state.seed(perm, live: false, transcript: try Self.transcript())
        #expect(outcome == .seeded)
        #expect(state.pending == perm)
        #expect(state.reopened == 7)
        #expect(state.generation == 1)

        state.applyResumed(cursor: Cursor(epoch: Self.epoch1, seq: 5))
        #expect(state.pending == nil)

        #expect(state.seed(perm, live: false, transcript: nil) == .seeded)
        state.applySnapshot(previous: nil, snapshot: try Self.transcript(), cursor: Cursor(epoch: Self.epoch1, seq: 6))
        #expect(state.pending == nil)
    }

    @Test func alreadyLiveChatDoesNotResurrectAnsweredQuestion() throws {
        let perm = Self.permission(7)
        var state = PushedQuestion(cursor: Cursor(epoch: Self.epoch1, seq: 5))

        // Another client answered permission 7 on the live chat.
        state.applyChanges([
            CursorChange(cursor: Cursor(epoch: Self.epoch1, seq: 6), change: .permissionResolved(7)),
        ])

        // Tapping the old notification never restores it, whether live or stale.
        #expect(state.seed(perm, live: true, transcript: try Self.transcript()) == .ignoredResolved)
        #expect(state.pending == nil)
        #expect(state.seed(perm, live: false, transcript: try Self.transcript()) == .ignoredResolved)
        #expect(state.pending == nil)
    }

    @Test func liveChatWithoutQuestionRequestsRefreshInsteadOfSeeding() throws {
        let perm = Self.permission(9)
        var state = PushedQuestion(cursor: Cursor(epoch: Self.epoch1, seq: 5))

        // Live chat does not have permission 9 (answered before snapshot, or push beat WS).
        let outcome = state.seed(perm, live: true, transcript: try Self.transcript())
        #expect(outcome == .refreshLive)
        #expect(state.pending == nil)
        #expect(state.generation == 0)
    }

    @Test func liveChatWithMatchingQuestionReopensWithoutSeeding() throws {
        let perm = Self.permission(7)
        var state = PushedQuestion(cursor: Cursor(epoch: Self.epoch1, seq: 5))

        let outcome = state.seed(perm, live: true, transcript: try Self.transcript(permissions: [perm]))
        #expect(outcome == .reopenedLive)
        #expect(state.pending == nil)
        #expect(state.reopened == 7)
        #expect(state.generation == 1)
    }

    @Test func snapshotResolutionAndNewEpochResetResolvedHistory() throws {
        let perm = Self.permission(7)
        let before = try Self.transcript(permissions: [perm])
        let after = try Self.transcript(permissions: [])
        var state = PushedQuestion(cursor: Cursor(epoch: Self.epoch1, seq: 5))

        // Permission 7 disappeared between cached transcript and snapshot in the same epoch.
        state.applySnapshot(previous: before, snapshot: after, cursor: Cursor(epoch: Self.epoch1, seq: 8))
        #expect(state.seed(perm, live: false, transcript: after) == .ignoredResolved)
        #expect(state.pending == nil)

        // A new agent epoch can reuse permission id 7 safely.
        state.applySnapshot(previous: after, snapshot: after, cursor: Cursor(epoch: Self.epoch2, seq: 1))
        #expect(state.seed(perm, live: false, transcript: after) == .seeded)
        #expect(state.pending == perm)
    }
}
