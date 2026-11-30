//! Google OAuth2 Service Account JWT assertion (RS256) and cached bearer token
//! exchange for FCM HTTP v1.
//!
//! Uses `rustls::crypto::ring::sign::any_supported_type` to sign RS256 JWTs
//! with the service account's PKCS#8 RSA private key, requiring zero extra
//! cryptographic crates beyond what `rustls` already links.

use super::{Error, Result};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::{Method, Request, StatusCode, body::Bytes, client::conn::http2, header::CONTENT_TYPE};
use hyper_util::rt::{TokioExecutor, TokioIo};
use rustls::{
    ClientConfig, SignatureScheme,
    crypto::ring::sign::any_supported_type,
    pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer, ServerName},
    sign::SigningKey,
};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use std::{sync::Arc, time::Duration};
use tokio::{net::TcpStream, sync::Mutex};
use tokio_rustls::TlsConnector;

const OAUTH_HOST: &str = "oauth2.googleapis.com";
const OAUTH_PATH: &str = "/token";
const OAUTH_URI: &str = "https://oauth2.googleapis.com/token";
const FCM_SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
const JWT_LIFETIME_S: u64 = 3600;
const REFRESH_MARGIN_S: u64 = 300;
const MAX_OAUTH_RESPONSE: usize = 8192;
const OAUTH_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
struct RawServiceAccount {
    client_email: String,
    private_key: SecretString,
    project_id: String,
    #[serde(default)]
    token_uri: Option<String>,
}

/// Validated Firebase / Google Cloud service account credentials.
pub struct ServiceAccount {
    client_email: String,
    project_id: String,
    signing_key: Arc<dyn SigningKey>,
    token_uri: String,
}

impl ServiceAccount {
    /// Parses a Google service account JSON file and verifies its RSA PKCS#8
    /// private key can sign RS256 JWTs.
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        let raw: RawServiceAccount = serde_json::from_slice(bytes)?;
        if raw.project_id.trim().is_empty()
            || !raw
                .project_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || raw.client_email.trim().is_empty()
        {
            return Err(Error::PrivateKey);
        }
        let token_uri = raw
            .token_uri
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| OAUTH_URI.to_owned());
        if token_uri != OAUTH_URI {
            // Keep the OAuth host fixed so no misconfigured file redirects tokens elsewhere.
            return Err(Error::Host { host: token_uri });
        }
        let pkcs8 = parse_pkcs8_pem(raw.private_key.expose_secret()).ok_or(Error::PrivateKey)?;
        let signing_key =
            any_supported_type(&PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8)))
                .map_err(|_| Error::PrivateKey)?;
        if signing_key
            .choose_scheme(&[SignatureScheme::RSA_PKCS1_SHA256])
            .is_none()
        {
            return Err(Error::PrivateKey);
        }
        Ok(Self {
            client_email: raw.client_email,
            project_id: raw.project_id,
            signing_key,
            token_uri,
        })
    }

    #[must_use]
    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    /// Builds a signed RS256 JWT assertion for `now_s`.
    pub(crate) fn assertion(&self, now_s: u64) -> Result<String> {
        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","typ":"JWT"}"#);
        let claims = serde_json::json!({
            "iss": self.client_email,
            "scope": FCM_SCOPE,
            "aud": self.token_uri,
            "iat": now_s,
            "exp": now_s.saturating_add(JWT_LIFETIME_S),
        });
        let claims = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims)?);
        let signing_input = format!("{header}.{claims}");
        let signer = self
            .signing_key
            .choose_scheme(&[SignatureScheme::RSA_PKCS1_SHA256])
            .ok_or(Error::PrivateKey)?;
        let signature = signer
            .sign(signing_input.as_bytes())
            .map_err(|_| Error::PrivateKey)?;
        Ok(format!(
            "{signing_input}.{}",
            URL_SAFE_NO_PAD.encode(signature)
        ))
    }
}

struct CachedToken {
    expires_s: u64,
    token: SecretString,
}

#[derive(Deserialize)]
struct OAuthReply {
    access_token: SecretString,
    expires_in: u64,
}

/// Caches the current OAuth2 bearer token and refreshes it before expiry.
pub(crate) struct AccessToken {
    account: ServiceAccount,
    cached: Mutex<Option<CachedToken>>,
    tls: Arc<ClientConfig>,
}

impl AccessToken {
    pub(crate) fn new(account: ServiceAccount, tls: Arc<ClientConfig>) -> Self {
        Self {
            account,
            cached: Mutex::new(None),
            tls,
        }
    }

    #[must_use]
    pub(crate) fn project_id(&self) -> &str {
        self.account.project_id()
    }

    pub(crate) async fn invalidate(&self) {
        *self.cached.lock().await = None;
    }

    /// Returns a valid bearer token at `now_s`, minting one if absent or near expiry.
    pub(crate) async fn current(&self, now_s: u64) -> Result<SecretString> {
        let mut guard = self.cached.lock().await;
        if let Some(entry) = guard.as_ref()
            && now_s.saturating_add(REFRESH_MARGIN_S) < entry.expires_s
        {
            return Ok(entry.token.clone());
        }
        let assertion = self.account.assertion(now_s)?;
        let reply = tokio::time::timeout(OAUTH_TIMEOUT, self.exchange(&assertion))
            .await
            .map_err(|_| Error::Timeout)??;
        let expires_s = now_s.saturating_add(reply.expires_in);
        let token = reply.access_token;
        *guard = Some(CachedToken {
            expires_s,
            token: token.clone(),
        });
        Ok(token)
    }

    async fn exchange(&self, assertion: &str) -> Result<OAuthReply> {
        let name = ServerName::try_from(OAUTH_HOST).map_err(|_| Error::Host {
            host: OAUTH_HOST.to_owned(),
        })?;
        let tcp = TcpStream::connect((OAUTH_HOST, 443))
            .await
            .map_err(Error::Connect)?;
        let tls = TlsConnector::from(self.tls.clone())
            .connect(name, tcp)
            .await
            .map_err(Error::Connect)?;
        let (mut sender, connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(tls))
            .await
            .map_err(|e| Error::Http(Box::new(e)))?;
        tokio::spawn(connection);

        let form = format!(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={assertion}"
        );
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("https://{OAUTH_HOST}{OAUTH_PATH}"))
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Full::new(Bytes::from(form)))
            .map_err(|e| Error::Http(Box::new(e)))?;
        sender.ready().await.map_err(|e| Error::Http(Box::new(e)))?;
        let response = sender
            .send_request(request)
            .await
            .map_err(|e| Error::Http(Box::new(e)))?;
        let status = response.status();
        let body = Limited::new(response.into_body(), MAX_OAUTH_RESPONSE)
            .collect()
            .await
            .map_err(Error::Body)?
            .to_bytes();
        if status != StatusCode::OK {
            return Err(Error::OAuth {
                status: status.as_u16(),
            });
        }
        Ok(serde_json::from_slice(&body)?)
    }
}

fn parse_pkcs8_pem(pem: &str) -> Option<Vec<u8>> {
    let mut body = String::new();
    let mut inside = false;
    for raw_line in pem.lines() {
        let line = raw_line.trim();
        if line == "-----BEGIN PRIVATE KEY-----" {
            inside = true;
        } else if line == "-----END PRIVATE KEY-----" {
            if !inside {
                return None;
            }
            return STANDARD.decode(body).ok();
        } else if inside {
            body.push_str(line);
        }
    }
    None
}
