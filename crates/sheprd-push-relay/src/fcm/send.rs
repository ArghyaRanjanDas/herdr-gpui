//! HTTP/2 sender for FCM HTTP v1 (`fcm.googleapis.com`).
//!
//! Every message sent is a **data-only** FCM message carrying only opaque
//! sealed ciphertext and routing metadata (`push_type`, `priority`, optional
//! `collapse_id`). Neither Google nor this relay can read the notification's
//! content, and Android always invokes the app's background message handler to
//! decrypt and display it locally.

use super::{
    Error, Result,
    oauth::{AccessToken, ServiceAccount},
};
use crate::handle::FcmToken;
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    client::conn::http2::{self, SendRequest},
    header::{AUTHORIZATION, CONTENT_TYPE},
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use rustls::{ClientConfig, RootCertStore, crypto::ring, pki_types::ServerName};
use secrecy::ExposeSecret as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sheprd_apns::{Outcome, Priority, Push, PushType};
use std::{sync::Arc, time::Duration};
use tokio::{net::TcpStream, sync::Mutex};
use tokio_rustls::TlsConnector;

const FCM_HOST: &str = "fcm.googleapis.com";
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE: usize = 8192;
const DEFAULT_TTL: &str = "3600s";

/// Builds the FCM HTTP v1 `messages:send` JSON body for `push` to `token`.
///
/// For alert/background payloads whose top-level JSON has a `"sealed"` string
/// field, forwards `"sealed"` directly in `data` (dropping the static iOS
/// `aps` cover to save bytes within FCM's 4 KB data budget). For Live Activity
/// payloads (which seal `content-state` / `attributes` inside `aps`), forwards
/// the JSON string under `data.payload`.
pub fn build_message(token: &FcmToken, push: &Push) -> Result<Vec<u8>> {
    let mut data = Map::new();
    let payload_str = std::str::from_utf8(&push.body).unwrap_or_default();
    let extracted_sealed = matches!(push.push_type, PushType::Alert | PushType::Background)
        .then(|| serde_json::from_str::<Value>(payload_str).ok())
        .flatten()
        .and_then(|value| {
            value
                .as_object()?
                .get("sealed")?
                .as_str()
                .map(str::to_owned)
        });
    if let Some(sealed) = extracted_sealed {
        data.insert("sealed".into(), Value::String(sealed));
    } else {
        data.insert("payload".into(), Value::String(payload_str.to_owned()));
    }
    data.insert(
        "push_type".into(),
        Value::String(push.push_type.header().into()),
    );
    data.insert(
        "priority".into(),
        Value::String(
            match push.priority {
                Priority::High => "high",
                Priority::Low => "low",
            }
            .into(),
        ),
    );
    if let Some(collapse_id) = &push.collapse_id {
        data.insert("collapse_id".into(), Value::String(collapse_id.clone()));
    }

    let mut android = Map::new();
    android.insert(
        "priority".into(),
        Value::String(
            match push.priority {
                Priority::High => "HIGH",
                Priority::Low => "NORMAL",
            }
            .into(),
        ),
    );
    android.insert("ttl".into(), Value::String(DEFAULT_TTL.into()));
    if let Some(collapse_id) = &push.collapse_id {
        android.insert("collapse_key".into(), Value::String(collapse_id.clone()));
    }

    let body = json!({
        "message": {
            "token": token.expose_secret(),
            "data": Value::Object(data),
            "android": Value::Object(android),
        }
    });
    Ok(serde_json::to_vec(&body)?)
}

#[derive(Deserialize)]
struct FcmErrorEnvelope {
    error: FcmErrorBody,
}

#[derive(Deserialize)]
struct FcmErrorBody {
    #[serde(default)]
    details: Vec<FcmErrorDetail>,
    #[serde(default)]
    status: Option<String>,
}

#[derive(Deserialize)]
struct FcmErrorDetail {
    #[serde(rename = "errorCode")]
    error_code: Option<String>,
}

/// Maps FCM's HTTP status and structured error code (never the free-form
/// message, which might echo input) to [`Outcome`].
#[must_use]
pub fn outcome(status: u16, body: &[u8]) -> Outcome {
    if status == 200 {
        return Outcome::Delivered;
    }
    let parsed = serde_json::from_slice::<FcmErrorEnvelope>(body).ok();
    let error_code = parsed
        .as_ref()
        .and_then(|env| {
            env.error
                .details
                .iter()
                .find_map(|detail| detail.error_code.as_deref())
        })
        .map(str::to_owned);
    let rpc_status = parsed.as_ref().and_then(|env| env.error.status.clone());
    let reason = error_code.clone().or(rpc_status);

    match (status, error_code.as_deref()) {
        (404, _) | (_, Some("UNREGISTERED" | "SENDER_ID_MISMATCH")) => Outcome::Gone,
        (429, _) | (_, Some("QUOTA_EXCEEDED")) => Outcome::RateLimited,
        (401, _) => Outcome::Rejected {
            reason,
            status: 403,
        },
        (status, _) => Outcome::Rejected { reason, status },
    }
}

