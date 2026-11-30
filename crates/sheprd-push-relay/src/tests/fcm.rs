//! Android Key Attestation, FCM handles, dual-platform routing, FCM HTTP v1
//! payload building & error mapping, and dual-platform secrets loading.

use super::*;
use crate::{
    Error, FcmToken, Platform, PushToken,
    attest::{AndroidVerifier, Error as AttestError, SecurityLevel},
    fcm::{FcmConfig, build_message, outcome},
    relay::{AndroidAttestRequest, Reply},
    serve::Secrets,
    web::{Source, router},
};
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use base64::engine::general_purpose::STANDARD;
use http_body_util::BodyExt as _;
use p256::{
    SecretKey,
    pkcs8::{EncodePrivateKey as _, LineEnding},
};
use rcgen::{
    BasicConstraints, CertificateParams, CustomExtension, DistinguishedName, DnType, IsCa,
    Issuer as CertIssuer, KeyPair, KeyUsagePurpose, PKCS_ECDSA_P256_SHA256, date_time_ymd,
};
use secrecy::ExposeSecret as _;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use std::{fs, net::SocketAddr, path::Path};
use tower::ServiceExt as _;
use x509_parser::{certificate::X509Certificate, prelude::FromDer as _};

const ANDROID_PKG: &str = "org.sheprd.remote";
const ANDROID_SIG: [u8; 32] = [0x42; 32];
const SAMPLE_FCM_TOKEN: &str =
    "dGhpcy1pcy1hLXJlYWwtZmNtLXRva2Vu:APA91bHun4MxP5egoKMwt2KZFBaFUH-1RYqx";

fn der_tlv(tag: &[u8], value: &[u8]) -> Vec<u8> {
    let mut out = Vec::from(tag);
    let len = value.len();
    if len < 128 {
        out.push(u8::try_from(len).unwrap());
    } else if len <= 0xff {
        out.push(0x81);
        out.push(u8::try_from(len).unwrap());
    } else {
        out.push(0x82);
        out.push(u8::try_from(len >> 8).unwrap());
        out.push(u8::try_from(len & 0xff).unwrap());
    }
    out.extend_from_slice(value);
    out
}

fn der_seq(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for p in parts {
        body.extend_from_slice(p);
    }
    der_tlv(&[0x30], &body)
}

fn der_set(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for p in parts {
        body.extend_from_slice(p);
    }
    der_tlv(&[0x31], &body)
}

fn der_int(val: u8) -> Vec<u8> {
    der_tlv(&[0x02], &[val])
}

fn der_enum(val: u8) -> Vec<u8> {
    der_tlv(&[0x0a], &[val])
}

fn der_octets(bytes: &[u8]) -> Vec<u8> {
    der_tlv(&[0x04], bytes)
}

/// Encodes an Android Key Attestation `KeyDescription` extension value.
fn key_description_der(
    security_level: u8,
    challenge_hash: &[u8],
    package_name: &str,
    sig_digest: &[u8],
) -> Vec<u8> {
    let pkg_info = der_seq(&[der_octets(package_name.as_bytes()), der_int(1)]);
    let app_id = der_seq(&[der_set(&[pkg_info]), der_set(&[der_octets(sig_digest)])]);
    // Context-specific constructed tag [709]: 0xbf 0x85 0x45
    let tag_709 = der_tlv(&[0xbf, 0x85, 0x45], &der_octets(&app_id));
    let software_enforced = der_seq(&[tag_709]);
    let tee_enforced = der_seq(&[]);
    der_seq(&[
        der_int(100), // KeyMint 1.0
        der_enum(security_level),
        der_int(100),
        der_enum(security_level),
        der_octets(challenge_hash),
        der_octets(&[]),
        software_enforced,
        tee_enforced,
    ])
}

struct AndroidPki {
    root_der: Vec<u8>,
    root_pem: String,
    intermediate_der: Vec<u8>,
    intermediate_key: KeyPair,
    intermediate_params: CertificateParams,
}

