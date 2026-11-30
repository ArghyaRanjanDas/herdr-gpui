import ActivityKit
import Foundation
import SheprdRemoteCore

/// A chat's running turn as a Live Activity. Compiled into both the app and
/// the widget extension; the daemon starts it with push-to-start, naming
/// this type as `attributes-type`.
///
/// Wire shape (see `ChatActivityState` for `content-state`):
///
/// ```json
/// "attributes": { "agent": "Claude", "chatTitle": "remote plan",
///                 "computer": "studio", "computerId": "AB12…(64 hex)",
///                 "pane": "w1-p3", "workspace": "sheprd" }
/// ```
///
/// A computer pushing through the push relay seals both instead, each as
/// `{"sealed": "…"}` (`ActivitySealable`), and only this phone's notify key
/// for that computer opens them (`opened()`). The fields are decoded flat
/// through `ChatActivityFacts`, so the keys are declared once, in
/// `SheprdRemoteCore`, where `swift test` checks them against the daemon's
/// fixtures.
struct ChatActivityAttributes: ActivityAttributes {
    typealias ContentState = ActivitySealable<ChatActivityState>

    var content: ActivitySealable<ChatActivityFacts>

    static let sharedGroupKey = "liveActivitySharedGeneration"
    static var sharedGroup: String? { LiveActivityStyleSetting.store?.string(forKey: sharedGroupKey) }

    init(facts: ChatActivityFacts) {
        content = .plain(facts)
    }

    init(from decoder: Decoder) throws {
        content = try ActivitySealable(from: decoder)
    }

    func encode(to encoder: Encoder) throws {
        try content.encode(to: encoder)
    }

    /// The attributes, opened when sealed, for routing the activity's
    /// tokens; `nil` when no key opens them for the computer they name.
    func facts(keys: [SealedChatActivity.Key]) -> ChatActivityFacts? {
        SealedChatActivity.facts(content, keys: keys)?.0
    }

    /// What to draw, or `nil` for the fixed cover. While this phone uses
    /// the push relay, only sealed content shows. The keys are read only
    /// for sealed content, so plain content (the debug sample, or an older
    /// computer's) costs no keychain read per render. Sealed content no
    /// computer's key opens may be the test this phone started on itself
    /// (`SelfTestActivity`), which only its own key opens.
    func opened(_ state: ContentState) -> SealedChatActivity.Opened? {
        guard let opened = unanswered(state) else { return nil }
        guard opened.state.phase == .question, let store = LiveActivityStyleSetting.store else { return opened }
        return opened.applying(AnsweredQuestions.load(from: store, now: .now))
    }

    /// What the computer last sent, before the answers this phone sent
    /// from the lock screen (`AnsweredQuestions`).
    private func unanswered(_ state: ContentState) -> SealedChatActivity.Opened? {
        if case let .sharedCard(card) = content {
            guard PushRelaySetting.isOn, let group = Self.sharedGroup, card.belongs(to: group),
                  case let .sharedState(snapshot) = state else { return nil }
            return snapshot.opened(group: group, keys: NotifyKey.activityKeys(), generic: LiveActivityStyleSetting.current.asksGeneric)
        }
        let sealed = content.plain == nil || state.plain == nil
        if let opened = SealedChatActivity.open(
            attributes: content,
            state: state,
            keys: sealed ? NotifyKey.activityKeys() : [],
            allowsPlain: !PushRelaySetting.isOn
        ) {
            return opened
        }
        return sealed ? NotifyKey.openSelfTest(attributes: content, state: state) : nil
    }
}
