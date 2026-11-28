//! `enroll` and `revoke`, which Sheprd on another computer runs here over
//! SSH: their command lines, and the daemon's answer over its control
//! socket.

use super::*;
use crate::{
    control::{
        DeviceId, Request, Response,
        hosts::{Enroll, HostRevoke, MAX_ORIGINS},
    },
    tls::Names,
};
use std::net::{Ipv4Addr, Ipv6Addr};

#[test]
fn enroll_and_revoke_take_an_optional_state_directory() {
    assert_eq!(
        parse(args(&["enroll"])).unwrap(),
        Invocation::Enroll { state_dir: None }
    );
    assert_eq!(
        parse(args(&["enroll", "--state-dir", "/tmp/remote"])).unwrap(),
        Invocation::Enroll {
            state_dir: Some(PathBuf::from("/tmp/remote"))
        }
    );
    assert_eq!(
        parse(args(&["revoke", "--device", "d1"])).unwrap(),
        Invocation::Revoke {
            state_dir: None,
            device: "d1".into()
        }
    );
    assert_eq!(
        parse(args(&["revoke"])).unwrap_err(),
        ParseError::Missing("--device")
    );
    assert_eq!(
        parse(args(&["revoke", "--device", ""])).unwrap_err(),
        ParseError::Value { option: "--device" }
    );
    // `--device` belongs to revoke alone.
    assert_eq!(
        parse(args(&["enroll", "--device", "d1"])).unwrap_err(),
        ParseError::Unknown("--device".into())
    );
}

#[test]
fn tags_read_or_take_an_offer() {
    assert_eq!(
        parse(args(&["tags"])).unwrap(),
        Invocation::Tags {
            state_dir: None,
            offer: false,
        }
    );
    assert_eq!(
        parse(args(&["tags", "--offer", "--state-dir", "/s"])).unwrap(),
        Invocation::Tags {
            state_dir: Some("/s".into()),
            offer: true,
        }
    );
    assert!(parse(args(&["tags", "--nope"])).is_err());
}

#[test]
fn shortcuts_read_or_take_an_offer() {
    assert_eq!(
        parse(args(&["shortcuts", "--offer", "--state-dir", "/s"])).unwrap(),
        Invocation::Shortcuts {
            state_dir: Some("/s".into()),
            offer: true,
        }
    );
    assert_eq!(
        parse(args(&["shortcuts", "--help"])).unwrap(),
        Invocation::Help
    );
    assert!(parse(args(&["shortcuts", "--nope"])).is_err());
}

#[test]
fn the_daemon_enrolls_a_phone_and_says_where_it_answers() {
    let dir = tempfile::tempdir().unwrap();
    let state = web::tests::state(dir.path());
    let (stop, _) = watch::channel(false);
    let key = p256::ecdsa::SigningKey::from_slice(&[7; 32]).unwrap();
    let public_key = crate::auth::encode(key.verifying_key().to_sec1_point(false).as_bytes());
    let response = control::answer(
        &state,
        &stop,
        Request::Enroll(Enroll {
            name: "iPhone".into(),
            public_key,
            via: "MacBook Pro".into(),
            replace: None,
        }),
    );
    let Response::Enrolled(enrolled) = response else {
        panic!("not enrolled: {response:?}");
    };
    assert_eq!(enrolled.computer, state.computer);
    assert_eq!(enrolled.fingerprint, state.fingerprint);
    assert_eq!(enrolled.origins, ranked(&state));
    let Response::Devices { devices } = control::answer(&state, &stop, Request::Devices) else {
        panic!("no devices");
    };
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].id, enrolled.device);
    assert_eq!(devices[0].via.as_deref(), Some("MacBook Pro"));
    // A bad key is refused.
    assert!(matches!(
        control::answer(
            &state,
            &stop,
            Request::Enroll(Enroll {
                name: "iPhone".into(),
                public_key: "nope".into(),
                via: "MacBook Pro".into(),
                replace: None,
            })
        ),
        Response::Error { .. }
    ));
}

