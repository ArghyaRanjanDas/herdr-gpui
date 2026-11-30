//! The relay's decisions: every check a push or revocation passes, in order,
//! and the reply each gives. Pure of HTTP, with APNs and FCM behind [`Gateway`]
//! so tests can stand in for both.

use crate::{
    attest::{self, AndroidVerifier, Environment, KeyId, Verifier},
    credential::{Credential, DeviceId, Issuer, Spent},
    fcm::FcmSender,
    handle::{FcmToken, Handle, Keyring, Platform, PushToken},
    limit::{Limiter, Rates, source_key},
    metrics::{Attestation, Challenge, Limit, Metrics},
    store::{Memory, Revoked, Store},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use sheprd_apns::{DeviceToken, Host, MAX_PAYLOAD, Outcome, Priority, Push, PushType, Sender};
use sheprd_relay::labels;
use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, Mutex, PoisonError},
};

/// APNs's longest `apns-collapse-id` (and FCM's collapse_key bound).
const MAX_COLLAPSE_ID: usize = 64;
/// Maximum total base64 bytes accepted across an Android attestation chain.
const MAX_ANDROID_CHAIN_BYTES: usize = 24 * 1024;

/// Where pushes go: APNs and/or FCM, or a stand-in in tests.
pub trait Gateway: Send + Sync + 'static {
    fn post(
        &self,
        token: &DeviceToken,
        push: &Push,
        now_s: u64,
    ) -> impl Future<Output = sheprd_apns::Result<Outcome>> + Send;

    /// Sends a push to an Android FCM token. Gateways that only serve APNs
    /// return a 503 `FcmDisabled` rejection by default.
    fn post_fcm(
        &self,
        _token: &FcmToken,
        _push: &Push,
        _now_s: u64,
    ) -> impl Future<Output = crate::fcm::Result<Outcome>> + Send {
        async {
            Ok(Outcome::Rejected {
                reason: Some("FcmDisabled".to_owned()),
                status: 503,
            })
        }
    }
}

impl Gateway for Sender {
    async fn post(
        &self,
        token: &DeviceToken,
        push: &Push,
        now_s: u64,
    ) -> sheprd_apns::Result<Outcome> {
        Sender::post(self, token, push, now_s).await
    }
}

/// Routes APNs handles to Apple and FCM handles to Google, allowing a relay to
/// serve iOS only, Android only, or both simultaneously.
pub struct DualGateway {
    apns: Option<Sender>,
    fcm: Option<FcmSender>,
}

impl DualGateway {
    #[must_use]
    pub fn new(apns: Option<Sender>, fcm: Option<FcmSender>) -> Self {
        Self { apns, fcm }
    }
}

impl Gateway for DualGateway {
    async fn post(
        &self,
        token: &DeviceToken,
        push: &Push,
        now_s: u64,
    ) -> sheprd_apns::Result<Outcome> {
        match &self.apns {
            Some(sender) => sender.post(token, push, now_s).await,
            None => Ok(Outcome::Rejected {
                reason: Some("ApnsDisabled".to_owned()),
                status: 503,
            }),
        }
    }

    async fn post_fcm(
        &self,
        token: &FcmToken,
        push: &Push,
        now_s: u64,
    ) -> crate::fcm::Result<Outcome> {
        match &self.fcm {
            Some(sender) => sender.post(token, push, now_s).await,
            None => Ok(Outcome::Rejected {
                reason: Some("FcmDisabled".to_owned()),
                status: 503,
            }),
        }
    }
}

/// `POST /v1/push`. It has no topic or host: the relay sets both.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapse_id: Option<String>,
    pub handle: SecretString,
    /// The APNs payload as JSON text.
    pub payload: String,
    pub priority: Priority,
    pub push_type: PushType,
}

/// `POST /v1/revoke`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevokeRequest {
    pub handle: SecretString,
}

