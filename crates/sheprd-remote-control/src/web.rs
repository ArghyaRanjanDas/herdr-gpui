//! The web app phones use: a static shell (installable as a PWA) that
//! fetches server-rendered fragments and a stream of fragment patches with
//! a bearer token, and a JSON API for commands, pairing, and push.
//!
//! Bearer tokens, not cookies: the phone may reach this computer at its LAN
//! address or its Tailscale address, and the shell installed from one calls
//! the other across origins. One installed app may also hold several
//! computers, so it calls computers it was not installed from. CORS admits
//! this computer's own origins, and the origins of apps its paired devices
//! use, learned when the desktop approved them.

mod api;
mod assets;
pub(crate) mod attention;
mod favorites;
mod fleet;
mod fragments;
mod github;
mod hosts;
mod indicators;
mod kept;
pub(crate) mod labels;
mod log;
mod nearby;
mod origins;
mod pace;
pub(crate) mod prompt;
mod read;
mod relay;
mod render;
mod shared_files;
mod shortcuts;
mod stream;
mod tags;
mod terminal;
pub(crate) mod test_push;
mod typed;
mod update;
mod uploads;
mod workspace;

pub(crate) use api::{NEW_CHAT_WAIT, check_new_workspace, parse_agent, valid_branch};
pub(crate) use favorites::{Kept as Favorites, follow_boot as follow_favorite_boot};
pub(crate) use fragments::folders;
pub(crate) use indicators::{Indicators, Look};
pub(crate) use log::report_limit;
pub(crate) use origins::Origins;
pub(crate) use pace::Typed;
pub(crate) use render::now_ms;
pub(crate) use shortcuts::Shortcuts;
pub(crate) use stream::Connected;
pub(crate) use tags::Tags;
pub(crate) use terminal::read_scrolled;
pub(crate) use typed::{Relayed, TypedFrom};
pub(crate) use uploads::Uploads;

use crate::control::DeviceId;
use crate::{
    auth::{self, Auth},
    hub::Hub,
    push::{Privacy, Sender},
    tls::{Authority, Names},
};
use axum::{
    Router,
    extract::{DefaultBodyLimit, FromRequestParts, Request, State as Extract},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, get, post},
};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock},
};

/// Claiming a pairing and polling the claim, the calls any origin may make.
const PAIR_CLAIM: &str = "/api/pair/claim";
/// The largest request body: a prompt at most 256 KiB, as JSON.
const BODY_LIMIT: usize = 320 * 1024;

