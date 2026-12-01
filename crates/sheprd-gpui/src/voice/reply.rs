//! Reads an agent's answer aloud while it is still arriving: each piece
//! `SpeechChunks` cuts goes to the speaking voice as soon as it is complete,
//! the first plays as its response streams in, and the next two download
//! while one plays, so speech starts with the first sentence and runs on
//! without gaps. Without a voice account macOS's own voice reads the pieces.
//!
//! The UI thread only cuts pieces and queues them; a worker per answer
//! loads the account, plays, and starts downloads, each on its own thread.
use super::{Account, Kind, Session, chunks::SpeechChunks, request_speech, stream};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    process::Stdio,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// How many pieces download ahead of the one playing.
const AHEAD: usize = 2;
const POLL: Duration = Duration::from_millis(10);

/// An answer read aloud. `begin` starts one, `feed` and `finish` hand it
/// the text as it grows, and the state readers are cheap enough to poll on
/// every animation frame.
#[derive(Default)]
pub(crate) struct SpokenReply {
    current: Option<Current>,
}

struct Current {
    chunks: SpeechChunks,
    shared: Arc<Shared>,
}

impl SpokenReply {
    /// Starts reading a new answer, stopping the previous one and any
    /// message being read aloud.
    pub(crate) fn begin(&mut self) {
        self.stop();
        let Some(session) = Session::begin(Kind::Conversation) else {
            return;
        };
        let shared = Arc::new(Shared {
            session,
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
        });
        let worker = shared.clone();
        if let Err(err) = std::thread::Builder::new()
            .name("voice-reply".into())
            .spawn(move || run(&worker))
        {
            let mut state = shared.lock();
            state.problem = Some(err.to_string());
            state.done = true;
        }
        self.current = Some(Current {
            chunks: SpeechChunks::default(),
            shared,
        });
    }

    /// The answer so far.
    pub(crate) fn feed(&mut self, answer: &str) {
        if let Some(current) = &mut self.current {
            let pieces = current.chunks.next(answer);
            current.shared.add(pieces, false);
        }
    }

    /// The whole answer: what is left of it is read too.
    pub(crate) fn finish(&mut self, answer: &str) {
        if let Some(current) = &mut self.current {
            let pieces = current.chunks.finish(answer);
            current.shared.add(pieces, true);
        }
    }

    /// Stops reading at once, cancels downloads, and forgets the answer.
    pub(crate) fn stop(&mut self) {
        if let Some(current) = self.current.take() {
            current.shared.session.stop();
            current.shared.wake.notify_all();
        }
    }

    /// True from the first piece until the last is read.
    pub(crate) fn speaking(&self) -> bool {
        self.read(|s| !s.done && (s.saying.is_some() || !s.queue.is_empty()))
            .unwrap_or(false)
    }

    /// The piece being read now.
    pub(crate) fn saying(&self) -> Option<String> {
        self.read(|s| s.saying.clone()).flatten()
    }

    /// Everything read so far, for the caption.
    pub(crate) fn said(&self) -> String {
        self.read(|s| s.said.clone()).unwrap_or_default()
    }

    /// Why the speaking voice failed, if it did; the rest was read by the
    /// system voice instead.
    pub(crate) fn problem(&self) -> Option<String> {
        self.read(|s| s.problem.clone()).flatten()
    }

    /// Whether nothing more will be read: the finished answer was read to
    /// its end, or other playback took over.
    pub(crate) fn done(&self) -> bool {
        self.read(|s| s.done).unwrap_or(false)
    }

    fn read<T>(&self, read: impl FnOnce(&State) -> T) -> Option<T> {
        self.current.as_ref().map(|c| read(&c.shared.lock()))
    }
}

