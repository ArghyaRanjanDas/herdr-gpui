//! Sealed alerts: what APNs sees, what the app's extension opens, the
//! 4 KB bound, and the fixture the Swift package opens.

use crate::apns::{
    Priority, PushType,
    alert::{self, MAX_OPTIONS, Sealed, collapse_id, scope},
    payload::MAX_PAYLOAD,
    seal::{INFO, seal_with},
};
use crate::push::{EventId, Kind, Notification, Urgency};
use aes_gcm::{Aes256Gcm, KeyInit as _, aead::Aead as _, aead::Payload};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use p256::{PublicKey, SecretKey};
use serde_json::{Value, json};
use sha2::Sha256;
use sheprd_chat_protocol::{
    Permission, PermissionId, PermissionKind, PermissionOption, Question, QuestionOption,
};
use std::path::PathBuf;

pub(super) const COMPUTER: &str =
    "9E92A0DF1CE0967EC34C0C0146005FBC51654330E7D26EC9B5805055755E24F6";

pub(super) fn device() -> SecretKey {
    SecretKey::from_slice(&[7; 32]).unwrap()
}

/// Seals as production does, with fixed one-time values.
pub(super) fn fixed_seal(plaintext: &[u8]) -> crate::apns::Result<Vec<u8>> {
    Ok(seal_with(
        &device().public_key(),
        plaintext,
        INFO,
        &SecretKey::from_slice(&[9; 32]).unwrap(),
        &[1; 12],
    )?)
}

/// Opens `sealed` (base64url) with the device key, as the app does.
pub(super) fn open(sealed: &str) -> Vec<u8> {
    let sealed = URL_SAFE_NO_PAD.decode(sealed).unwrap();
    let ephemeral = PublicKey::from_sec1_bytes(&sealed[..65]).unwrap();
    let mut salt = sealed[..65].to_vec();
    salt.extend_from_slice(&device().public_key().to_sec1_bytes());
    let shared = p256::ecdh::diffie_hellman(device().to_nonzero_scalar(), ephemeral.as_affine());
    let mut key = [0; 32];
    Hkdf::<Sha256>::new(Some(&salt), shared.raw_secret_bytes())
        .expand(INFO, &mut key)
        .unwrap();
    let nonce: [u8; 12] = sealed[65..77].try_into().unwrap();
    Aes256Gcm::new_from_slice(&key)
        .unwrap()
        .decrypt(
            (&nonce).into(),
            Payload {
                msg: &sealed[77..],
                aad: INFO,
            },
        )
        .unwrap()
}

fn option(id: &str, kind: PermissionKind, name: &str) -> PermissionOption {
    PermissionOption {
        id: id.to_owned(),
        kind,
        name: name.to_owned(),
    }
}

/// The fixtures' event id, which the Swift tests read.
pub(super) const EVENT: &str = "5d0c3e1f9a7b4c2d8e6f1a0b9c8d7e6f";

pub(super) fn question() -> Notification {
    Notification {
        body: "Run `git push origin fix/mise`?".to_owned(),
        clear: false,
        event: EventId::fixed(EVENT),
        kind: Kind::Question,
        pane: "w1:p2".to_owned(),
        permission: Some(Permission {
            guest: None,
            call_id: None,
            id: PermissionId(7),
            options: vec![
                option("allow", PermissionKind::AllowOnce, "Allow once"),
                option("always", PermissionKind::AllowAlways, "Always allow"),
                option("reject", PermissionKind::RejectOnce, "Deny"),
                option("never", PermissionKind::RejectAlways, "Never"),
                option("fifth", PermissionKind::Other, "Fifth"),
            ],
            question: None,
            title: "Run `git push origin fix/mise`?".to_owned(),
        }),
        subtitle: "herdr-gpui \u{b7} Fix mise discovery".to_owned(),
        pr: None,
        tag: "chat-w1:p2".to_owned(),
        title: "Claude needs an answer".to_owned(),
        urgency: Urgency::High,
        wizz: false,
    }
}

