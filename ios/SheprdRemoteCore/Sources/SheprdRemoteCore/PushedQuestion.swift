import Foundation

/// Tracks a question carried in a tapped push notification for one chat, so
/// the sheet can appear before the live transcript arrives without letting an
/// older notification resurrect an already-answered question.
public struct PushedQuestion: Equatable, Sendable {
    /// How to act after a notification for a chat is tapped.
    public enum SeedOutcome: Equatable, Sendable {
        /// Ignored because this question was already resolved in the current epoch.
        case ignoredResolved
        /// The live transcript already holds this question; only re-open if dismissed.
        case reopenedLive
        /// The chat is already live without this question; refresh from the computer
        /// instead of showing a potentially stale seed.
        case refreshLive
        /// Seeded for immediate display until fresh live data arrives.
        case seeded
    }

    public private(set) var pending: Permission?
    /// Bumped whenever a tapped notification wants to show or re-open a question.
    public private(set) var generation = 0
    /// Which question `generation` asks to un-dismiss.
    public private(set) var reopened: PermissionId?
    private var epoch: UUID?
    private var resolved: Set<PermissionId> = []
    private static let maxResolved = 128

    public init(cursor: Cursor? = nil) {
        epoch = cursor?.epoch
    }

    /// Handles a question carried in a tapped notification against the chat's
    /// current transcript and whether that transcript is live and up to date.
    @discardableResult
    public mutating func seed(
        _ permission: Permission,
        live: Bool,
        transcript: Transcript?
    ) -> SeedOutcome {
        if resolved.contains(permission.id) {
            return .ignoredResolved
        }
        if live {
            if transcript?.permissions.contains(where: { $0.id == permission.id }) == true {
                pending = nil
                reopen(permission.id)
                return .reopenedLive
            }
            return .refreshLive
        }
        pending = permission
        reopen(permission.id)
        return .seeded
    }

    /// Clears the seeded question (for example when the computer refuses the chat).
    public mutating func clear() {
        pending = nil
    }

    /// Updates state from a fresh snapshot, recording any permissions that
    /// disappeared within the same epoch as resolved and clearing any seed.
    public mutating func applySnapshot(
        previous: Transcript?,
        snapshot: Transcript,
        cursor: Cursor?
    ) {
        let sameEpoch = syncEpoch(cursor)
        if sameEpoch, let previous {
            let currentIds = Set(snapshot.permissions.map(\.id))
            for old in previous.permissions where !currentIds.contains(old.id) {
                rememberResolved(old.id)
            }
        }
        pending = nil
    }

    /// Updates state when the computer confirms the cached transcript is current.
    public mutating func applyResumed(cursor: Cursor) {
        _ = syncEpoch(cursor)
        pending = nil
    }

    /// Updates state from live incremental changes.
    public mutating func applyChanges(_ steps: [CursorChange]) {
        for step in steps {
            _ = syncEpoch(step.cursor)
            switch step.change {
            case let .permissionAsked(permission):
                if pending?.id == permission.id { pending = nil }
            case let .permissionResolved(id):
                rememberResolved(id)
                if pending?.id == id { pending = nil }
            default:
                break
            }
        }
    }

    private mutating func reopen(_ id: PermissionId) {
        reopened = id
        generation += 1
    }

    /// Updates the tracked epoch, clearing resolved ids if the chat started a
    /// new epoch. Returns whether the cursor belongs to the same epoch.
    private mutating func syncEpoch(_ cursor: Cursor?) -> Bool {
        guard let next = cursor?.epoch else { return true }
        if let current = epoch, current != next {
            resolved.removeAll()
            epoch = next
            return false
        }
        epoch = next
        return true
    }

    private mutating func rememberResolved(_ id: PermissionId) {
        if resolved.count >= Self.maxResolved {
            resolved.removeAll()
        }
        resolved.insert(id)
    }
}