impl AndroidPki {
    fn new() -> Self {
        let valid_from = date_time_ymd(2026, 1, 1);
        let valid_until = date_time_ymd(2027, 1, 1);

        let root_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut root_params = CertificateParams::default();
        root_params.is_ca = IsCa::Ca(BasicConstraints::Constrained(1));
        root_params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        root_params.distinguished_name = DistinguishedName::new();
        root_params
            .distinguished_name
            .push(DnType::CommonName, "Test Android Root");
        root_params.not_before = valid_from;
        root_params.not_after = valid_until;
        let root_cert = root_params.self_signed(&root_key).unwrap();
        let root_issuer = CertIssuer::from_params(&root_params, &root_key);

        let int_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut int_params = CertificateParams::default();
        int_params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        int_params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        int_params.distinguished_name = DistinguishedName::new();
        int_params
            .distinguished_name
            .push(DnType::CommonName, "Test Android Batch CA");
        int_params.not_before = valid_from;
        int_params.not_after = valid_until;
        let int_cert = int_params.signed_by(&int_key, &root_issuer).unwrap();

        Self {
            root_der: root_cert.der().to_vec(),
            root_pem: root_cert.pem(),
            intermediate_der: int_cert.der().to_vec(),
            intermediate_key: int_key,
            intermediate_params: int_params,
        }
    }

    fn verifier(&self, allow_software: bool) -> AndroidVerifier {
        AndroidVerifier::new(
            ANDROID_PKG.to_owned(),
            vec![ANDROID_SIG],
            vec![self.root_der.clone()],
            allow_software,
        )
    }

    fn attest_chain(
        &self,
        security_level: u8,
        challenge: &str,
        package_name: &str,
        sig_digest: &[u8],
    ) -> (Vec<Vec<u8>>, [u8; 32]) {
        let leaf_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut leaf_params = CertificateParams::default();
        leaf_params.is_ca = IsCa::NoCa;
        leaf_params.distinguished_name = DistinguishedName::new();
        leaf_params
            .distinguished_name
            .push(DnType::CommonName, "Android Keystore Key");
        leaf_params.not_before = date_time_ymd(2026, 1, 1);
        leaf_params.not_after = date_time_ymd(2027, 1, 1);

        let challenge_hash: [u8; 32] = Sha256::digest(challenge.as_bytes()).into();
        let ext = CustomExtension::from_oid_content(
            &[1, 3, 6, 1, 4, 1, 11_129, 2, 1, 17],
            key_description_der(security_level, &challenge_hash, package_name, sig_digest),
        );
        leaf_params.custom_extensions.push(ext);

        let issuer = CertIssuer::from_params(&self.intermediate_params, &self.intermediate_key);
        let leaf = leaf_params.signed_by(&leaf_key, &issuer).unwrap();
        let leaf_der = leaf.der().to_vec();
        let (_, parsed) = X509Certificate::from_der(&leaf_der).unwrap();
        let pub_bytes = parsed.public_key().subject_public_key.data.as_ref();
        let key_id: [u8; 32] = Sha256::digest(pub_bytes).into();
        (
            vec![
                leaf_der,
                self.intermediate_der.clone(),
                self.root_der.clone(),
            ],
            key_id,
        )
    }
}

fn fcm_handle(credential: &str, kind: &str, id: &str, token: &str) -> String {
    seal_to(
        &relay_key(),
        &json!({
            "credential": credential,
            "id": id,
            "kind": kind,
            "platform": "fcm",
            "token": token,
        }),
        seal::HANDLE_INFO,
    )
}