/// What every request reads.
pub(crate) struct State {
    /// How APNs pushes for the iOS companion leave: through the push relay,
    /// or not at all.
    pub(crate) apns: crate::apns::Delivery,
    /// `Auth::apps`: origins of apps installed from other computers.
    pub(crate) apps: Arc<RwLock<Vec<String>>>,
    pub(crate) auth: Mutex<Auth>,
    /// Present when the daemon issues its own certificates.
    pub(crate) authority: Option<Authority>,
    /// Phones' questions about workspaces, waiting for Sheprd.
    pub(crate) changes: crate::native::changes::Mailbox,
    pub(crate) computer: String,
    /// Streams open per device.
    pub(crate) connected: Mutex<HashMap<DeviceId, usize>>,
    /// Phones agents may drive, and drives waiting for them.
    pub(crate) drivers: crate::native::drive::Drivers,
    /// This computer's favorite agents, which its phones and desktops share.
    pub(crate) favorites: Favorites,
    pub(crate) labels: labels::Labels,
    pub(crate) fingerprint: String,
    /// The fleet, when its key could be read or made.
    pub(crate) fleet: Option<Arc<crate::fleet::Fleet>>,
    pub(crate) github: crate::native::changes::github::Reader,
    pub(crate) hub: Arc<Hub>,
    /// Lending this computer's GitHub sign-ins to phones, and which
    /// repository each workspace is on.
    pub(crate) lending: crate::native::github::Lending,
    /// How much this computer lets Live Activities say.
    pub(crate) live_activities: crate::app::config::ActivityDetail,
    /// This computer's CPU and memory, as `load` last read them.
    pub(crate) load: tokio::sync::watch::Receiver<Option<crate::load::Load>>,
    /// The status marks the lists draw, as Sheprd last sent them.
    pub(crate) look: Look,
    pub(crate) names: RwLock<Names>,
    /// Devices whose owner is at this computer, as Sheprd last said:
    /// their alerts wait until they leave.
    pub(crate) near: Mutex<crate::push::Near>,
    /// What phones have looked at, for the badge.
    pub(crate) opened: attention::Opened,
    pub(crate) port: u16,
    /// What each terminal agent last said, for its row.
    pub(crate) previews: crate::native::previews::Previews,
    pub(crate) privacy: Privacy,
    pub(crate) pull_requests:
        tokio::sync::watch::Sender<Arc<crate::control::pull_requests::PullRequests>>,
    /// The desktop's browser tabs, as Sheprd last sent them.
    pub(crate) browser_tabs:
        tokio::sync::watch::Sender<Arc<crate::control::browser_tabs::BrowserTabs>>,
    pub(crate) push: Option<Sender>,
    /// How the last APNs push of each kind went.
    pub(crate) pushes: crate::apns::Ledger,
    pub(crate) launches: crate::server::live::Launches,
    /// The relays this computer listens on, when any are set.
    pub(crate) relay: Option<Arc<crate::relay::Relays>>,
    /// How often each address may write a phone's error to the log.
    pub(crate) reports: Mutex<auth::RateLimiter<std::net::IpAddr>>,
    /// Origins served before, which an installed app may still send.
    pub(crate) seen: Mutex<Origins>,
    /// Host-side read-only session sharing coordinator; starts no routes until
    /// the owner confirms creating a share.
    pub(crate) sharing: Option<Arc<crate::sharing::service::Service>>,
    /// This computer's text shortcuts, which its phones and desktops share.
    pub(crate) shortcuts: Shortcuts,
    /// This computer's tags, which its phones and desktops share.
    pub(crate) tags: Tags,
    /// Panes phones type into, so their screens are read again at once.
    pub(crate) typed: Typed,
    /// Where the app's updater stands, and a phone's request to run it.
    pub(crate) updates: Mutex<update::Relay>,
    pub(crate) uploads: Uploads,
}

impl State {
    pub(crate) fn auth(&self) -> MutexGuard<'_, Auth> {
        self.auth.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn updates(&self) -> MutexGuard<'_, update::Relay> {
        self.updates.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn near(&self) -> MutexGuard<'_, crate::push::Near> {
        self.near.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every `https://` origin the server answers at now.
    pub(crate) fn origins(&self) -> Vec<String> {
        self.names
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .origins(self.port)
    }

    /// Whether `origin` may call the API: one served now or before, or an
    /// app a paired device uses.
    pub(crate) fn admits(&self, origin: &str) -> bool {
        self.serves(origin)
            || allowed_origin(
                &self.apps.read().unwrap_or_else(PoisonError::into_inner),
                origin,
            )
    }

    /// Whether `origin` is this computer's own: served now or before.
    pub(crate) fn serves(&self, origin: &str) -> bool {
        allowed_origin(&self.origins(), origin)
            || self
                .seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains(origin)
    }

    pub(crate) fn connected(&self) -> MutexGuard<'_, HashMap<DeviceId, usize>> {
        self.connected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) type Shared = Arc<State>;