/// `POST /v1/attest`, as `DCAppAttestService` gives its parts: the key id
/// and attestation in standard base64, and the challenge as the relay sent
/// it, whose SHA-256 is the attestation's client data hash.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttestRequest {
    pub attestation: String,
    pub challenge: String,
    pub key_id: String,
}

/// `POST /v1/attest/android`, as Android Keystore Key Attestation gives its
/// parts: the X.509 certificate chain in standard base64 (leaf first), the
/// challenge as the relay sent it (whose SHA-256 is `attestationChallenge`),
/// and the key id (`SHA-256(uncompressed P-256 public key)` in standard base64).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AndroidAttestRequest {
    pub certificates: Vec<String>,
    pub challenge: String,
    pub key_id: String,
}

/// What an attested phone gets: a credential for its handles, and the key
/// to seal them to.
#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Issued {
    pub credential: String,
    pub expires_s: u64,
    /// The id handles name the key by, before their `.`.
    pub relay_key_id: String,
    /// The relay's public key, an uncompressed SEC1 point in base64url.
    pub relay_key: String,
}

/// The longest attestation body field: an attestation is about 5,900 bytes,
/// 7,900 in base64.
const MAX_ATTESTATION: usize = 12 * 1024;

labels! {
    /// What a caller is told. `Refused` covers every bad handle alike, so a
    /// caller learns nothing about why. Each label is its wire name too.
    #[derive(Serialize)]
    #[serde(rename_all = "snake_case")]
    Reply {
        Delivered => "delivered",
        /// The credential ran out: the phone must renew it. Keep the
        /// handle's place, since a new one will come.
        Expired => "expired",
        /// The handle will never work again: the daemon forgets it.
        Gone => "gone",
        /// The request is malformed.
        Invalid => "invalid",
        Limited => "limited",
        Refused => "refused",
        Revoked => "revoked",
        /// The relay or APNs cannot take it now. Not worth queueing.
        Unavailable => "unavailable",
    }
}

struct Limits {
    attest: Limiter<IpAddr>,
    device: Limiter<DeviceId>,
    handle: Limiter<String>,
    revoke: Limiter<DeviceId>,
    source: Limiter<IpAddr>,
    spent: Spent,
}

/// One relay instance serves one push environment (production or sandbox)
/// for APNs, FCM, or both.
pub struct Relay<G, S = Memory> {
    android: Option<AndroidVerifier>,
    attestations: Option<Verifier>,
    environment: Host,
    gateway: G,
    issuer: Issuer,
    keys: Keyring,
    limits: Mutex<Limits>,
    metrics: Arc<Metrics>,
    store: S,
    shared: super::shared::Groups,
}

impl<G: Gateway, S: Store> Relay<G, S> {
    #[must_use]
    pub fn new(
        gateway: G,
        environment: Host,
        issuer: Issuer,
        keys: Keyring,
        store: S,
        rates: Rates,
        attestations: Verifier,
    ) -> Self {
        Self::with_verifiers(
            gateway,
            environment,
            issuer,
            keys,
            store,
            rates,
            Some(attestations),
            None,
        )
    }

    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn with_verifiers(
        gateway: G,
        environment: Host,
        issuer: Issuer,
        keys: Keyring,
        store: S,
        rates: Rates,
        attestations: Option<Verifier>,
        android: Option<AndroidVerifier>,
    ) -> Self {
        Self {
            android,
            attestations,
            environment,
            gateway,
            issuer,
            keys,
            limits: Mutex::new(Limits {
                attest: Limiter::new(rates.attest),
                device: Limiter::new(rates.device),
                handle: Limiter::new(rates.handle),
                revoke: Limiter::new(rates.revoke),
                source: Limiter::new(rates.source),
                spent: Spent::default(),
            }),
            metrics: Arc::default(),
            shared: Default::default(),
            store,
        }
    }