#[test]
fn fcm_handle_opens_and_rejects_bad_tokens() {
    let credential = issuer().issue_for(PHONE, Platform::Fcm, Host::Production, NOW_S);
    let id = "11".repeat(16);
    let handle_text = fcm_handle(&credential, "alert", &id, SAMPLE_FCM_TOKEN);
    let opened = Keyring::new(relay_key(), None).open(&handle_text).unwrap();
    assert_eq!(opened.platform, Platform::Fcm);
    assert_eq!(opened.id, id);
    assert_eq!(
        opened.token,
        PushToken::Fcm(FcmToken::parse(SAMPLE_FCM_TOKEN).unwrap())
    );
    // Debug must redact the FCM token.
    let debug = format!("{:?}", opened.token);
    assert!(!debug.contains(SAMPLE_FCM_TOKEN));

    // Short or whitespace FCM tokens are refused.
    for bad in [
        "short",
        "has space inside token 123456",
        "ctrl\ncharacter12345",
    ] {
        let bad_handle = fcm_handle(&credential, "alert", &id, bad);
        assert!(Keyring::new(relay_key(), None).open(&bad_handle).is_none());
    }
}

#[tokio::test]
async fn dual_platform_routing_and_credential_isolation() {
    let fixture = fixture();
    let fcm_cred = issuer().issue_for(PHONE, Platform::Fcm, Host::Production, NOW_S);
    let apns_cred = issuer().issue_for(PHONE, Platform::Apns, Host::Production, NOW_S);
    let id = "22".repeat(16);

    // Valid FCM handle routes to FCM, not APNs.
    let good_fcm = fcm_handle(&fcm_cred, "alert", &id, SAMPLE_FCM_TOKEN);
    assert_eq!(
        fixture
            .relay
            .push(source(), request(good_fcm, PushType::Alert), NOW_MS)
            .await,
        Reply::Delivered
    );
    assert!(fixture.apple.sent().is_empty());
    assert_eq!(fixture.apple.fcm_sent().len(), 1);
    assert_eq!(
        fixture.apple.fcm_sent()[0].0.expose_secret(),
        SAMPLE_FCM_TOKEN
    );

    // Valid APNs handle routes to APNs, not FCM.
    let good_apns = handle(PHONE, "alert", 3);
    assert_eq!(
        fixture
            .relay
            .push(source(), request(good_apns, PushType::Alert), NOW_MS)
            .await,
        Reply::Delivered
    );
    assert_eq!(fixture.apple.sent().len(), 1);
    assert_eq!(fixture.apple.fcm_sent().len(), 1);

    // Cross-platform credential misuse is refused: APNs credential in FCM handle.
    let stolen_to_fcm = fcm_handle(&apns_cred, "alert", &"33".repeat(16), SAMPLE_FCM_TOKEN);
    assert_eq!(
        fixture
            .relay
            .push(source(), request(stolen_to_fcm, PushType::Alert), NOW_MS)
            .await,
        Reply::Refused
    );

    // FCM credential in APNs handle is also refused.
    let stolen_to_apns = handle_with(&fcm_cred, "alert", &"44".repeat(16), 9);
    assert_eq!(
        fixture
            .relay
            .push(source(), request(stolen_to_apns, PushType::Alert), NOW_MS)
            .await,
        Reply::Refused
    );

    // FCM outcomes map accurately, including FCM rate limit counter.
    fixture.apple.answer_fcm(Ok(Outcome::Gone));
    let gone_handle = fcm_handle(&fcm_cred, "alert", &"55".repeat(16), SAMPLE_FCM_TOKEN);
    assert_eq!(
        fixture
            .relay
            .push(source(), request(gone_handle, PushType::Alert), NOW_MS)
            .await,
        Reply::Gone
    );
    fixture.apple.answer_fcm(Ok(Outcome::RateLimited));
    let limited_handle = fcm_handle(&fcm_cred, "alert", &"66".repeat(16), SAMPLE_FCM_TOKEN);
    assert_eq!(
        fixture
            .relay
            .push(source(), request(limited_handle, PushType::Alert), NOW_MS)
            .await,
        Reply::Limited
    );
    let metrics = fixture.relay.metrics().render(NOW_S);
    assert!(metrics.contains("sheprd_push_relay_push_platforms_total{platform=\"fcm\"} 3"));
    assert!(metrics.contains("sheprd_push_relay_push_platforms_total{platform=\"apns\"} 1"));
    assert!(metrics.contains("sheprd_push_relay_limited_total{limit=\"fcm\"} 1"));
}

