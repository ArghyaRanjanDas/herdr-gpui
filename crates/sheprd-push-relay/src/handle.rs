//! A handle: a push token and its credential, sealed by the phone to the
//! relay's public key. Daemons hold handles and never see a token, and the
//! relay stores nothing, so a token exists at rest only inside a handle that
//! only a daemon holds.
//!
//! `handle = KEY_ID "." base64url(seal(json, HANDLE_INFO))`
//!
//! ```json
//! { "credential": "…", "id": "5f1c…", "kind": "activity", "token": "80a1…" }
//! ```
//!
//! Android handles carry `"platform": "fcm"` and an FCM registration token;
//! iOS handles omit `"platform"` (defaulting to `"apns"`) and carry a hex
//! APNs token.
//!
//! The key id says which relay key sealed it, so a handle outlives a change of
//! key for as long as the old key is kept.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::SecretKey;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use sheprd_apns::{DeviceToken, PushType, seal};
use std::hash::{Hash, Hasher};

/// The longest handle taken: a 256-byte APNs token as hex or a 512-byte FCM
/// registration token and a credential, sealed and in base64, fit well within it.
pub const MAX_HANDLE: usize = 2048;
const ID_LEN: usize = 32;
const KEY_ID_BYTES: usize = 4;
const MIN_FCM_TOKEN: usize = 16;
const MAX_FCM_TOKEN: usize = 512;

/// Which push service a handle and its credential belong to.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    /// Apple Push Notification service (iOS). Default when omitted in a handle.
    #[default]
    Apns,
    /// Firebase Cloud Messaging HTTP v1 (Android).
    Fcm,
}

impl Platform {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Apns => "apns",
            Self::Fcm => "fcm",
        }
    }
}

/// An FCM registration token, checked before it reaches a request body.
/// `Debug` hides the secret, and reading it takes [`ExposeSecret`].
#[derive(Clone, Debug)]
pub struct FcmToken(SecretString);

impl FcmToken {
    /// Parses a checked FCM registration token: bounded printable ASCII with
    /// no whitespace or control characters.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        let token = token.trim();
        let valid = (MIN_FCM_TOKEN..=MAX_FCM_TOKEN).contains(&token.len())
            && token.bytes().all(|byte| byte.is_ascii_graphic());
        valid.then(|| Self(token.to_owned().into()))
    }
}

impl ExposeSecret<str> for FcmToken {
    fn expose_secret(&self) -> &str {
        self.0.expose_secret()
    }
}

impl PartialEq for FcmToken {
    fn eq(&self, other: &Self) -> bool {
        self.expose_secret() == other.expose_secret()
    }
}

impl Eq for FcmToken {}

impl Hash for FcmToken {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.expose_secret().hash(state);
    }
}

/// The platform-specific token inside an opened handle. Both variants wrap
/// redacted secrets, so `Debug` never prints raw token bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PushToken {
    Apns(DeviceToken),
    Fcm(FcmToken),
}

impl PushToken {
    #[must_use]
    pub const fn platform(&self) -> Platform {
        match self {
            Self::Apns(_) => Platform::Apns,
            Self::Fcm(_) => Platform::Fcm,
        }
    }

    #[must_use]
    pub fn as_apns(&self) -> Option<&DeviceToken> {
        match self {
            Self::Apns(token) => Some(token),
            Self::Fcm(_) => None,
        }
    }

    #[must_use]
    pub fn as_fcm(&self) -> Option<&FcmToken> {
        match self {
            Self::Fcm(token) => Some(token),
            Self::Apns(_) => None,
        }
    }
}

/// Which token a handle holds, which decides what it can send.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Activity,
    Alert,
    PushToStart,
}

impl Kind {
    /// Whether this kind of token may carry `push_type`.
    #[must_use]
    pub fn allows(self, push_type: PushType) -> bool {
        match self {
            Self::Activity | Self::PushToStart => push_type == PushType::LiveActivity,
            Self::Alert => matches!(push_type, PushType::Alert | PushType::Background),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHandle {
    credential: SecretString,
    id: String,
    kind: Kind,
    #[serde(default)]
    platform: Platform,
    token: SecretString,
    group: Option<String>,
    slot: Option<String>,
}

/// An opened handle. It holds a token, so it has no `Debug`: nothing should
/// be able to print one.
pub struct Handle {
    pub credential: SecretString,
    /// Random, chosen by the phone: what revokes this handle alone.
    pub id: String,
    pub kind: Kind,
    pub platform: Platform,
    pub token: PushToken,
    /// Random phone generation and pairing slot (or card nonce for a token bind).
    pub group: Option<String>,
    pub slot: Option<String>,
}

/// The relay's private keys, newest first.
pub struct Keyring {
    keys: Vec<(String, SecretKey)>,
}

impl Keyring {
    /// `current` seals new handles; `previous` keeps opening older ones.
    #[must_use]
    pub fn new(current: SecretKey, previous: Option<SecretKey>) -> Self {
        Self {
            keys: std::iter::once(current)
                .chain(previous)
                .map(|key| (key_id(&key), key))
                .collect(),
        }
    }

    /// The key new handles are sealed to, as its id and its SEC1 point in
    /// base64url, as [`key_id`] hashes it, for phones that attest.
    #[must_use]
    pub fn current(&self) -> Option<(String, String)> {
        let (id, key) = self.keys.first()?;
        Some((
            id.clone(),
            URL_SAFE_NO_PAD.encode(key.public_key().to_sec1_bytes()),
        ))
    }

    /// The handle in `text`, or `None` for anything but a well-formed handle
    /// sealed to one of these keys. Callers learn no more than that.
    #[must_use]
    pub fn open(&self, text: &str) -> Option<Handle> {
        if text.len() > MAX_HANDLE {
            return None;
        }
        let (key_id, sealed) = text.split_once('.')?;
        let (_, key) = self.keys.iter().find(|(id, _)| id == key_id)?;
        let sealed = URL_SAFE_NO_PAD.decode(sealed).ok()?;
        let opened = seal::open(key, &sealed, seal::HANDLE_INFO).ok()?;
        let raw: RawHandle = serde_json::from_slice(&opened).ok()?;
        let token = match raw.platform {
            Platform::Apns => PushToken::Apns(DeviceToken::parse(raw.token.expose_secret()).ok()?),
            Platform::Fcm => PushToken::Fcm(FcmToken::parse(raw.token.expose_secret())?),
        };
        let scoped = match (&raw.group, &raw.slot) {
            (None, None) => true,
            (Some(group), Some(slot)) => {
                raw.kind != Kind::Alert && valid_id(group) && valid_id(slot)
            }
            _ => false,
        };
        (valid_id(&raw.id) && scoped).then_some(Handle {
            credential: raw.credential,
            id: raw.id,
            kind: raw.kind,
            platform: raw.platform,
            token,
            group: raw.group,
            slot: raw.slot,
        })
    }
}

/// The id a key's handles name it by: the start of its public key's hash.
#[must_use]
pub fn key_id(key: &SecretKey) -> String {
    Sha256::digest(key.public_key().to_sec1_bytes())
        .iter()
        .take(KEY_ID_BYTES)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A handle id: 128 bits as lowercase hex.
fn valid_id(id: &str) -> bool {
    id.len() == ID_LEN
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