#[test]
fn an_enrolment_answer_stays_within_the_origins_sheprd_accepts() {
    let dir = tempfile::tempdir().unwrap();
    let state = web::tests::state(dir.path());
    // A Docker host: dozens of bridge addresses beside its Tailscale one.
    let tailscale = IpAddr::V6(Ipv6Addr::new(0xfd7a, 0x115c, 0xa1e0, 0, 0, 0, 0, 1));
    let bridges = (0..40).map(|n| IpAddr::V4(Ipv4Addr::new(172, 18, n, 1)));
    *state.names.write().unwrap() = Names::new(bridges.chain([tailscale]), Some("studio"));
    assert!(state.origins().len() > MAX_ORIGINS);
    let (stop, _) = watch::channel(false);
    let key = p256::ecdsa::SigningKey::from_slice(&[7; 32]).unwrap();
    let public_key = crate::auth::encode(key.verifying_key().to_sec1_point(false).as_bytes());
    let response = control::answer(
        &state,
        &stop,
        Request::Enroll(Enroll {
            name: "iPhone".into(),
            public_key,
            via: "MacBook Pro".into(),
            replace: None,
        }),
    );
    let Response::Enrolled(enrolled) = response else {
        panic!("not enrolled: {response:?}");
    };
    assert!(enrolled.valid(), "{} origins", enrolled.origins.len());
    assert_eq!(enrolled.origins.len(), MAX_ORIGINS);
    // The best-ranked origin is kept.
    assert_eq!(
        enrolled.origins[0],
        format!("https://[{tailscale}]:{}", state.port)
    );
    assert_eq!(enrolled.origins, ranked(&state)[..MAX_ORIGINS]);
}

/// Every origin `state` serves, best first, as a QR offers them.
fn ranked(state: &State) -> Vec<String> {
    let mut origins = state.origins();
    addresses::current(&mut origins);
    origins
}

#[test]
fn host_revocations_are_listed_and_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let state = web::tests::state(dir.path());
    let (stop, _) = watch::channel(false);
    let Response::HostRevokes { revokes } = control::answer(&state, &stop, Request::HostRevokes)
    else {
        panic!("no revokes");
    };
    assert!(revokes.is_empty());
    // Clearing one never owed is fine.
    assert_eq!(
        control::answer(
            &state,
            &stop,
            Request::HostRevoked(HostRevoke {
                host: crate::control::hosts::HostId("ssh:devbox".into()),
                device: DeviceId("d1".into()),
            })
        ),
        Response::Done
    );
}

#[test]
fn relays_read_or_take_an_offer() {
    assert_eq!(
        parse(args(&["relays", "--offer"])).unwrap(),
        Invocation::Relays {
            state_dir: None,
            offer: true,
        }
    );
    assert!(parse(args(&["relays", "--nope"])).is_err());
    assert!(USAGE.contains("relays [--offer]"));
}

#[test]
fn favorites_read_or_take_a_change() {
    assert_eq!(
        parse(args(&["favorites"])).unwrap(),
        Invocation::Favorites {
            state_dir: None,
            offer: false,
        }
    );
    assert_eq!(
        parse(args(&["favorites", "--offer", "--state-dir", "/s"])).unwrap(),
        Invocation::Favorites {
            state_dir: Some("/s".into()),
            offer: true,
        }
    );
    assert!(parse(args(&["favorites", "--nope"])).is_err());
}

#[test]
fn read_reads_or_takes_a_change() {
    assert_eq!(
        parse(args(&["read"])).unwrap(),
        Invocation::Read {
            state_dir: None,
            offer: false,
        }
    );
    assert_eq!(
        parse(args(&["read", "--offer", "--state-dir", "/s"])).unwrap(),
        Invocation::Read {
            state_dir: Some("/s".into()),
            offer: true,
        }
    );
    assert!(parse(args(&["read", "--nope"])).is_err());
    assert!(USAGE.contains("read [--offer]"));
}