    /// Attaches an Android Key Attestation verifier to this relay.
    #[must_use]
    pub fn with_android(mut self, android: AndroidVerifier) -> Self {
        self.android = Some(android);
        self
    }

    fn limits(&self) -> std::sync::MutexGuard<'_, Limits> {
        self.limits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the relay has counted, for `/metrics` and the dashboard.
    #[must_use]
    pub fn metrics(&self) -> &Arc<Metrics> {
        &self.metrics
    }

    /// The APNs environment this relay serves.
    #[must_use]
    pub fn environment(&self) -> Host {
        self.environment
    }

    /// Whether a limit refused the request, counting the one that did.
    fn refused(&self, limit: Option<Limit>) -> bool {
        limit
            .inspect(|limit| self.metrics.limited(*limit))
            .is_some()
    }

    /// Before any cryptography, so a flood of junk costs no key agreement.
    pub fn source_allowed(&self, source: IpAddr, now_ms: u64) -> bool {
        let allowed = self.limits().source.allow(source_key(source), now_ms);
        !self.refused((!allowed).then_some(Limit::Source))
    }

    /// Whether `source` may ask for a challenge or attest now. Both spend
    /// the general limit too.
    fn attest_allowed(&self, source: IpAddr, now_ms: u64) -> bool {
        let refused = {
            let mut limits = self.limits();
            let key = source_key(source);
            if !limits.source.allow(key, now_ms) {
                Some(Limit::Source)
            } else if !limits.attest.allow(key, now_ms) {
                Some(Limit::Attest)
            } else {
                None
            }
        };
        !self.refused(refused)
    }

    /// A challenge for a phone at `source` to attest over.
    pub fn challenge(&self, source: IpAddr, now_ms: u64) -> Result<String, Reply> {
        let challenge = if self.attest_allowed(source, now_ms) {
            self.issuer.challenge(now_ms / 1000).map_err(|error| {
                tracing::error!(%error, "could not make a challenge");
                Reply::Unavailable
            })
        } else {
            Err(Reply::Limited)
        };
        self.metrics.challenge(match challenge {
            Ok(_) => Challenge::Issued,
            Err(reply) => Challenge::from(reply),
        });
        challenge
    }

    /// A credential for a key App Attest vouches for, made over one of this
    /// relay's challenges, once, by a build for this relay's APNs
    /// environment: Xcode builds attest in development and push through the
    /// sandbox.
    pub fn attest(
        &self,
        source: IpAddr,
        request: &AttestRequest,
        now_ms: u64,
    ) -> Result<Issued, Reply> {
        let issued = self.attested(source, request, now_ms);
        self.metrics.attestation(match issued {
            Ok(_) => Attestation::Issued,
            Err(reply) => Attestation::from(reply),
        });
        issued
    }

    fn attested(
        &self,
        source: IpAddr,
        request: &AttestRequest,
        now_ms: u64,
    ) -> Result<Issued, Reply> {
        if !self.attest_allowed(source, now_ms) {
            return Err(Reply::Limited);
        }
        let now_s = now_ms / 1000;
        if request.attestation.len() > MAX_ATTESTATION {
            return Err(Reply::Invalid);
        }
        let (Ok(attestation), Ok(key_id)) = (
            STANDARD.decode(&request.attestation),
            STANDARD.decode(&request.key_id),
        ) else {
            return Err(Reply::Invalid);
        };
        let Ok(key_id) = KeyId::try_from(key_id) else {
            return Err(Reply::Invalid);
        };
        if !self.issuer.check_challenge(&request.challenge, now_s) {
            return Err(Reply::Refused);
        }
        let verifier = self.attestations.as_ref().ok_or(Reply::Unavailable)?;
        let client_data_hash: [u8; 32] = Sha256::digest(&request.challenge).into();
        let attested = verifier
            .verify(&attestation, &key_id, &client_data_hash, now_s)
            .map_err(|error: attest::Error| {
                // A fixed reason, safe to log: no key, token, or address.
                tracing::info!(%error, "refused an attestation");
                Reply::Refused
            })?;
        let expected = match self.environment {
            Host::Production => Environment::Production,
            Host::Sandbox => Environment::Development,
        };
        if attested.environment != expected {
            return Err(Reply::Refused);
        }
        // Last, once the attestation is good, so a bad one spends nothing.
        if !self.limits().spent.spend(&request.challenge, now_s) {
            return Err(Reply::Refused);
        }
        let (relay_key_id, relay_key) = self.keys.current().ok_or(Reply::Unavailable)?;
        let device = self.issuer.device(&key_id);
        self.metrics.attested(&device);
        Ok(Issued {
            credential: self.issuer.issue(device, self.environment, now_s),
            expires_s: now_s + crate::credential::LIFETIME_S,
            relay_key_id,
            relay_key,
        })
    }