/// Every route, with security headers, CORS, and a body limit.
pub(crate) fn router(state: Shared) -> Router {
    Router::new()
        .route("/", get(assets::shell))
        .route("/board", get(assets::shell))
        .route("/chat/{pane}", get(assets::shell))
        .route("/computers", get(assets::shell))
        .route("/new", get(assets::shell))
        .route("/new-chat", get(assets::shell))
        .route("/checks/{workspace}", get(assets::shell))
        .route("/checks/{workspace}/{job}", get(assets::shell))
        .route("/pair", get(assets::shell))
        .route("/settings", get(assets::shell))
        .route("/term/{pane}", get(assets::shell))
        .route("/sw.js", get(assets::service_worker))
        .route("/manifest.webmanifest", get(assets::manifest))
        .route("/apple-touch-icon.png", get(assets::touch_icon))
        .route("/apple-touch-icon-precomposed.png", get(assets::touch_icon))
        .route("/assets/{file}", get(assets::asset))
        .route("/ca.pem", get(assets::ca_pem))
        .route("/ca.mobileconfig", get(assets::mobileconfig))
        .route("/api/ping", get(api::ping))
        .route(PAIR_CLAIM, post(api::claim))
        .route("/api/pair/claim/{claim}", get(api::claim_status))
        .route("/api/session/challenge", post(api::challenge))
        .route(nearby::START, post(nearby::start))
        .route(nearby::REVEAL, post(nearby::reveal))
        .route("/api/origins", get(api::origins))
        .route("/api/session", post(api::session))
        .route("/api/handoff", post(api::handoff))
        .route("/api/handoff/redeem", post(api::redeem))
        .route(
            "/api/log",
            post(log::report).layer(DefaultBodyLimit::max(4 * 1024)),
        )
        .route("/api/chat/{pane}/command", post(api::command))
        .route(
            "/api/chat/{pane}/upload",
            post(api::upload).layer(DefaultBodyLimit::max(uploads::MAX_UPLOAD + 1024)),
        )
        .route(
            "/api/agent/snapshot",
            post(api::snapshot).layer(DefaultBodyLimit::max(uploads::MAX_UPLOAD + 1024)),
        )
        .route("/api/workspaces", post(api::create_workspace))
        .route("/api/workspaces/{workspace}/chats", post(api::start_chat))
        .route(
            "/api/push",
            post(api::subscribe_push).delete(api::unsubscribe_push),
        )
        .route("/api/push/key", get(api::push_key))
        .route("/api/relay", get(relay::info).post(relay::enroll))
        .route(
            "/api/apns",
            // 32 activities, each a token or a relay handle of up to 2 KiB.
            post(api::register_apns).layer(DefaultBodyLimit::max(96 * 1024)),
        )
        .route(
            "/api/apns/test",
            post(test_push::send).layer(DefaultBodyLimit::max(1024)),
        )
        .route("/api/term/{pane}/keys", post(terminal::keys))
        .route("/api/term/{pane}/paste", post(terminal::paste))
        .route(
            "/api/term/{pane}/prompt",
            get(prompt::get).post(prompt::choose),
        )
        .route(
            "/api/term/{pane}/upload",
            post(terminal::upload).layer(DefaultBodyLimit::max(uploads::MAX_UPLOAD + 1024)),
        )
        .route(
            "/api/term/{pane}/file",
            post(terminal::file).layer(DefaultBodyLimit::max(uploads::MAX_FILE + 1024)),
        )
        .route("/api/term/{pane}/action", post(terminal::action))
        .route("/api/term/{pane}/rename", post(terminal::rename))
        .route("/api/stream", get(stream::stream))
        .route("/api/v2/chat/{pane}", get(crate::native::get_chat))
        .route(
            "/api/v2/chat/{pane}/summarize",
            post(crate::native::summarize),
        )
        .route("/api/v2/chat/{pane}/title", post(crate::native::title))
        .route("/api/v2/fleet", get(fleet::status))
        .route(
            "/api/v2/fleet/join",
            post(fleet::join).layer(DefaultBodyLimit::max(fleet::MAX_JOIN_BODY)),
        )
        .route(
            "/api/v2/fleet/sync",
            post(fleet::sync).layer(DefaultBodyLimit::max(fleet::MAX_SYNC_BODY)),
        )
        .route("/api/v2/pair/voice", post(api::pair_voice))
        .route("/api/v2/github/token", get(crate::native::github::token))
        .route("/api/v2/files/{key}", get(shared_files::download))
        .route("/api/v2/home", get(crate::native::get_home))
        .route(
            "/api/v2/browser/{tab}/page",
            any(crate::native::browser_page::page),
        )
        .route(
            "/api/v2/browser/{tab}/page/",
            any(crate::native::browser_page::page),
        )
        .route(
            "/api/v2/browser/{tab}/page/{*path}",
            any(crate::native::browser_page::page),
        )
        .route("/api/v2/hosts", get(hosts::list))
        .route(
            "/api/v2/hosts/relay",
            post(hosts::relay).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route("/api/v2/hosts/{host}/pair", post(hosts::pair))
        .route("/api/v2/favorites", post(favorites::post))
        .route("/api/v2/read", post(read::post))
        .route("/api/v2/live", get(crate::native::live))
        .route("/api/v2/new", get(crate::native::new_options))
        .route("/api/v2/new/sources", get(crate::native::new_sources))
        .route("/api/v2/projects", post(crate::native::create_project))
        .route("/api/v2/search", get(crate::native::search))
        .route(
            "/api/v2/shortcuts",
            get(shortcuts::get)
                .put(shortcuts::put)
                .layer(DefaultBodyLimit::max(
                    crate::control::shortcuts::MAX_WIRE_BYTES,
                )),
        )
        .route("/api/v2/tags", get(tags::get).put(tags::put))
        .route("/api/v2/term/{pane}/convert", post(crate::native::convert))
        .route("/api/v2/update", get(update::status).post(update::request))
        .route("/api/v2/workspaces", post(crate::native::create_workspace))
        .route(
            "/api/v2/workspaces/{workspace}/changes",
            get(crate::native::changes::files),
        )
        .route(
            "/api/v2/workspaces/{workspace}/changes/diff",
            get(crate::native::changes::diff),
        )
        .route(
            "/api/v2/workspaces/{workspace}/chats",
            post(crate::native::start_chat),
        )
        .route(
            "/api/v2/workspaces/{workspace}/checks",
            get(crate::native::changes::checks),
        )
        .route(
            "/api/v2/workspaces/{workspace}/checks/{job}/log",
            get(crate::native::changes::check_log),
        )
        .route(
            "/api/v2/workspaces/{workspace}/terminals",
            post(crate::native::new_terminal),
        )
        .route(
            "/api/v2/workspaces/{workspace}/rename",
            post(terminal::rename_workspace),
        )
        .route(
            "/api/v2/workspaces/{workspace}/close",
            post(workspace::close),
        )
        .route(
            "/api/v2/workspaces/{workspace}/remove-worktree",
            post(workspace::remove_worktree),
        )
        .route("/f/home", get(fragments::home))
        .route("/f/board", get(fragments::board))
        .route("/f/chat/{pane}", get(fragments::chat))
        .route("/f/chat/{pane}/history", get(fragments::history))
        .route("/f/new", get(fragments::new_workspace))
        .route("/f/new-chat", get(fragments::new_chat))
        .route("/f/settings", get(fragments::settings))
        .route("/f/checks/{workspace}", get(github::checks))
        .route("/f/checks/{workspace}/{job}", get(github::log))
        .route("/f/term/{pane}", get(terminal::fragment))
        .route("/f/term/{pane}/history", get(terminal::history))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(middleware::from_fn_with_state(state.clone(), cors))
        .layer(middleware::from_fn(security_headers))
        // Outermost, so refused origins are logged too.
        .layer(middleware::from_fn(log::requests))
        .with_state(state)
}

/// The page's CSP allows only this origin's scripts and styles, pictures
/// from itself and inline `data:` (chat images), and calls to the
/// computer's other origins.
async fn security_headers(request: Request, next: Next) -> Response {
    let api = request.uri().path().starts_with("/api/") || request.uri().path().starts_with("/f/");
    let page = is_browser_page(request.uri().path());
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    // A desktop tab's page keeps its own policy: the phone shows it in a
    // view of its own, under an origin of its own, never this app's.
    if page {
        headers.insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        );
        return response;
    }
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
             img-src 'self' data:; connect-src 'self' https:; frame-ancestors 'none'; \
             base-uri 'none'; form-action 'self'; object-src 'none'",
        ),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if api {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

/// Whether `path` is under a browser tab's served page.
fn is_browser_page(path: &str) -> bool {
    path.strip_prefix("/api/v2/browser/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(tab, rest)| {
            !tab.is_empty()
                && tab.bytes().all(|b| b.is_ascii_digit())
                && (rest == "page" || rest.starts_with("page/"))
        })
}