#[test]
fn android_key_attestation_verifies_and_rejects_tampered_fields() {
    let pki = AndroidPki::new();
    let verifier = pki.verifier(false);
    let challenge = issuer().challenge(NOW_S).unwrap();
    let hash: [u8; 32] = Sha256::digest(challenge.as_bytes()).into();

    // Valid TEE (1) and StrongBox (2) chains succeed.
    for (level, expected) in [
        (1, SecurityLevel::TrustedEnvironment),
        (2, SecurityLevel::StrongBox),
    ] {
        let (chain, key_id) = pki.attest_chain(level, &challenge, ANDROID_PKG, &ANDROID_SIG);
        let attested = verifier.verify(&chain, &key_id, &hash, NOW_S).unwrap();
        assert_eq!(attested.security_level, expected);
    }

    // Software security level (0) is refused unless explicitly allowed.
    let (sw_chain, sw_key) = pki.attest_chain(0, &challenge, ANDROID_PKG, &ANDROID_SIG);
    assert_eq!(
        verifier.verify(&sw_chain, &sw_key, &hash, NOW_S),
        Err(AttestError::SecurityLevel)
    );
    assert_eq!(
        pki.verifier(true)
            .verify(&sw_chain, &sw_key, &hash, NOW_S)
            .unwrap()
            .security_level,
        SecurityLevel::Software
    );

    // Wrong challenge -> Nonce error.
    let (chain, key_id) = pki.attest_chain(1, "other-challenge", ANDROID_PKG, &ANDROID_SIG);
    assert_eq!(
        verifier.verify(&chain, &key_id, &hash, NOW_S),
        Err(AttestError::Nonce)
    );

    // Wrong package name -> App error.
    let (chain, key_id) = pki.attest_chain(1, &challenge, "com.evil.clone", &ANDROID_SIG);
    assert_eq!(
        verifier.verify(&chain, &key_id, &hash, NOW_S),
        Err(AttestError::App)
    );

    // Wrong APK signing digest -> App error.
    let (chain, key_id) = pki.attest_chain(1, &challenge, ANDROID_PKG, &[0x99; 32]);
    assert_eq!(
        verifier.verify(&chain, &key_id, &hash, NOW_S),
        Err(AttestError::App)
    );

    // Empty signer list must refuse every attestation (never treat empty as wildcard).
    let empty_sig_verifier = AndroidVerifier::new(
        ANDROID_PKG.to_owned(),
        Vec::new(),
        vec![pki.root_der.clone()],
        false,
    );
    let (chain, key_id) = pki.attest_chain(1, &challenge, ANDROID_PKG, &ANDROID_SIG);
    assert_eq!(
        empty_sig_verifier.verify(&chain, &key_id, &hash, NOW_S),
        Err(AttestError::App)
    );

    // Wrong key_id -> Key error.
    let (chain, _) = pki.attest_chain(1, &challenge, ANDROID_PKG, &ANDROID_SIG);
    assert_eq!(
        verifier.verify(&chain, &[0x77; 32], &hash, NOW_S),
        Err(AttestError::Key)
    );

    // Untrusted root -> Chain error.
    let other_pki = AndroidPki::new();
    let (other_chain, other_key) = other_pki.attest_chain(1, &challenge, ANDROID_PKG, &ANDROID_SIG);
    assert_eq!(
        verifier.verify(&other_chain, &other_key, &hash, NOW_S),
        Err(AttestError::Chain)
    );
}