/// Sends pushes through FCM HTTP v1 using one Google service account.
pub struct FcmSender {
    connection: Mutex<Option<SendRequest<Full<Bytes>>>>,
    tls: Arc<ClientConfig>,
    token: AccessToken,
}

impl FcmSender {
    pub fn new(account: ServiceAccount) -> Result<Self> {
        let tls = Arc::new(tls()?);
        Ok(Self {
            connection: Mutex::new(None),
            token: AccessToken::new(account, Arc::clone(&tls)),
            tls,
        })
    }

    /// Sends `push` to Android `token` at `now_s`, within ten seconds.
    pub async fn post(&self, token: &FcmToken, push: &Push, now_s: u64) -> Result<Outcome> {
        let body = Bytes::from(build_message(token, push)?);
        let exchange = async {
            let mut refreshed_auth = false;
            loop {
                let bearer = self.token.current(now_s).await?;
                let outcome = self.send_once(&body, bearer.expose_secret()).await?;
                if matches!(outcome, Outcome::Rejected { status: 403, .. }) && !refreshed_auth {
                    self.token.invalidate().await;
                    refreshed_auth = true;
                    continue;
                }
                return Ok(outcome);
            }
        };
        tokio::time::timeout(TIMEOUT, exchange)
            .await
            .map_err(|_| Error::Timeout)?
    }

    async fn send_once(&self, body: &Bytes, bearer: &str) -> Result<Outcome> {
        let mut fresh = false;
        loop {
            let mut sender = self.sender(fresh).await?;
            let request = Request::post(format!(
                "https://{FCM_HOST}/v1/projects/{}/messages:send",
                self.token.project_id()
            ))
            .header(AUTHORIZATION, format!("Bearer {bearer}"))
            .header(CONTENT_TYPE, "application/json")
            .body(Full::new(body.clone()))
            .map_err(|e| Error::Http(Box::new(e)))?;
            match send_on(&mut sender, request).await {
                Ok(response) => return read(response).await,
                Err(error) if fresh => return Err(error),
                Err(_) => fresh = true,
            }
        }
    }

    async fn sender(&self, fresh: bool) -> Result<SendRequest<Full<Bytes>>> {
        let mut kept = self.connection.lock().await;
        if !fresh
            && let Some(sender) = kept.as_ref()
            && !sender.is_closed()
        {
            return Ok(sender.clone());
        }
        let sender = self.connect().await?;
        *kept = Some(sender.clone());
        Ok(sender)
    }

    async fn connect(&self) -> Result<SendRequest<Full<Bytes>>> {
        let name = ServerName::try_from(FCM_HOST).map_err(|_| Error::Host {
            host: FCM_HOST.to_owned(),
        })?;
        let tcp = TcpStream::connect((FCM_HOST, 443))
            .await
            .map_err(Error::Connect)?;
        let tls = TlsConnector::from(self.tls.clone())
            .connect(name, tcp)
            .await
            .map_err(Error::Connect)?;
        let (sender, connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(tls))
            .await
            .map_err(|e| Error::Http(Box::new(e)))?;
        tokio::spawn(connection);
        Ok(sender)
    }
}

fn tls() -> Result<ClientConfig> {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut tls = ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(Error::Tls)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls.alpn_protocols = vec![b"h2".to_vec()];
    Ok(tls)
}

async fn send_on(
    sender: &mut SendRequest<Full<Bytes>>,
    request: Request<Full<Bytes>>,
) -> Result<Response<Incoming>> {
    sender.ready().await.map_err(|e| Error::Http(Box::new(e)))?;
    sender
        .send_request(request)
        .await
        .map_err(|e| Error::Http(Box::new(e)))
}

async fn read(response: Response<Incoming>) -> Result<Outcome> {
    let status = response.status();
    if status == StatusCode::OK {
        return Ok(Outcome::Delivered);
    }
    let body = Limited::new(response.into_body(), MAX_RESPONSE)
        .collect()
        .await
        .map_err(Error::Body)?
        .to_bytes();
    Ok(outcome(status.as_u16(), &body))
}
