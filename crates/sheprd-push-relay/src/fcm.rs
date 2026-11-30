//! Firebase Cloud Messaging (FCM) HTTP v1 sender and Android secrets loading.
//!
//! Layout inside the relay's `--secrets DIR`:
//! - `fcm/config.json`: `{ "package_name": "org.sheprd.remote", "signature_digests": ["<64 hex>"], "sandbox": false, "allow_software_attestation": false }`
//! - `fcm/service-account.json`: Google Cloud / Firebase service account JSON with `project_id`, `client_email`, `private_key` (PKCS#8 RSA PEM), optional `token_uri`.
//! - `fcm/attestation-roots.pem`: PEM-encoded trusted Android hardware attestation root CA certificate(s).
//!
//! Every secret file is checked with `sheprd_apns::is_private` before reading.

mod oauth;
mod send;

pub use oauth::ServiceAccount;
pub use send::{FcmSender, build_message, outcome};

use crate::attest::AndroidVerifier;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use sheprd_apns::{Host, is_private};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use x509_parser::{certificate::X509Certificate, prelude::FromDer as _};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("FCM attestation roots in {} contain no valid certificates", path.display())]
    AttestationRoots { path: PathBuf },
    #[error("could not read the FCM response body")]
    Body(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("invalid FCM config in {}", path.display())]
    Config { path: PathBuf },
    #[error("could not reach FCM or Google OAuth")]
    Connect(#[source] io::Error),
    #[error("invalid host {host}")]
    Host { host: String },
    #[error("could not build or exchange an FCM HTTP request")]
    Http(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("could not parse or build FCM JSON")]
    Json(#[from] serde_json::Error),
    #[error("{} is open to other users", path.display())]
    NotPrivate { path: PathBuf },
    #[error("could not obtain an FCM OAuth2 access token (status {status})")]
    OAuth { status: u16 },
    #[error("could not sign an FCM OAuth2 JWT with the service account key")]
    PrivateKey,
    #[error("could not read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("FCM request timed out")]
    Timeout,
    #[error("could not configure TLS for FCM")]
    Tls(#[source] rustls::Error),
    // keep-sorted end
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    allow_software_attestation: bool,
    package_name: String,
    #[serde(default)]
    sandbox: bool,
    #[serde(default)]
    signature_digests: Vec<String>,
}

/// Checked FCM & Android attestation configuration loaded from `--secrets DIR/fcm/`.
pub struct FcmConfig {
    pub allow_software_attestation: bool,
    pub attestation_roots: Vec<Vec<u8>>,
    pub host: Host,
    pub package_name: String,
    pub service_account: ServiceAccount,
    pub signature_digests: Vec<[u8; 32]>,
}

impl FcmConfig {
    /// Loads `DIR/fcm/` when `DIR/fcm/config.json` exists, or returns `Ok(None)`
    /// when Android/FCM is not configured on this relay.
    pub fn load(secrets_dir: &Path) -> Result<Option<Self>> {
        let dir = secrets_dir.join("fcm");
        let config_path = dir.join("config.json");
        if !config_path.exists() {
            return Ok(None);
        }
        let raw_bytes = read_private(&config_path)?;
        let raw: RawConfig = serde_json::from_slice(&raw_bytes)?;
        if raw.package_name.trim().is_empty()
            || !raw
                .package_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
        {
            return Err(Error::Config { path: config_path });
        }
        if raw.signature_digests.is_empty() {
            return Err(Error::Config { path: config_path });
        }
        let mut signature_digests = Vec::with_capacity(raw.signature_digests.len());
        for hex in &raw.signature_digests {
            signature_digests.push(parse_sha256_hex(hex).ok_or_else(|| Error::Config {
                path: config_path.clone(),
            })?);
        }

        let sa_path = dir.join("service-account.json");
        let sa_bytes = read_private(&sa_path)?;
        let service_account = ServiceAccount::from_json(&sa_bytes)?;

        let roots_path = dir.join("attestation-roots.pem");
        let roots_bytes = read_private(&roots_path)?;
        let attestation_roots =
            parse_pem_certificates(&roots_bytes).ok_or_else(|| Error::AttestationRoots {
                path: roots_path.clone(),
            })?;
        if attestation_roots.is_empty() {
            return Err(Error::AttestationRoots { path: roots_path });
        }
        for der in &attestation_roots {
            if X509Certificate::from_der(der).is_err() {
                return Err(Error::AttestationRoots { path: roots_path });
            }
        }

        Ok(Some(Self {
            allow_software_attestation: raw.allow_software_attestation,
            attestation_roots,
            host: if raw.sandbox {
                Host::Sandbox
            } else {
                Host::Production
            },
            package_name: raw.package_name,
            service_account,
            signature_digests,
        }))
    }

    #[must_use]
    pub fn verifier(&self) -> AndroidVerifier {
        AndroidVerifier::new(
            self.package_name.clone(),
            self.signature_digests.clone(),
            self.attestation_roots.clone(),
            self.allow_software_attestation,
        )
    }
}

fn read_private(path: &Path) -> Result<Vec<u8>> {
    let read = |source| Error::Read {
        path: path.to_owned(),
        source,
    };
    if !is_private(&fs::symlink_metadata(path).map_err(read)?) {
        return Err(Error::NotPrivate {
            path: path.to_owned(),
        });
    }
    fs::read(path).map_err(read)
}

fn parse_sha256_hex(text: &str) -> Option<[u8; 32]> {
    let cleaned: String = text.trim().chars().filter(|&c| c != ':').collect();
    if cleaned.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let pair = cleaned.get(i * 2..i * 2 + 2)?;
        *slot = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(out)
}

/// Parses one or more `-----BEGIN CERTIFICATE-----` PEM blocks into DER bytes.
pub(crate) fn parse_pem_certificates(pem: &[u8]) -> Option<Vec<Vec<u8>>> {
    let text = std::str::from_utf8(pem).ok()?;
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line == "-----BEGIN CERTIFICATE-----" {
            current = Some(String::new());
        } else if line == "-----END CERTIFICATE-----" {
            let b64 = current.take()?;
            let der = STANDARD.decode(b64).ok()?;
            out.push(der);
        } else if let Some(buf) = current.as_mut() {
            buf.push_str(line);
        }
    }
    if current.is_some() {
        return None;
    }
    Some(out)
}