#[tokio::test]
async fn android_attest_endpoint_issues_credential_that_delivers_fcm_push() {
    let pki = AndroidPki::new();
    let store = Memory::default();
    let apple = Apple::default();
    let relay = Relay::new(
        apple.clone(),
        Host::Production,
        issuer(),
        Keyring::new(relay_key(), None),
        store,
        Rates::default(),
        Verifier::apple(APP_ID),
    )
    .with_android(pki.verifier(false));

    // Issue challenge + attest over Relay methods directly (fixed NOW_MS).
    let challenge = relay.challenge(source(), NOW_MS).unwrap();
    let (chain, key_id) = pki.attest_chain(2, &challenge, ANDROID_PKG, &ANDROID_SIG);
    let req = AndroidAttestRequest {
        certificates: chain.iter().map(|c| STANDARD.encode(c)).collect(),
        challenge: challenge.clone(),
        key_id: STANDARD.encode(key_id),
    };
    let issued = relay.attest_android(source(), &req, NOW_MS).unwrap();

    // Replay of spent challenge is refused.
    assert_eq!(
        relay.attest_android(source(), &req, NOW_MS),
        Err(Reply::Refused)
    );

    // Seal a handle with the issued Android credential & relay key, then push!
    let handle_text = fcm_handle(
        &issued.credential,
        "alert",
        &"aa".repeat(16),
        SAMPLE_FCM_TOKEN,
    );
    assert_eq!(
        relay
            .push(source(), request(handle_text, PushType::Alert), NOW_MS)
            .await,
        Reply::Delivered
    );
    assert_eq!(apple.fcm_sent().len(), 1);

    // Also verify the HTTP route `/v1/attest/android` is wired (bad body -> 400).
    let app = router(relay, Source::Peer, None);
    let mut http_req = Request::post("/v1/attest/android")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let peer: SocketAddr = "203.0.113.9:4000".parse().unwrap();
    http_req.extensions_mut().insert(ConnectInfo(peer));
    let response = app.oneshot(http_req).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body.as_ref(), br#"{"outcome":"invalid"}"#);
}