/// `alert::push` to the test device, in its scope.
pub(super) fn push(
    sealed: Sealed,
    tag: &str,
    seal: impl Fn(&[u8]) -> crate::apns::Result<Vec<u8>>,
) -> crate::apns::Result<crate::apns::Push> {
    alert::push(sealed, &scope(&device().public_key()), tag, seal)
}

pub(super) fn json(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

#[test]
fn a_question_shows_only_a_cover_to_apns() {
    let sealed = Sealed::new(&question(), COMPUTER.to_owned(), 2);
    let sealed_permission = sealed.permission.as_ref().unwrap();
    // All options and the full title travel sealed for instant display on tap.
    assert_eq!(sealed_permission.options.len(), 5);
    assert_eq!(sealed_permission.title, "Run `git push origin fix/mise`?");
    let push = push(sealed.clone(), "chat-w1:p2", fixed_seal).unwrap();
    assert_eq!(push.push_type, PushType::Alert);
    assert_eq!(push.priority, Priority::High);
    let scope = scope(&device().public_key());
    assert_eq!(
        push.collapse_id.as_deref(),
        Some(format!("{scope}-chat-w1:p2").as_str())
    );
    let payload = json(&push.body);
    assert_eq!(
        payload["aps"],
        json!({
            "alert": {"title": "Sheprd", "body": "New activity"},
            "mutable-content": 1,
            "thread-id": format!("{scope}/w1:p2"),
            "interruption-level": "time-sensitive",
            "sound": "default",
        })
    );
    // Nothing of the chat is readable outside the seal.
    let text = String::from_utf8(push.body.clone()).unwrap();
    assert!(!text.contains("git push"));
    let opened: Sealed =
        serde_json::from_slice(&open(payload["sealed"].as_str().unwrap())).unwrap();
    assert_eq!(opened, sealed);
}

#[test]
fn a_finished_turn_is_active_and_low_priority_without_buttons() {
    let notification = Notification {
        kind: Kind::TurnEnded,
        permission: None,
        title: "Claude finished".to_owned(),
        urgency: Urgency::Normal,
        ..question()
    };
    let push = push(
        Sealed::new(&notification, COMPUTER.to_owned(), 0),
        &notification.tag,
        fixed_seal,
    )
    .unwrap();
    assert_eq!(push.priority, Priority::Low);
    let payload = json(&push.body);
    assert_eq!(payload["aps"]["interruption-level"], "active");
    let opened = json(&open(payload["sealed"].as_str().unwrap()));
    assert_eq!(opened["kind"], "turn_ended");
    assert!(opened.get("permission").is_none());
}

#[test]
fn a_terminal_agent_asks_as_urgently_as_a_chat_without_buttons() {
    for (kind, wire, priority, level) in [
        (
            Kind::TerminalAsking,
            "terminal_asking",
            Priority::High,
            "time-sensitive",
        ),
        (Kind::TerminalDone, "terminal_done", Priority::Low, "active"),
    ] {
        let notification = Notification {
            kind,
            permission: None,
            ..question()
        };
        let push = push(
            Sealed::new(&notification, COMPUTER.to_owned(), 1),
            &notification.tag,
            fixed_seal,
        )
        .unwrap();
        assert_eq!(push.priority, priority);
        let payload = json(&push.body);
        assert_eq!(payload["aps"]["interruption-level"], level);
        let opened = json(&open(payload["sealed"].as_str().unwrap()));
        assert_eq!(opened["kind"], wire);
        assert!(opened.get("permission").is_none());
    }
}

#[test]
fn a_clear_is_a_silent_background_push() {
    let notification = Notification {
        body: String::new(),
        clear: true,
        event: EventId::new(),
        permission: None,
        title: String::new(),
        ..question()
    };
    let push = push(
        Sealed::new(&notification, COMPUTER.to_owned(), 0),
        &notification.tag,
        fixed_seal,
    )
    .unwrap();
    assert_eq!(push.push_type, PushType::Background);
    assert_eq!(push.priority, Priority::Low);
    let payload = json(&push.body);
    // The badge is this computer's count alone, so only the app sets it.
    assert_eq!(payload["aps"], json!({"content-available": 1}));
    let opened = json(&open(payload["sealed"].as_str().unwrap()));
    assert_eq!(opened["badge"], 0);
    assert_eq!(opened["clear"], true);
    assert_eq!(opened["pane"], "w1:p2");
}

#[test]
fn a_long_body_is_shortened_to_fit_apns() {
    let notification = Notification {
        body: "é".repeat(5_000),
        ..question()
    };
    let push = push(
        Sealed::new(&notification, COMPUTER.to_owned(), 1),
        &notification.tag,
        fixed_seal,
    )
    .unwrap();
    assert!(push.body.len() <= MAX_PAYLOAD, "{}", push.body.len());
    let opened: Sealed =
        serde_json::from_slice(&open(json(&push.body)["sealed"].as_str().unwrap())).unwrap();
    assert!(opened.body.ends_with('\u{2026}'));
    assert!(opened.body.chars().count() > 100, "kept as much as fits");
}

#[test]
fn the_collapse_id_stays_within_apns_limit_on_a_character_boundary() {
    let tag = format!("chat-{}", "é".repeat(40));
    let scope = scope(&device().public_key());
    let push = push(
        Sealed::new(&question(), COMPUTER.to_owned(), 1),
        &tag,
        fixed_seal,
    )
    .unwrap();
    let id = push.collapse_id.unwrap();
    assert!(id.len() <= 64);
    assert!(
        id.starts_with(&format!("{scope}-")),
        "in the pairing's scope"
    );
    assert!(!id.contains('é'), "a long tag is digested, not cut");
    let other = format!("chat-{}a", "é".repeat(40));
    assert_ne!(
        collapse_id(&scope, &tag),
        collapse_id(&scope, &other),
        "tags sharing a long prefix stay apart"
    );
    assert_eq!(id, collapse_id(&scope, &tag), "stable");
}

/// `Fixtures/notify/alert.json`: the device key, the plaintext, and the
/// whole payload, which the Swift package opens. `HERDR_UPDATE_FIXTURES=1`
/// rewrites it.
#[test]
fn the_alert_fixture_opens_to_its_plaintext() {
    let sealed = Sealed::new(&question(), COMPUTER.to_owned(), 2);
    let push = push(sealed.clone(), "chat-w1:p2", fixed_seal).unwrap();
    let fixture = json!({
        "device_private_key": URL_SAFE_NO_PAD.encode(device().to_bytes()),
        "plaintext": sealed,
        "apns": json(&push.body),
    });
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/notify/alert.json");
    if std::env::var_os("HERDR_UPDATE_FIXTURES").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = format!("{}\n", serde_json::to_string_pretty(&fixture).unwrap());
        std::fs::write(&path, text).unwrap();
    }
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    // Compared as values: key order follows serde_json's features.
    assert_eq!(
        fixture,
        expected,
        "{} is out of date; run with HERDR_UPDATE_FIXTURES=1",
        path.display()
    );
    // The sealed bytes open to exactly the plaintext as serialized.
    let opened = open(expected["apns"]["sealed"].as_str().unwrap());
    assert_eq!(opened, serde_json::to_vec(&sealed).unwrap());
}

