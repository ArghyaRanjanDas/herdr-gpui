//! The app's one traces watcher: a thread that keeps this computer's index
//! of agent sessions current as agents write (`sheprd_traces::watch`) and
//! leaves the latest snapshot in a mailbox. Windows look at the mailbox's
//! generation every tick, so a new message shows within a frame of being
//! indexed; only the newest snapshot is kept, never a queue of them.

use super::host_filter;
use super::replication;
use sheprd_client::device_tags::TaggedHost;
use sheprd_client::herdr::AgentKind;
use sheprd_traces::{
    Activity, Host, Session, Store, StoreReadPool, StoreWriter, StoreWriterHandle, redact::Redactor,
};
use std::{
    ops::ControlFlow,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

/// How far back the chart can look.
pub(crate) const HISTORY_DAYS: i64 = 365;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// What the index held after a pass.
#[derive(Clone, Debug, Default)]
pub(crate) struct Snapshot {
    /// Most recently updated first, at most [`sheprd_traces::MAX_LIMIT`].
    pub sessions: Vec<Session>,
    /// Per day and agent, oldest first.
    pub activity: Vec<Activity>,
    pub hosts: Vec<TaggedHost>,
    pub local_host: Option<String>,
    pub routes: std::collections::BTreeMap<String, String>,
}

/// The watcher's state as windows see it.
#[derive(Clone, Debug)]
pub(crate) enum Status {
    Starting,
    Ready(Arc<Snapshot>),
    /// The index could not be opened or watched; why, for display.
    Failed(String),
}

pub(super) struct Mailbox {
    status: Mutex<Status>,
    generation: AtomicU64,
}

impl Mailbox {
    pub(super) fn put(&self, status: Status) {
        if let Ok(mut slot) = self.status.lock() {
            *slot = status;
        }
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub(super) fn changed(&self) {
        self.generation.fetch_add(1, Ordering::Release);
    }
}

/// The global that owns the watcher thread; dropping it stops the thread.
pub(crate) struct Service {
    mailbox: Arc<Mailbox>,
    readers: Option<StoreReadPool>,
    replication: replication::Replication,
    stop: Arc<AtomicBool>,
    tags: host_filter::Publisher,
    writer: Arc<Mutex<Option<StoreWriterHandle>>>,
}

impl gpui::Global for Service {}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Service {
    /// Starts watching this computer's agent sessions.
    pub(crate) fn install(cx: &mut gpui::App) {
        // Pure environment/path resolution; opening the file stays on workers.
        let index_path = sheprd_traces::path();
        let readers = index_path.as_ref().map(StoreReadPool::new);
        let worker_path = index_path;
        let mailbox = Arc::new(Mailbox {
            status: Mutex::new(Status::Starting),
            generation: AtomicU64::new(1),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let writer = Arc::new(Mutex::new(None));
        let (shared, flag, writer_slot) = (mailbox.clone(), stop.clone(), writer.clone());
        let started = thread::Builder::new()
            .name("sheprd-traces".into())
            .spawn(move || {
                if let Err(error) = run(&shared, &flag, worker_path.as_deref(), &writer_slot) {
                    tracing::warn!(%error, "traces watcher stopped");
                    shared.put(Status::Failed(error.to_string()));
                }
            });
        if let Err(error) = started {
            mailbox.put(Status::Failed(error.to_string()));
        }
        cx.set_global(Self {
            mailbox,
            readers,
            replication: Default::default(),
            stop,
            tags: Default::default(),
            writer,
        });
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                cx.update(|cx| {
                    use gpui::BorrowAppContext as _;
                    let wanted = replication::wanted(cx);
                    let status = cx.global::<Self>().status();
                    let tags = host_filter::wanted(cx, &status);
                    cx.update_global::<Self, _>(|service, _| {
                        let writer = service.writer_handle();
                        let readers = service.readers.as_ref();
                        service.replication.poll(
                            wanted,
                            &service.mailbox,
                            writer.as_ref(),
                            readers,
                        );
                        service
                            .tags
                            .poll(tags, &service.mailbox, writer.as_ref(), readers);
                    });
                });
            }
        })
        .detach();
    }

    /// Changes each time the status does.
    pub(crate) fn generation(&self) -> u64 {
        self.mailbox.generation.load(Ordering::Acquire)
    }

    pub(crate) fn status(&self) -> Status {
        self.mailbox
            .status
            .lock()
            .map(|status| status.clone())
            .unwrap_or(Status::Starting)
    }

    pub(super) fn peers(&self) -> Vec<replication::Report> {
        self.replication.reports()
    }

    pub(super) fn read_pool(&self) -> Option<StoreReadPool> {
        self.readers.clone()
    }

    fn writer_handle(&self) -> Option<StoreWriterHandle> {
        self.writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    #[cfg(test)]
    pub(super) fn fixture(
        path: std::path::PathBuf,
        snapshot: Snapshot,
    ) -> (Self, impl Fn(Snapshot)) {
        let mailbox = Arc::new(Mailbox {
            status: Mutex::new(Status::Ready(Arc::new(snapshot))),
            generation: AtomicU64::new(1),
        });
        let shared = mailbox.clone();
        (
            Self {
                mailbox,
                readers: Some(StoreReadPool::new(path)),
                replication: Default::default(),
                stop: Arc::new(AtomicBool::new(false)),
                tags: Default::default(),
                writer: Arc::new(Mutex::new(None)),
            },
            move |snapshot| shared.put(Status::Ready(Arc::new(snapshot))),
        )
    }
}

fn run(
    mailbox: &Mailbox,
    stop: &AtomicBool,
    path: Option<&Path>,
    writer_slot: &Mutex<Option<StoreWriterHandle>>,
) -> sheprd_traces::Result<()> {
    let path = path.ok_or(sheprd_traces::Error::NoStateDirectory)?;
    let state = path
        .parent()
        .ok_or(sheprd_traces::Error::NoStateDirectory)?;
    let home = std::env::home_dir().ok_or(sheprd_traces::Error::NoStateDirectory)?;
    let mut writer = StoreWriter::start(path)?;
    let handle = writer.handle();
    *writer_slot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handle.clone());
    let reader = Store::open_read_only(path)?.ok_or(sheprd_traces::Error::NoStateDirectory)?;
    let host = Host::local(state)?;
    let cwd = std::env::current_dir().map_err(|source| sheprd_traces::Error::Io {
        path: ".".into(),
        source,
    })?;
    let roots = sheprd_traces::configured_roots(&home, &cwd, sheprd_client::login_env::var);
    let redactor = Redactor::new(Some(&home));
    // What was indexed before, shown while the first scan runs.
    mailbox.put(Status::Ready(Arc::new(snapshot(&reader)?)));
    let result = sheprd_traces::watch_with_writer(
        &reader,
        &handle,
        &host,
        &roots,
        &redactor,
        stop,
        now,
        |store, _tick| {
            if stop.load(Ordering::Acquire) {
                return ControlFlow::Break(());
            }
            // Idle rescans also pick up writes made by an incoming exchange
            // in another process, even when no local agent file changed.
            match snapshot(store) {
                Ok(snapshot) => mailbox.put(Status::Ready(Arc::new(snapshot))),
                Err(error) => tracing::warn!(%error, "traces snapshot failed"),
            }
            ControlFlow::Continue(())
        },
    );
    *writer_slot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    drop(reader);
    writer.shutdown_fast(Duration::from_millis(500));
    result
}

pub(super) fn snapshot(store: &Store) -> sheprd_traces::Result<Snapshot> {
    Ok(Snapshot {
        sessions: store.sessions(None::<AgentKind>, sheprd_traces::MAX_LIMIT)?,
        activity: store.activity_for(now() - HISTORY_DAYS * DAY_MS, now(), None)?,
        hosts: store.hosts()?,
        local_host: store.local_host_id()?,
        routes: store
            .sync_peers()?
            .into_iter()
            .filter_map(|peer| Some((peer.route, peer.host_id?)))
            .collect(),
    })
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