#[test]
fn fcm_message_building_and_error_mapping() {
    let token = FcmToken::parse(SAMPLE_FCM_TOKEN).unwrap();
    // Alert payload: extracts "sealed", drops static iOS aps cover.
    let alert_push = Push {
        body:
            br#"{"aps":{"alert":{"title":"Sheprd","body":"New activity"}},"sealed":"CIPHERTEXT"}"#
                .to_vec(),
        collapse_id: Some("scope-pane".to_owned()),
        priority: Priority::High,
        push_type: PushType::Alert,
    };
    let built: Value =
        serde_json::from_slice(&build_message(&token, &alert_push).unwrap()).unwrap();
    assert_eq!(built["message"]["token"], SAMPLE_FCM_TOKEN);
    assert_eq!(built["message"]["data"]["sealed"], "CIPHERTEXT");
    assert!(built["message"]["data"]["payload"].is_null());
    assert_eq!(built["message"]["data"]["push_type"], "alert");
    assert_eq!(built["message"]["android"]["priority"], "HIGH");
    assert_eq!(built["message"]["android"]["collapse_key"], "scope-pane");

    // LiveActivity payload: forwards JSON in data.payload.
    let live_push = Push {
        body: br#"{"aps":{"event":"update","content-state":{"sealed":"LIVE_CT"}}}"#.to_vec(),
        collapse_id: None,
        priority: Priority::Low,
        push_type: PushType::LiveActivity,
    };
    let built: Value = serde_json::from_slice(&build_message(&token, &live_push).unwrap()).unwrap();
    assert!(built["message"]["data"]["sealed"].is_null());
    assert!(
        built["message"]["data"]["payload"]
            .as_str()
            .unwrap()
            .contains("LIVE_CT")
    );
    assert_eq!(built["message"]["android"]["priority"], "NORMAL");

    // Error mapping
    assert_eq!(outcome(200, b"{}"), Outcome::Delivered);
    assert_eq!(
        outcome(
            404,
            br#"{"error":{"code":404,"status":"NOT_FOUND","details":[{"errorCode":"UNREGISTERED"}]}}"#
        ),
        Outcome::Gone
    );
    assert_eq!(
        outcome(
            403,
            br#"{"error":{"code":403,"status":"PERMISSION_DENIED","details":[{"errorCode":"SENDER_ID_MISMATCH"}]}}"#
        ),
        Outcome::Gone
    );
    assert_eq!(
        outcome(
            429,
            br#"{"error":{"code":429,"status":"RESOURCE_EXHAUSTED","details":[{"errorCode":"QUOTA_EXCEEDED"}]}}"#
        ),
        Outcome::RateLimited
    );
    assert_eq!(
        outcome(401, br#"{"error":{"code":401,"status":"UNAUTHENTICATED"}}"#),
        Outcome::Rejected {
            reason: Some("UNAUTHENTICATED".to_owned()),
            status: 403
        }
    );
}

/// Throwaway RSA-2048 PKCS#8 private key generated strictly for unit tests.
const TEST_RSA_PKCS8_PEM: &str = "\
-----BEGIN PRIVATE KEY-----
MIIEvwIBADANBgkqhkiG9w0BAQEFAASCBKkwggSlAgEAAoIBAQC7+RVvggXXIN7r
elANTxNaxd0hb4lgKAOyqnZalfxrmBajBO9KfGbar7Ya/h/IdR/PHeqNJQpmiJ/q
eu8JkWAAHWjnZJeCWxd6AB8htXk6Qd6EZlntHoQEMnFiA+kyKBSGBw96epUrsw/E
zKfvXthOZeDuLb9Yyf+5zbKDb0xF9EXpNVuniiHTLgqmviFMtAkZHXyTN1qHtvNn
cQwiHCG1jIr9Qb5tp1AcH8g0+yz/fTZFKjfII8UakrjV1SePIN+/LoTea5qomgAu
fZ4G/7VcwWH+hgLlNkDZ8YEAAMJY7NBqke+V+teF5lUXNpmV2VRfjjttKzGZnrLk
l0tX9CDvAgMBAAECggEAExE5/z98B9hHPzFUiSJnebKOyEilRueNhyRAcNbnAyOr
JCp+JXBHX1Ep5+9gL6LQhl9n/pzubaaCkN6bJxLOifnHEuBtd/p1Kq8ezqS3C9We
VJAso19lj9Fta+kD+3j8//gbtgD/ka5jtUL3Q/zlydS5bh+eLyD/u4wQhWxBmz92
Tuyh81pFu4PBDQEFQldoHQfq1DiKwpPGXuPGIOayAf3D0Su8BjtvE4RMFqpgDUow
1RTTJMTsqwXR38LWH64f2ZG6pXWgodX6sHpMaE+HgSyzCMj2r6mzxyIXV55mp+ws
l2RqZY7I/LxuMfxMAHBeIXfpljWcXkpKsygiXdu1/QKBgQD7aVvgMXf38uNTLy+F
PdBVNMz828hwPxMlgkjLMS0cZNMo74s6UYq9aNsFm9d8nAv3kEKz5eMPQ729h2WQ
1yK8s2fZZshGUSNJXDewjP6yemDfSFMuYyGQ/R90SUju0gc9sFaKwW81MKxg0HZH
raLJHSr9PZB/6TgnJvf08cej2wKBgQC/Z1QAtwvC7LfHBwgZ4nABOfADnDgMG++s
zaenIwB7SUZo2lPRIpUrspSPI5lh/BAGWfW1t4s9dNI2h6BM5ZCSYv7TmVx0+Qx5
TiTAFVaG8uBnL1jnUJamZVBDXm8Iuio4kCD43Y/1TJ3NwGabmO9Wq0cLwqsLZIaS
ndOzvqUNfQKBgQDrJ2HzMfIHbhzoqoLlOqsJd4igniY9rxGGjPTvcUDDhR7o9B2i
37BId7Ic7eZBPGgJF9r8D3MwzOjFRMZgEooAPEJPW07KTowVyvaf4VE9uS+wySJc
igZUah2ok/9uue5h6fUYddNByhQBvhpT8voG6IxUL+hfa9HE9TMJ3bgg7wKBgQCy
KvAB/mH/X7SumrgKyEJ0kcb+xVNSykpvc7xFE4rmOE5HWjw9Z9CtrX0mRQAJOsZ7
8w+KyMDfQzhOtC8ehW7vJSGKPK7Y39+hp4EEIJi746fJxUQfhl/Fond1TplS6WBV
6KwYnL3dnCUkmp2o51KbPbJTmzD22Ot/3VRsc+FWTQKBgQDnB3RU2NjT7PVVGWYi
VRXsfwLsql0NHv4BMCOD+QyKtMPWkI5Qaf/Lkz7yne3J1aNQEkh5Y4s2YR9mwRdf
zGZ7nNHI5EVi7+7lOUBgSfKiQUVafPuqiKyaWpxD3+r2xSQPrzXsXs1s/OcbXUQ+
liR3FqIzaXkm9XBYmW/5WMKemA==
-----END PRIVATE KEY-----";

#[test]
fn secrets_load_supports_dual_apns_and_fcm_and_fcm_only() {
    let pki = AndroidPki::new();
    let rsa_pem = TEST_RSA_PKCS8_PEM;
    let p256_pem = SecretKey::from_slice(&[8; 32])
        .unwrap()
        .to_pkcs8_pem(LineEnding::LF)
        .unwrap()
        .to_string();

    let write_priv = |path: &Path, content: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    };

    let write_common = |dir: &Path| {
        write_priv(&dir.join("relay-key.pem"), &p256_pem);
        write_priv(&dir.join("credential-secret"), &"ab".repeat(32));
    };

    let write_fcm = |dir: &Path, sandbox: bool| {
        let sig_hex: String = ANDROID_SIG.iter().map(|b| format!("{b:02x}")).collect();
        write_priv(
            &dir.join("fcm/config.json"),
            &json!({
                "package_name": ANDROID_PKG,
                "signature_digests": [sig_hex],
                "sandbox": sandbox,
            })
            .to_string(),
        );
        write_priv(
            &dir.join("fcm/service-account.json"),
            &json!({
                "project_id": "sheprd-test",
                "client_email": "relay@sheprd-test.iam.gserviceaccount.com",
                "private_key": rsa_pem,
            })
            .to_string(),
        );
        write_priv(&dir.join("fcm/attestation-roots.pem"), &pki.root_pem);
    };

    let write_apns = |dir: &Path, sandbox: bool| {
        write_priv(
            &dir.join("apns/config.json"),
            &json!({
                "team_id": "ABCDE12345",
                "key_id": "XYZ9876543",
                "topic": "so.pen.herdr.remote",
                "sandbox": sandbox,
            })
            .to_string(),
        );
        write_priv(&dir.join("apns/AuthKey.p8"), &p256_pem);
    };

    // 1. FCM-only directory loads cleanly and signs a valid RS256 OAuth2 JWT!
    let dir = tempfile::tempdir().unwrap();
    write_common(dir.path());
    write_fcm(dir.path(), false);
    assert!(Secrets::load(dir.path()).is_ok());
    let fcm_cfg = FcmConfig::load(dir.path()).unwrap().unwrap();
    let jwt = fcm_cfg.service_account.assertion(NOW_S).unwrap();
    assert_eq!(jwt.split('.').count(), 3);

    // 2. Dual APNs + FCM with matching sandbox mode loads cleanly.
    let dir2 = tempfile::tempdir().unwrap();
    write_common(dir2.path());
    write_apns(dir2.path(), true);
    write_fcm(dir2.path(), true);
    assert!(Secrets::load(dir2.path()).is_ok());

    // 3. Dual APNs + FCM with mismatched sandbox mode is refused.
    let dir3 = tempfile::tempdir().unwrap();
    write_common(dir3.path());
    write_apns(dir3.path(), false);
    write_fcm(dir3.path(), true);
    assert!(matches!(
        Secrets::load(dir3.path()),
        Err(Error::EnvironmentMismatch)
    ));

    // 4. Empty signature_digests in fcm/config.json is refused.
    let dir4 = tempfile::tempdir().unwrap();
    write_common(dir4.path());
    write_fcm(dir4.path(), false);
    write_priv(
        &dir4.path().join("fcm/config.json"),
        &json!({
            "package_name": ANDROID_PKG,
            "signature_digests": [],
            "sandbox": false,
        })
        .to_string(),
    );
    assert!(matches!(
        Secrets::load(dir4.path()),
        Err(Error::Fcm(crate::fcm::Error::Config { .. }))
    ));
}