    /// A credential for an Android Keystore attested P-256 key, made over one
    /// of this relay's challenges, once.
    pub fn attest_android(
        &self,
        source: IpAddr,
        request: &AndroidAttestRequest,
        now_ms: u64,
    ) -> Result<Issued, Reply> {
        let issued = self.attested_android(source, request, now_ms);
        self.metrics.attestation(match issued {
            Ok(_) => Attestation::Issued,
            Err(reply) => Attestation::from(reply),
        });
        issued
    }

    fn attested_android(
        &self,
        source: IpAddr,
        request: &AndroidAttestRequest,
        now_ms: u64,
    ) -> Result<Issued, Reply> {
        if !self.attest_allowed(source, now_ms) {
            return Err(Reply::Limited);
        }
        let now_s = now_ms / 1000;
        let verifier = self.android.as_ref().ok_or(Reply::Unavailable)?;
        if !(attest::android::MIN_CHAIN..=attest::android::MAX_CHAIN)
            .contains(&request.certificates.len())
        {
            return Err(Reply::Invalid);
        }
        let total_b64: usize = request.certificates.iter().map(String::len).sum();
        if total_b64 > MAX_ANDROID_CHAIN_BYTES {
            return Err(Reply::Invalid);
        }
        let Ok(key_id_bytes) = STANDARD.decode(&request.key_id) else {
            return Err(Reply::Invalid);
        };
        let Ok(key_id) = KeyId::try_from(key_id_bytes) else {
            return Err(Reply::Invalid);
        };
        let mut chain = Vec::with_capacity(request.certificates.len());
        for cert in &request.certificates {
            let Ok(der) = STANDARD.decode(cert) else {
                return Err(Reply::Invalid);
            };
            chain.push(der);
        }
        if !self.issuer.check_challenge(&request.challenge, now_s) {
            return Err(Reply::Refused);
        }
        let client_data_hash: [u8; 32] = Sha256::digest(&request.challenge).into();
        let _attested = verifier
            .verify(&chain, &key_id, &client_data_hash, now_s)
            .map_err(|error: attest::Error| {
                tracing::info!(%error, "refused an Android attestation");
                Reply::Refused
            })?;
        if !self.limits().spent.spend(&request.challenge, now_s) {
            return Err(Reply::Refused);
        }
        let (relay_key_id, relay_key) = self.keys.current().ok_or(Reply::Unavailable)?;
        let device = self.issuer.device_for(Platform::Fcm, &key_id);
        self.metrics.attested(&device);
        Ok(Issued {
            credential: self
                .issuer
                .issue_for(device, Platform::Fcm, self.environment, now_s),
            expires_s: now_s + crate::credential::LIFETIME_S,
            relay_key_id,
            relay_key,
        })
    }

