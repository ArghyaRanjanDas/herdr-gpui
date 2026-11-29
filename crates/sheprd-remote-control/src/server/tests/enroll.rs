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

#[test]
fn an_enrolment_answer_keeps_tailscale_ipv4_ahead_of_many_private_addresses() {
    let dir = tempfile::tempdir().unwrap();
    let state = web::tests::state(dir.path());
    let tailscale = IpAddr::V4(Ipv4Addr::new(100, 64, 0, 3));
    let lan = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
    let bridges: Vec<IpAddr> = (0..40)
        .map(|n| IpAddr::V4(Ipv4Addr::new(172, 18, n, 1)))
        .collect();
    *state.names.write().unwrap() = Names::new(
        bridges.iter().copied().chain([lan, tailscale]),
        Some("studio"),
    );

    let unranked = state.origins();
    assert!(unranked.len() > MAX_ORIGINS);
    let tailscale_origin = format!("https://{tailscale}:{}", state.port);
    let lan_origin = format!("https://{lan}:{}", state.port);
    // Without interface-aware ranking, Names::origins() puts the 172.18.x.x
    // private addresses ahead of Tailscale IPv4 (CGNAT) and later LAN ranges,
    // so truncating to MAX_ORIGINS would drop both.
    assert!(!unranked[..MAX_ORIGINS].contains(&tailscale_origin));
    assert!(!unranked[..MAX_ORIGINS].contains(&lan_origin));

    let bridge_names: Vec<(String, IpAddr)> = bridges
        .iter()
        .enumerate()
        .map(|(n, ip)| (format!("br-{n}"), *ip))
        .collect();
    let interfaces: Vec<(&str, IpAddr)> = bridge_names
        .iter()
        .map(|(name, ip)| (name.as_str(), *ip))
        .chain([("en0", lan), ("tailscale0", tailscale)])
        .collect();
    let enrolled = control::enrolled(&state, DeviceId("d1".into()), &interfaces);
    assert!(enrolled.valid(), "{} origins", enrolled.origins.len());
    assert_eq!(enrolled.origins.len(), MAX_ORIGINS);
    assert_eq!(enrolled.origins[0], tailscale_origin);
    assert_eq!(enrolled.origins[1], lan_origin);

    // Even when none of the private addresses are identified as bridges,
    // Tailscale IPv4 still ranks ahead of all of them and survives truncation.
    let tailscale_only = [("tailscale0", tailscale)];
    let enrolled_plain = control::enrolled(&state, DeviceId("d1".into()), &tailscale_only);
    assert!(enrolled_plain.valid());
    assert_eq!(enrolled_plain.origins.len(), MAX_ORIGINS);
    assert_eq!(enrolled_plain.origins[0], tailscale_origin);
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