impl Drop for SpokenReply {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Shared {
    session: Session,
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    queue: Queue<Fetch>,
    voice: Voice,
    saying: Option<String>,
    said: String,
    problem: Option<String>,
    complete: bool,
    done: bool,
}

#[derive(Clone, Default)]
enum Voice {
    /// The account is still loading.
    #[default]
    Unknown,
    Account(Account),
    /// macOS's `say`.
    System,
    Silent,
}

impl Voice {
    fn fallback() -> Self {
        if cfg!(target_os = "macos") {
            Self::System
        } else {
            Self::Silent
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn add(self: &Arc<Self>, pieces: Vec<String>, complete: bool) {
        if self.session.cancelled() {
            return;
        }
        let mut state = self.lock();
        for piece in pieces {
            state.queue.push(piece);
        }
        state.complete |= complete;
        self.prefetch(&mut state);
        drop(state);
        self.wake.notify_all();
    }

    fn prefetch(&self, state: &mut State) {
        if let Voice::Account(account) = &state.voice {
            let account = account.clone();
            let agent = self.session.agent().clone();
            state
                .queue
                .prefetch(|text| Download::start(account.clone(), text.to_owned(), agent.clone()));
        }
    }

    fn cancelled(&self) -> bool {
        self.session.cancelled()
    }

    /// Waits for the next piece; `None` once the answer is over.
    fn next(&self) -> Option<(Piece<Fetch>, Voice)> {
        let mut state = self.lock();
        loop {
            if self.cancelled() {
                return None;
            }
            if let Some(piece) = state.queue.pop() {
                state.saying = Some(piece.text.clone());
                self.prefetch(&mut state);
                return Some((piece, state.voice.clone()));
            }
            if state.complete {
                return None;
            }
            state = self
                .wake
                .wait_timeout(state, Duration::from_millis(50))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// The speaking voice failed: say why and read the rest without it.
    fn fall_back(&self, problem: String) {
        let mut state = self.lock();
        state.problem = Some(problem);
        state.voice = Voice::fallback();
        state.queue.forget_audio();
    }
}

fn run(shared: &Shared) {
    let voice = match super::load() {
        Ok(Some(account)) if account.valid() => Voice::Account(account),
        Ok(_) => Voice::fallback(),
        Err(err) => {
            shared.lock().problem = Some(err.to_string());
            Voice::fallback()
        }
    };
    {
        let mut state = shared.lock();
        state.voice = voice;
        shared.prefetch(&mut state);
    }
    let mut output = None;
    while let Some((piece, voice)) = shared.next() {
        let mut voice = voice;
        if let Voice::Account(account) = &voice {
            let fetch = piece.audio.unwrap_or_else(|| {
                Download::start(
                    account.clone(),
                    piece.text.clone(),
                    shared.session.agent().clone(),
                )
            });
            if let Err(problem) = play_streamed(shared, &fetch, &mut output) {
                if shared.cancelled() {
                    break;
                }
                shared.fall_back(problem);
                voice = Voice::fallback();
            }
        }
        if let Voice::System = voice
            && let Err(err) = say(&piece.text, shared)
        {
            shared.lock().problem = Some(err.to_string());
        }
        if shared.cancelled() {
            break;
        }
        let mut state = shared.lock();
        if !state.said.is_empty() {
            state.said.push(' ');
        }
        state.said.push_str(&piece.text);
        if state.queue.is_empty() {
            state.saying = None;
        }
    }
    // Dropping the output cuts whatever is still queued in it.
    drop(output);
    let mut state = shared.lock();
    state.saying = None;
    state.queue = Queue::default();
    state.done = true;
}

/// Plays one downloaded piece, returning once it is queued and either the
/// next piece is waiting or the audio ran out.
fn play_streamed(
    shared: &Shared,
    fetch: &Fetch,
    output: &mut Option<(rodio::MixerDeviceSink, rodio::Player)>,
) -> Result<(), String> {
    if output.is_none() {
        *output = Some(stream::output().map_err(|e| e.to_string())?);
    }
    let Some((_, player)) = output.as_ref() else {
        return Ok(());
    };
    let reader = Bytes {
        download: fetch.0.clone(),
        at: 0,
    };
    if let Err(err) = stream::enqueue(reader, &shared.session, player) {
        return Err(fetch.0.failure().unwrap_or_else(|| err.to_string()));
    }
    while !player.empty() && !shared.cancelled() && shared.lock().queue.is_empty() {
        std::thread::sleep(POLL);
    }
    Ok(())
}

/// Reads `text` with `/usr/bin/say`, killed as soon as playback stops.
fn say(text: &str, shared: &Shared) -> io::Result<()> {
    let mut child = sheprd_client::new_command("/usr/bin/say")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Text on standard input, so a piece starting with "-" is not an option.
    let written = child
        .stdin
        .take()
        .map_or(Ok(()), |mut input| input.write_all(text.as_bytes()));
    loop {
        if written.is_err() || shared.cancelled() {
            let _ = child.kill();
            child.wait()?;
            return written;
        }
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        std::thread::sleep(POLL);
    }
}

/// A speech download that a player can read while it is still arriving.
struct Download {
    state: Mutex<Fetched>,
    arrived: Condvar,
    abandoned: AtomicBool,
}

#[derive(Default)]
struct Fetched {
    bytes: Vec<u8>,
    done: bool,
    failed: Option<String>,
}

/// A queued piece's download; dropping it abandons the download.
struct Fetch(Arc<Download>);

impl Drop for Fetch {
    fn drop(&mut self) {
        self.0.abandoned.store(true, Ordering::Release);
        self.0.arrived.notify_all();
    }
}

impl Download {
    fn start(account: Account, text: String, agent: ureq::Agent) -> Fetch {
        let download = Arc::new(Self {
            state: Mutex::new(Fetched::default()),
            arrived: Condvar::new(),
            abandoned: AtomicBool::new(false),
        });
        let worker = download.clone();
        let spawned = std::thread::Builder::new()
            .name("voice-fetch".into())
            .spawn(move || {
                let failed = worker.fetch(&account, &text, &agent).err();
                let mut state = worker.lock();
                state.done = true;
                state.failed = failed;
                drop(state);
                worker.arrived.notify_all();
            });
        if let Err(err) = spawned {
            let mut state = download.lock();
            state.done = true;
            state.failed = Some(err.to_string());
        }
        Fetch(download)
    }

    fn lock(&self) -> MutexGuard<'_, Fetched> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn fetch(&self, account: &Account, text: &str, agent: &ureq::Agent) -> Result<(), String> {
        let mut reader = request_speech(account, text, agent).map_err(|e| e.to_string())?;
        let mut buffer = vec![0; 16 * 1024];
        while !self.abandoned.load(Ordering::Acquire) {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    self.lock().bytes.extend_from_slice(&buffer[..read]);
                    self.arrived.notify_all();
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => return Err(super::Error::Stream(err).to_string()),
            }
        }
        Ok(())
    }

    fn failure(&self) -> Option<String> {
        self.lock().failed.clone()
    }
}

/// Reads a download from the start, waiting for bytes still to come.
struct Bytes {
    download: Arc<Download>,
    at: usize,
}

impl Read for Bytes {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let download = &self.download;
        let mut state = download.lock();
        loop {
            if self.at < state.bytes.len() {
                let read = buffer.len().min(state.bytes.len() - self.at);
                buffer[..read].copy_from_slice(&state.bytes[self.at..self.at + read]);
                self.at += read;
                return Ok(read);
            }
            if let Some(failed) = &state.failed {
                return Err(io::Error::other(failed.clone()));
            }
            if state.done || download.abandoned.load(Ordering::Acquire) {
                return Ok(0);
            }
            state = download
                .arrived
                .wait_timeout(state, Duration::from_millis(50))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

/// The pieces waiting to be read, in order, with the next few downloading.
struct Queue<F> {
    waiting: VecDeque<Piece<F>>,
}

impl<F> Default for Queue<F> {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
        }
    }
}

struct Piece<F> {
    text: String,
    audio: Option<F>,
}

impl<F> Queue<F> {
    fn push(&mut self, text: String) {
        self.waiting.push_back(Piece { text, audio: None });
    }

    /// Starts the downloads of the next `AHEAD` pieces that lack one.
    fn prefetch(&mut self, mut fetch: impl FnMut(&str) -> F) {
        for piece in self.waiting.iter_mut().take(AHEAD) {
            if piece.audio.is_none() {
                piece.audio = Some(fetch(&piece.text));
            }
        }
    }

    fn pop(&mut self) -> Option<Piece<F>> {
        self.waiting.pop_front()
    }

    fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Drops every download, for a voice that no longer needs them.
    fn forget_audio(&mut self) {
        for piece in &mut self.waiting {
            piece.audio = None;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::voice::{Answer, Provider, speech_request};

    #[test]
    fn the_next_two_pieces_download_while_one_plays() {
        let mut queue = Queue::default();
        let started = std::cell::RefCell::new(Vec::new());
        let mut fetch = |text: &str| {
            started.borrow_mut().push(text.to_owned());
            text.to_owned()
        };
        queue.push("a".into());
        queue.prefetch(&mut fetch);
        let first = queue.pop().unwrap();
        assert_eq!(first.audio.as_deref(), Some("a"));
        queue.prefetch(&mut fetch);
        for text in ["b", "c", "d"] {
            queue.push(text.into());
            queue.prefetch(&mut fetch);
        }
        // "a" plays; "b" and "c" download; "d" waits.
        assert_eq!(*started.borrow(), ["a", "b", "c"]);
        let second = queue.pop().unwrap();
        assert_eq!(second.audio.as_deref(), Some("b"));
        queue.prefetch(&mut fetch);
        assert_eq!(*started.borrow(), ["a", "b", "c", "d"]);
        let rest: Vec<_> = std::iter::from_fn(|| queue.pop()).map(|p| p.text).collect();
        assert_eq!(rest, ["c", "d"]);
        assert!(queue.is_empty());
    }

    #[test]
    fn falling_back_drops_the_downloads() {
        let mut queue = Queue::default();
        for text in ["a", "b", "c"] {
            queue.push(text.into());
        }
        queue.prefetch(|t| t.to_owned());
        queue.forget_audio();
        assert!(std::iter::from_fn(|| queue.pop()).all(|p| p.audio.is_none()));
    }

    #[test]
    fn a_reader_follows_a_download_as_it_arrives() {
        let download = Arc::new(Download {
            state: Mutex::new(Fetched::default()),
            arrived: Condvar::new(),
            abandoned: AtomicBool::new(false),
        });
        let mut reader = Bytes {
            download: download.clone(),
            at: 0,
        };
        let writer = download.clone();
        let feeder = std::thread::spawn(move || {
            for part in [b"ab".as_slice(), b"cd"] {
                std::thread::sleep(Duration::from_millis(20));
                writer.lock().bytes.extend_from_slice(part);
                writer.arrived.notify_all();
            }
            writer.lock().done = true;
            writer.arrived.notify_all();
        });
        let mut all = Vec::new();
        reader.read_to_end(&mut all).unwrap();
        feeder.join().unwrap();
        assert_eq!(all, b"abcd");
    }

    #[test]
    fn a_failed_download_is_an_error_for_its_reader() {
        let download = Arc::new(Download {
            state: Mutex::new(Fetched {
                bytes: b"ab".to_vec(),
                done: true,
                failed: Some("HTTP 401".into()),
            }),
            arrived: Condvar::new(),
            abandoned: AtomicBool::new(false),
        });
        let mut reader = Bytes { download, at: 0 };
        let mut buffer = [0; 8];
        assert_eq!(reader.read(&mut buffer).unwrap(), 2);
        assert_eq!(
            reader.read(&mut buffer).unwrap_err().to_string(),
            "HTTP 401"
        );
    }

    #[test]
    fn every_provider_asks_for_its_quickest_answer() {
        let account = |provider| Account {
            provider,
            voice: provider.default_voice().into(),
            key: secrecy::SecretString::from("key").into(),
        };
        let (_, body, answer) = speech_request(&account(Provider::ElevenLabs), "Hi.");
        assert_eq!(body["model_id"], "eleven_flash_v2_5");
        assert_eq!(answer, Answer::Mp3);
        let (_, body, answer) = speech_request(&account(Provider::OpenAI), "Hi.");
        assert_eq!(body["response_format"], "pcm");
        assert_eq!(answer, Answer::Pcm(24_000));
        let (url, _, answer) = speech_request(&account(Provider::Deepgram), "Hi.");
        assert!(url.contains("encoding=linear16&container=none&sample_rate=24000"));
        assert_eq!(answer, Answer::Pcm(24_000));
        let (url, _, answer) = speech_request(&account(Provider::Gemini), "Hi.");
        assert!(url.ends_with(":streamGenerateContent?alt=sse"));
        assert_eq!(answer, Answer::Events);
    }

    #[test]
    fn a_stopped_reply_reports_nothing() {
        let reply = SpokenReply::default();
        assert!(!reply.speaking());
        assert!(!reply.done());
        assert_eq!(reply.saying(), None);
        assert_eq!(reply.said(), "");
    }
}