/// Whether `path` claims a pairing or asks how a claim stands: exactly
/// `PAIR_CLAIM` or one segment under it, never a path that only starts with
/// the same letters.
fn is_pair_claim(path: &str) -> bool {
    if path == nearby::START || path == nearby::REVEAL {
        return true;
    }
    match path.strip_prefix(PAIR_CLAIM) {
        Some("") => true,
        Some(rest) => rest
            .strip_prefix('/')
            .is_some_and(|claim| !claim.is_empty() && !claim.contains('/')),
        None => false,
    }
}

/// Admits this computer's own origins across addresses, and apps its paired
/// devices use. Any other origin may only claim a pairing, which takes the
/// token from a code the desktop shows, ask how the claim stands, and run
/// nearby pairing's code exchange, which only works while the desktop's
/// pairing dialog is open; everything else is refused outright, so no page elsewhere can drive the
/// API.
async fn cors(Extract(state): Extract<Shared>, request: Request, next: Next) -> Response {
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|origin| origin.to_str().ok())
        .map(str::to_owned);
    let Some(origin) = origin else {
        return next.run(request).await;
    };
    let pairing = is_pair_claim(request.uri().path());
    if !pairing && !state.admits(&origin) {
        return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
    }
    let preflight = request.method() == Method::OPTIONS;
    let mut response = if preflight {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(request).await
    };
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    if preflight {
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, DELETE"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("authorization, content-type"),
        );
        headers.insert(
            header::ACCESS_CONTROL_MAX_AGE,
            HeaderValue::from_static("600"),
        );
    }
    response
}