#[test]
fn a_wizz_interrupts_and_tells_the_phone_to_buzz() {
    let wizz = Notification {
        kind: Kind::TurnEnded,
        permission: None,
        title: "Claude finished".to_owned(),
        wizz: true,
        ..question()
    };
    let push = push(
        Sealed::new(&wizz, COMPUTER.to_owned(), 0),
        &wizz.tag,
        fixed_seal,
    )
    .unwrap();
    assert_eq!(push.priority, Priority::High);
    let payload = json(&push.body);
    assert_eq!(payload["aps"]["interruption-level"], "time-sensitive");
    let opened = json(&open(payload["sealed"].as_str().unwrap()));
    assert_eq!(opened["wizz"], true);
    // Any other push leaves the key out, as phones before it expect.
    let plain = Sealed::new(&question(), COMPUTER.to_owned(), 0);
    assert!(serde_json::to_value(&plain).unwrap().get("wizz").is_none());
}

#[test]
fn a_generic_question_omits_preview_and_caps_action_options() {
    let mut asked = question();
    asked.body.clear();
    let perm = asked.permission.as_mut().unwrap();
    perm.title.clear();
    perm.question = None;
    let sealed = Sealed::new(&asked, COMPUTER.to_owned(), 1);
    let perm_json = serde_json::to_value(sealed.permission.as_ref().unwrap()).unwrap();
    assert!(perm_json.get("title").is_none());
    assert!(perm_json.get("question").is_none());
    assert_eq!(
        sealed.permission.as_ref().unwrap().options.len(),
        MAX_OPTIONS
    );
}