    /// The opened handle and its credential, or the reply that ends the
    /// request. A revoked handle is checked by [`Self::push`] alone: revoking
    /// one twice should not fail.
    fn opened(&self, text: &str) -> Result<(Handle, Credential), Reply> {
        let handle = self.keys.open(text).ok_or(Reply::Refused)?;
        let credential = self
            .issuer
            .check(handle.credential.expose_secret())
            .filter(|credential| {
                credential.environment == self.environment && credential.platform == handle.platform
            })
            .ok_or(Reply::Refused)?;
        Ok((handle, credential))
    }

    /// Sends one push, at `now_ms`, for a caller at `source`.
    pub async fn push(&self, source: IpAddr, request: PushRequest, now_ms: u64) -> Reply {
        self.metrics.kind(request.push_type);
        let reply = self.send(source, request, now_ms).await;
        self.metrics.push(reply);
        reply
    }

    async fn send(&self, source: IpAddr, request: PushRequest, now_ms: u64) -> Reply {
        if !self.source_allowed(source, now_ms) {
            return Reply::Limited;
        }
        let (handle, credential) = match self.opened(request.handle.expose_secret()) {
            Ok(opened) => opened,
            Err(reply) => return reply,
        };
        let now_s = now_ms / 1000;
        if credential.expires_s <= now_s {
            return Reply::Expired;
        }
        match self.store.is_revoked(credential.device, &handle.id).await {
            Ok(false) => {}
            Ok(true) => return Reply::Gone,
            // A revocation that cannot be checked may be in force.
            Err(error) => {
                tracing::error!(%error, "could not check revocations");
                return Reply::Unavailable;
            }
        }
        if !handle.kind.allows(request.push_type) {
            return Reply::Refused;
        }
        if !valid_payload(&request.payload) || !valid_collapse_id(request.collapse_id.as_deref()) {
            return Reply::Invalid;
        }
        let refused = {
            let mut limits = self.limits();
            if !limits.device.allow(credential.device, now_ms) {
                Some(Limit::Device)
            } else if !limits.handle.allow(handle.id.clone(), now_ms) {
                Some(Limit::Handle)
            } else {
                None
            }
        };
        if self.refused(refused) {
            return Reply::Limited;
        }
        self.metrics.pushed(&credential.device, now_s);
        self.metrics.platform(handle.platform);
        if let (Some(group), Some(slot)) = (&handle.group, &handle.slot) {
            return self.shared_push(group, slot, &handle, request, now_s).await;
        }
        let push = Push {
            body: request.payload.into_bytes(),
            collapse_id: request.collapse_id,
            priority: request.priority,
            push_type: request.push_type,
        };
        self.deliver(&handle.token, &push, now_s).await
    }

    async fn deliver(&self, token: &PushToken, push: &Push, now_s: u64) -> Reply {
        match token {
            PushToken::Apns(token) => match self.gateway.post(token, push, now_s).await {
                Ok(Outcome::RateLimited) => {
                    self.metrics.limited(Limit::Apns);
                    Reply::Limited
                }
                Ok(outcome) => reply(Platform::Apns, outcome),
                Err(error) => {
                    tracing::warn!(%error, "could not reach APNs");
                    Reply::Unavailable
                }
            },
            PushToken::Fcm(token) => match self.gateway.post_fcm(token, push, now_s).await {
                Ok(Outcome::RateLimited) => {
                    self.metrics.limited(Limit::Fcm);
                    Reply::Limited
                }
                Ok(outcome) => reply(Platform::Fcm, outcome),
                Err(error) => {
                    tracing::warn!(%error, "could not reach FCM");
                    Reply::Unavailable
                }
            },
        }
    }