/// How a phone hears of a fleet failure: what it sent is refused, the
/// fleet is not there, or this computer failed.
fn fleet_status(error: &crate::fleet::Error) -> StatusCode {
    use crate::fleet::{Error, bluetooth, joins};
    match error {
        Error::NoFleet => StatusCode::CONFLICT,
        Error::Joins(joins::Error::Full) => StatusCode::TOO_MANY_REQUESTS,
        Error::Joins(joins::Error::Removed) => StatusCode::FORBIDDEN,
        Error::Joins(_) | Error::Log(_) => StatusCode::BAD_REQUEST,
        Error::Bluetooth(bluetooth::Error::NotClaimant | bluetooth::Error::Removed) => {
            StatusCode::FORBIDDEN
        }
        Error::Bluetooth(_) => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

pub(crate) fn allowed_origin(origins: &[String], origin: &str) -> bool {
    origins.iter().any(|allowed| allowed == origin)
}

/// The address a connection comes from, for rate limits.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Peer(pub(crate) std::net::SocketAddr);

/// The paired device a request's bearer token names.
pub(crate) struct Device(pub(crate) DeviceId);

impl FromRequestParts<Shared> for Device {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &Shared) -> Result<Self, ApiError> {
        let token = bearer(&parts.headers).ok_or(ApiError::Unauthorized)?;
        state
            .auth()
            .authenticate(token, now_ms())
            .map(Device)
            .ok_or(ApiError::Unauthorized)
    }
}

pub(crate) fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|token| !token.is_empty())
}