#[test]
fn a_huge_question_preview_drops_before_erasing_the_body() {
    let mut asked = question();
    let perm = asked.permission.as_mut().unwrap();
    perm.title = "x".repeat(4_000);
    perm.question = Some(Question {
        header: Some("Huge".to_owned()),
        multiple: true,
        options: (0..20)
            .map(|i| QuestionOption {
                description: Some(format!("Long description {i} {}", "y".repeat(120))),
                label: format!("Choice {i}"),
            })
            .collect(),
        text: "z".repeat(4_000),
    });
    let sent = push(
        Sealed::new(&asked, COMPUTER.to_owned(), 1),
        &asked.tag,
        fixed_seal,
    )
    .unwrap();
    assert!(sent.body.len() <= MAX_PAYLOAD, "{}", sent.body.len());
    let opened: Sealed =
        serde_json::from_slice(&open(json(&sent.body)["sealed"].as_str().unwrap())).unwrap();
    // Notification body and first four action buttons survive intact.
    assert_eq!(opened.body, asked.body);
    let opened_perm = opened.permission.as_ref().unwrap();
    assert_eq!(opened_perm.title, "");
    assert_eq!(opened_perm.question, None);
    assert_eq!(opened_perm.options.len(), MAX_OPTIONS);
}

/// `Fixtures/notify/question.json`: a structured question with choices,
/// sealed as the phone opens it. `HERDR_UPDATE_FIXTURES=1` rewrites it.
#[test]
fn the_structured_question_fixture_opens_to_its_plaintext() {
    let asked = Notification {
        body: "Which storage backend should we use?".to_owned(),
        permission: Some(Permission {
            guest: None,
            call_id: None,
            id: PermissionId(12),
            options: vec![
                option("answer-0", PermissionKind::AllowOnce, "SQLite"),
                option("answer-1", PermissionKind::AllowOnce, "Postgres"),
                option("reject", PermissionKind::RejectOnce, "Answer in the chat"),
            ],
            question: Some(Question {
                header: Some("Storage".to_owned()),
                multiple: true,
                options: vec![
                    QuestionOption {
                        description: Some("Single local file, zero setup.".to_owned()),
                        label: "SQLite".to_owned(),
                    },
                    QuestionOption {
                        description: Some("Shared across machines.".to_owned()),
                        label: "Postgres".to_owned(),
                    },
                ],
                text: "Which storage backend should we use?".to_owned(),
            }),
            title: "Which storage backend should we use?".to_owned(),
        }),
        ..question()
    };
    let sealed = Sealed::new(&asked, COMPUTER.to_owned(), 1);
    let sent = push(sealed.clone(), "chat-w1:p2", fixed_seal).unwrap();
    let text = String::from_utf8(sent.body.clone()).unwrap();
    assert!(!text.contains("SQLite"));
    let fixture = json!({
        "device_private_key": URL_SAFE_NO_PAD.encode(device().to_bytes()),
        "plaintext": sealed,
        "apns": json(&sent.body),
    });
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
        "../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/notify/question.json",
    );
    if std::env::var_os("HERDR_UPDATE_FIXTURES").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = format!("{}\n", serde_json::to_string_pretty(&fixture).unwrap());
        std::fs::write(&path, text).unwrap();
    }
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        fixture,
        expected,
        "{} is out of date; run with HERDR_UPDATE_FIXTURES=1",
        path.display()
    );
    let opened = open(expected["apns"]["sealed"].as_str().unwrap());
    assert_eq!(opened, serde_json::to_vec(&sealed).unwrap());
}