    async fn shared_push(
        &self,
        group: &str,
        slot: &str,
        handle: &Handle,
        request: PushRequest,
        now: u64,
    ) -> Reply {
        let Some(entry) = self.shared.entry(group, now) else {
            return Reply::Limited;
        };
        let mut card = entry.lock().await;
        let action = match handle.kind {
            crate::Kind::PushToStart => card.report(slot, &request.payload),
            crate::Kind::Activity => card.bind(slot, request.handle),
            crate::Kind::Alert => return Reply::Refused,
        };
        let start = match action {
            Ok(Some(start)) => start,
            Ok(None) => return Reply::Delivered,
            Err(reply) => return reply,
        };
        let bound;
        let target = if start {
            &handle.token
        } else {
            let Some(text) = &card.token else {
                return Reply::Delivered;
            };
            let Ok((opened, credential)) = self.opened(text.expose_secret()) else {
                return Reply::Refused;
            };
            if credential.expires_s <= now {
                return Reply::Expired;
            }
            match self.store.is_revoked(credential.device, &opened.id).await {
                Ok(false) => {}
                Ok(true) => return Reply::Refused,
                Err(_) => return Reply::Unavailable,
            }
            bound = opened;
            &bound.token
        };
        let push = match card.push(group, start, now) {
            Ok(push) => push,
            Err(reply) => return reply,
        };
        let result = self.deliver(target, &push, now).await;
        if result == Reply::Delivered {
            card.delivered(start);
        }
        // A gone activity token must never retire a host's start capability.
        if result == Reply::Gone && !start {
            card.lost_token();
            return Reply::Delivered;
        }
        result
    }

    /// Revokes one handle, for its daemon when a phone unpairs. Holding the
    /// handle is the authority: only that daemon does.
    pub async fn revoke(&self, source: IpAddr, request: RevokeRequest, now_ms: u64) -> Reply {
        let reply = self.revoke_handle(source, request, now_ms).await;
        self.metrics.revocation(reply);
        reply
    }

    async fn revoke_handle(&self, source: IpAddr, request: RevokeRequest, now_ms: u64) -> Reply {
        if !self.source_allowed(source, now_ms) {
            return Reply::Limited;
        }
        let (handle, credential) = match self.opened(request.handle.expose_secret()) {
            Ok(opened) => opened,
            Err(reply) => return reply,
        };
        // Nothing to keep: the relay refuses this credential already.
        if credential.expires_s <= now_ms / 1000 {
            return Reply::Revoked;
        }
        let refused = {
            let mut limits = self.limits();
            if !limits.device.allow(credential.device, now_ms) {
                Some(Limit::Device)
            } else if !limits.revoke.allow(credential.device, now_ms) {
                Some(Limit::Revoke)
            } else {
                None
            }
        };
        if self.refused(refused) {
            return Reply::Limited;
        }
        let what = Revoked::Handle(handle.id);
        match self.store.revoke(&what, credential.expires_s).await {
            Ok(()) => Reply::Revoked,
            Err(error) => {
                tracing::error!(%error, "could not store a revocation");
                Reply::Unavailable
            }
        }
    }
}

/// What the caller hears of APNs's or FCM's answer. The reason is one of the
/// provider's fixed enum names, so it is safe to log.
fn reply(platform: Platform, outcome: Outcome) -> Reply {
    match outcome {
        Outcome::Delivered => Reply::Delivered,
        Outcome::Gone => Reply::Gone,
        Outcome::RateLimited => Reply::Limited,
        Outcome::Rejected { reason, status } => {
            tracing::warn!(
                platform = platform.label(),
                status,
                reason = reason.as_deref(),
                "upstream push service refused a push"
            );
            // 403 is the relay's own key, and 5xx is the upstream provider:
            // neither is the caller's fault, and a later push may work.
            if status == 403 || status >= 500 {
                Reply::Unavailable
            } else {
                Reply::Refused
            }
        }
    }
}

/// A JSON object within APNs's bound.
fn valid_payload(payload: &str) -> bool {
    payload.len() <= MAX_PAYLOAD
        && serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(payload).is_ok()
}

/// What can go in a header and APNs takes.
fn valid_collapse_id(id: Option<&str>) -> bool {
    id.is_none_or(|id| {
        (1..=MAX_COLLAPSE_ID).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_graphic())
    })
}