/// What an API call answers when it fails: a status and a short message
/// the phone shows. Internal causes stay in the daemon.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ApiError {
    // keep-sorted start
    #[error(transparent)]
    Agent(#[from] crate::hub::row_summary::Error),
    #[error(transparent)]
    App(#[from] crate::app::Error),
    #[error(transparent)]
    Auth(#[from] auth::Error),
    #[error(transparent)]
    Changes(#[from] crate::native::changes::Error),
    #[error(transparent)]
    Fleet(#[from] crate::fleet::Error),
    #[error("that is not a folder you can start a workspace in")]
    Folder,
    #[error(transparent)]
    GitHub(#[from] crate::native::github::Error),
    #[error(transparent)]
    Hub(#[from] crate::hub::Error),
    #[error("{0}")]
    Invalid(&'static str),
    #[error("notifications are not available")]
    NoPush,
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Project(#[from] crate::native::project::Error),
    #[error(transparent)]
    Push(#[from] crate::push::Error),
    #[error(transparent)]
    Source(#[from] crate::native::SourceError),
    #[error("too many connections from this device")]
    TooManyStreams,
    #[error("sign in again")]
    Unauthorized,
    #[error(transparent)]
    Update(#[from] update::Error),
    #[error(transparent)]
    Upload(#[from] uploads::Error),
    // keep-sorted end
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Agent(error) => error.status(),
            Self::Changes(error) => error.status(),
            Self::GitHub(error) => error.status(),
            Self::Project(error) => error.status(),
            Self::Source(error) => error.status(),
            Self::TooManyStreams => StatusCode::TOO_MANY_REQUESTS,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Auth(auth::Error::RateLimited | auth::Error::NearbyBusy) => {
                StatusCode::TOO_MANY_REQUESTS
            }
            Self::Auth(
                auth::Error::NearbyExhausted | auth::Error::NoPairing | auth::Error::RelayKeysTaken,
            ) => StatusCode::CONFLICT,
            Self::Auth(auth::Error::UnknownNearby) => StatusCode::NOT_FOUND,
            Self::Auth(auth::Error::UnknownDevice) => StatusCode::FORBIDDEN,
            Self::Auth(auth::Error::Links(auth::links::Error::UnknownHost)) => {
                StatusCode::NOT_FOUND
            }
            Self::Auth(
                auth::Error::Links(auth::links::Error::Busy | auth::links::Error::TooMany)
                | auth::Error::HostRelay(
                    auth::host_relays::Error::Busy | auth::host_relays::Error::TooMany,
                ),
            ) => StatusCode::TOO_MANY_REQUESTS,
            Self::Auth(auth::Error::SshAccess(
                crate::ssh_access::Error::ServerOff | crate::ssh_access::Error::Unsupported,
            )) => StatusCode::CONFLICT,
            Self::Auth(
                auth::Error::Store { .. }
                | auth::Error::StoreFormat { .. }
                | auth::Error::Random(_)
                | auth::Error::SshAccess(
                    crate::ssh_access::Error::File { .. }
                    | crate::ssh_access::Error::Linked { .. }
                    | crate::ssh_access::Error::NoHome
                    | crate::ssh_access::Error::TooLarge { .. }
                    | crate::ssh_access::Error::UnknownUser,
                ),
            ) => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Fleet(error) => fleet_status(error),
            Self::Update(update::Error::AppClosed) => StatusCode::CONFLICT,
            Self::App(crate::app::Error::Favorites(_)) => StatusCode::BAD_REQUEST,
            Self::App(_) | Self::Upload(uploads::Error::Write(_)) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
            Self::Auth(_) | Self::Folder | Self::Invalid(_) | Self::Push(_) | Self::Upload(_) => {
                StatusCode::BAD_REQUEST
            }
            Self::Hub(crate::hub::Error::UnknownChat | crate::hub::Error::UnknownWorkspace) => {
                StatusCode::NOT_FOUND
            }
            Self::Hub(crate::hub::Error::Convert(
                crate::hub::ConvertError::AlreadyConverting
                | crate::hub::ConvertError::Platform
                | crate::hub::ConvertError::Refused(_),
            ))
            | Self::Hub(crate::hub::Error::SessionOnHerdr2) => StatusCode::CONFLICT,
            Self::Hub(error) if error.worktree_kept() => StatusCode::CONFLICT,
            Self::Hub(_) | Self::NoPush => StatusCode::SERVICE_UNAVAILABLE,
        };
        // The request line only has the status. A computer without push
        // answers every phone that registers, which says nothing new.
        if status.is_server_error() && !matches!(self, Self::NoPush) {
            tracing::warn!(status = status.as_u16(), error = %self, "request failed");
        }
        (status, axum::Json(json!({ "error": self.to_string() }))).into_response()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests;
