//! Pictures and formulas a chat draws: the agent's images, web pictures, and
//! math, turned into textures off the UI thread, and the grammars of its
//! code. Images come from the program and are untrusted: one is decoded with
//! the same pixel and memory caps as a pane's graphics.
//!
//! Each visual is keyed by a hash of what it draws, so a message that keeps
//! streaming does not redraw a formula it already finished. Formulas follow
//! the theme: a theme change redraws them while the old texture stays up.
//! Diagrams are drawn by the view from their charts, kept here by the same
//! identity ([`super::diagram`]).

use super::rich::MathMode;
use crate::config::{FontConfig, Theme};
use base64::Engine as _;
use gpui::RenderImage;
use image::{ImageFormat, ImageReader, Limits};
use sheprd_chat_protocol::{Image, ImageType};
mod remote;
pub(crate) mod thumbnail;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// Decoded bytes one image may allocate.
const MAX_DECODE_BYTES: u64 = 128 * 1024 * 1024;
/// Pixels on a side of a decoded image.
const MAX_IMAGE_SIDE: u32 = 8_192;
/// Visuals a window prepares at once, across all its chats; the rest wait
/// their turn.
pub(crate) const MAX_RUNNING: usize = 2;
/// Rich entries admitted per pane, including queued work and failures.
pub(crate) const MAX_RICH_VISUALS: usize = 128;
/// Retained formula textures per pane; images keep their own limits.
pub(crate) const MAX_MATH_TEXTURE_BYTES: usize = 64 * 1024 * 1024;

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    // keep-sorted start
    #[error("the image is not valid base64")]
    Base64(#[source] base64::DecodeError),
    #[error("the image could not be decoded")]
    Decode(#[source] image::ImageError),
    #[error("the picture could not be fetched")]
    Fetch(#[source] Box<ureq::Error>),
    #[error("the formula could not be drawn: {0}")]
    Math(String),
    #[error("the formula exceeds the rendering limits")]
    MathLimit,
    #[error("the formula could not be parsed")]
    MathParse(#[source] ratex_parser::ParseError),
    #[error("the address does not answer with a picture")]
    NotAnImage,
    #[error("the formula renderer failed")]
    Panicked,
    #[error(transparent)]
    Thumbnail(#[from] thumbnail::Error),
    // keep-sorted end
}

/// A visual's identity: a hash of what it draws.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct VisualId(u64);

impl VisualId {
    pub(crate) fn of(content: impl Hash) -> Self {
        let mut hasher = DefaultHasher::new();
        content.hash(&mut hasher);
        Self(hasher.finish())
    }
}

/// What a visual is drawn from.
#[derive(Clone, Debug)]
pub(crate) enum Source {
    Image(Image),
    Code {
        language: String,
        source: Arc<str>,
    },
    Math {
        source: Arc<str>,
        mode: MathMode,
    },
    /// A picture on the web, asked for by the user.
    Remote(crate::browser::WebUrl),
    Thumbnail(crate::window::FileLink),
}

impl Source {
    /// Code, math, and thumbnails count against the rich budget; math also against the
    /// texture budget.
    fn kind(&self) -> Kind {
        match self {
            Self::Code { .. } => Kind::Code,
            Self::Math { .. } => Kind::Math,
            Self::Thumbnail(_) => Kind::Thumbnail,
            Self::Image(_) | Self::Remote(_) => Kind::Other,
        }
    }
}

/// A texture and the size it is drawn at, in points.
#[derive(Clone)]
pub(crate) struct Drawn {
    pub(crate) texture: Arc<RenderImage>,
    pub(crate) width: f32,
    pub(crate) height: f32,
    /// Distance from the top to the mathematical baseline, when this is math.
    pub(crate) baseline: Option<f32>,
}

/// Prepared by the same bounded worker queue; code has no GPU texture.
pub(crate) enum Output {
    Image(Drawn),
    Thumbnail(thumbnail::Preview),
    Code(Vec<Vec<crate::review::highlight::Span>>),
}

impl Output {
    /// Bytes of its texture; code has none.
    fn texture_bytes(&self) -> usize {
        match self {
            Self::Image(drawn) => drawn
                .texture
                .as_bytes(0)
                .map_or(usize::MAX, |bytes| bytes.len()),
            Self::Thumbnail(preview) => preview
                .image
                .as_ref()
                .as_ref()
                .ok()
                .and_then(|drawn| drawn.texture.as_bytes(0))
                .map_or(0, |bytes| bytes.len()),
            Self::Code(_) => 0,
        }
    }

    fn texture(self) -> Option<Arc<RenderImage>> {
        match self {
            Self::Image(drawn) => Some(drawn.texture),
            Self::Thumbnail(preview) => preview
                .image
                .as_ref()
                .as_ref()
                .ok()
                .map(|drawn| drawn.texture.clone()),
            Self::Code(_) => None,
        }
    }
}

/// What the view shows for a visual now.
pub(crate) enum Shown<'a> {
    Pending,
    Ready(&'a Drawn),
    Failed(&'a Error),
}

/// The theme formulas are drawn in: their size and ink.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MathStyle {
    size: f32,
    text: u32,
}

impl MathStyle {
    pub(crate) fn of(theme: &Theme, font: &FontConfig) -> Self {
        Self {
            size: font.size,
            text: theme.foreground,
        }
    }
}

/// One visual to prepare in the background, and the ticket its result
/// must still match when it lands.
pub(crate) struct Job {
    pub(crate) id: VisualId,
    pub(crate) ticket: u64,
    work: Work,
}

enum Work {
    Image(Image),
    Code(String, Arc<str>),
    Math(Arc<str>, MathMode, Arc<MathStyle>),
    Remote(crate::browser::WebUrl),
    Thumbnail(crate::window::FileLink, Option<thumbnail::Preview>),
}

impl Job {
    /// Runs on the background executor.
    pub(crate) fn run(self) -> (VisualId, u64, Result<Output>) {
        let drawn = match self.work {
            Work::Image(image) => decode(&image).map(Output::Image),
            Work::Code(language, source) => {
                Ok(Output::Code(super::rich::highlight(&language, &source)))
            }
            Work::Math(source, mode, style) => catch_unwind(AssertUnwindSafe(|| {
                super::rich::draw_math(&source, mode, style.size, style.text)
            }))
            .unwrap_or(Err(Error::Panicked))
            .map(Output::Image),
            Work::Remote(url) => remote::fetch(&url).map(Output::Image),
            Work::Thumbnail(file, previous) => {
                Ok(Output::Thumbnail(thumbnail::refresh(&file, previous)))
            }
        };
        (self.id, self.ticket, drawn)
    }
}

/// Decodes an image into a texture, at its own pixel size in points.
pub(crate) fn decode(image: &Image) -> Result<Drawn> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&image.data)
        .map_err(Error::Base64)?;
    let format = match image.kind {
        ImageType::Gif => ImageFormat::Gif,
        ImageType::Jpeg => ImageFormat::Jpeg,
        ImageType::Png => ImageFormat::Png,
        ImageType::Webp => ImageFormat::WebP,
    };
    decode_bytes(bytes, format)
}

/// Decodes `bytes` of `format` within the pixel and memory caps.
fn decode_bytes(bytes: Vec<u8>, format: ImageFormat) -> Result<Drawn> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let pixels = reader.decode().map_err(Error::Decode)?.into_rgba8();
    let (width, height) = pixels.dimensions();
    let texture = crate::terminal_painter::texture(crate::terminal_painter::fit_bgra(pixels));
    Ok(Drawn {
        texture: Arc::new(texture),
        width: width as f32,
        height: height as f32,
        baseline: None,
    })
}

enum Phase {
    Queued,
    Running(u64),
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Code,
    Math,
    Other,
    Thumbnail,
}

struct Item {
    checked_at: Option<Instant>,
    kind: Kind,
    phase: Phase,
    /// What is drawn now; a formula keeps its old texture while it redraws.
    shown: Option<Result<Output>>,
    /// Kept for a formula, which redraws with the theme; an image's bytes
    /// leave with its job.
    source: Option<Source>,
    /// Bytes of a valid formula the texture budget refused. It is drawn again
    /// once it is on screen and that much room exists, never every frame.
    refused_bytes: usize,
}

impl Item {
    /// Bytes of the texture drawn now.
    fn shown_bytes(&self) -> usize {
        self.shown
            .as_ref()
            .and_then(|shown| shown.as_ref().ok())
            .map_or(0, Output::texture_bytes)
    }
}

/// The visuals of one chat, by identity.
#[derive(Default)]
pub(crate) struct Visuals {
    /// Tells this pane's results from those of a pane recreated with the same
    /// target, whose tickets start over. Survives reconnects, unlike a pane.
    pub(crate) generation: Rc<()>,
    items: HashMap<VisualId, Item>,
    /// A preparation pass requests new visuals before it knows which old
    /// ones remain. Stage bounded overflow until retain frees those slots.
    deferred: HashMap<VisualId, Source>,
    math_bytes: usize,
    /// Textures no longer drawn, for the window to drop from the atlas.
    released: Vec<Arc<RenderImage>>,
    // Keep tickets even when a streamed revision forgets its old item: the
    // work is still in flight and must continue to occupy its worker slot.
    running: HashSet<u64>,
    rich_count: usize,
    style: Option<Arc<MathStyle>>,
    /// Diagram fences parsed, by the same identity as the rest.
    pub(crate) charts: super::diagram::Charts,
    tickets: u64,
    /// What the lazy list drew last frame, which goes first and may push out
    /// history. Its sources share the prepared bodies' text.
    visible: RefCell<HashMap<VisualId, Source>>,
}

impl Visuals {
    /// Starts a frame's demand; the rows it draws then ask for their visuals.
    pub(crate) fn begin_frame(&self) {
        self.visible.borrow_mut().clear();
    }

    /// Notes that a row on screen draws `id`, a formula or code block. It is
    /// admitted with the next jobs, rebuilt if it was evicted.
    pub(crate) fn request_visible(&self, id: VisualId, source: Source) {
        let mut visible = self.visible.borrow_mut();
        if visible.len() < MAX_RICH_VISUALS {
            visible.entry(id).or_insert(source);
        }
    }

    /// Drops a visual to make room. One still running keeps its worker slot
    /// until it finishes, and its ticket cannot match a later admission.
    fn evict(&mut self, id: VisualId) {
        let Some(mut item) = self.items.remove(&id) else {
            return;
        };
        if item.kind != Kind::Other {
            self.rich_count -= 1;
        }
        if let Some(Ok(drawn)) = item.shown.take() {
            if item.kind == Kind::Math {
                self.math_bytes = self.math_bytes.saturating_sub(drawn.texture_bytes());
            }
            self.released.extend(drawn.texture());
        }
    }

    /// Admits what is on screen, evicting history when the budget is full,
    /// and queues refused formulas again where room now exists.
    fn admit_visible(&mut self, visible: &HashMap<VisualId, Source>) {
        for (id, source) in visible {
            if let Some(refused) = self.items.get(id).map(|item| item.refused_bytes) {
                if refused > 0 {
                    self.make_math_room(refused, visible);
                    if refused <= MAX_MATH_TEXTURE_BYTES.saturating_sub(self.math_bytes)
                        && let Some(item) = self.items.get_mut(id)
                    {
                        item.phase = Phase::Queued;
                        item.source = Some(source.clone());
                        item.refused_bytes = 0;
                    }
                }
                continue;
            }
            if self.rich_count >= MAX_RICH_VISUALS {
                // Finished work is cheaper to lose than a worker's result.
                let victim = self
                    .items
                    .iter()
                    .filter(|(id, item)| item.kind != Kind::Other && !visible.contains_key(*id))
                    .min_by_key(|(_, item)| matches!(item.phase, Phase::Running(_)))
                    .map(|(id, _)| *id);
                let Some(victim) = victim else {
                    break;
                };
                self.evict(victim);
            }
            self.want(*id, source.clone());
        }
    }

    /// Evicts drawn formulas off screen until `needed` bytes fit. A formula
    /// past the whole budget never fits, so it costs the others nothing.
    fn make_math_room(&mut self, needed: usize, visible: &HashMap<VisualId, Source>) {
        if needed > MAX_MATH_TEXTURE_BYTES {
            return;
        }
        while needed > MAX_MATH_TEXTURE_BYTES.saturating_sub(self.math_bytes) {
            let victim = self
                .items
                .iter()
                .find(|(id, item)| {
                    item.kind == Kind::Math
                        && !visible.contains_key(*id)
                        && matches!(item.phase, Phase::Done)
                        && item.shown.as_ref().is_some_and(Result::is_ok)
                })
                .map(|(id, _)| *id);
            let Some(victim) = victim else {
                break;
            };
            self.evict(victim);
        }
    }

    /// Asks for a visual; one already known is left as it is.
    pub(crate) fn want(&mut self, id: VisualId, source: Source) {
        if self.items.contains_key(&id) {
            return;
        }
        let kind = source.kind();
        if kind != Kind::Other {
            if self.rich_count >= MAX_RICH_VISUALS {
                if self.deferred.len() < MAX_RICH_VISUALS {
                    self.deferred.entry(id).or_insert(source);
                }
                return;
            }
            self.rich_count += 1;
        }
        self.items.entry(id).or_insert(Item {
            checked_at: None,
            kind,
            phase: Phase::Queued,
            shown: None,
            source: Some(source),
            refused_bytes: 0,
        });
    }

    /// Forgets the visuals no entry draws any more.
    pub(crate) fn retain(&mut self, live: &HashSet<VisualId>) {
        self.charts.retain(live);
        self.visible.get_mut().retain(|id, _| live.contains(id));
        let released = &mut self.released;
        let math_bytes = &mut self.math_bytes;
        let rich_count = &mut self.rich_count;
        self.items.retain(|id, item| {
            let keep = live.contains(id);
            if !keep {
                if item.kind != Kind::Other {
                    *rich_count -= 1;
                }
                if let Some(Ok(drawn)) = item.shown.take() {
                    if item.kind == Kind::Math {
                        *math_bytes = math_bytes.saturating_sub(drawn.texture_bytes());
                    }
                    released.extend(drawn.texture());
                }
            }
            keep
        });
        // Only this pass's live requests are eligible. Anything still over
        // budget stays source; do not retain an unbounded retry backlog.
        for (id, source) in std::mem::take(&mut self.deferred) {
            if live.contains(&id) && self.rich_count < MAX_RICH_VISUALS {
                self.want(id, source);
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.retain(&HashSet::new());
    }

    /// Whether `id` was asked for, as a web picture is once the user asks.
    pub(crate) fn wants(&self, id: VisualId) -> bool {
        self.items.contains_key(&id)
    }

    pub(crate) fn shown(&self, id: VisualId) -> Shown<'_> {
        match self.items.get(&id).and_then(|item| item.shown.as_ref()) {
            Some(Ok(Output::Image(drawn))) => Shown::Ready(drawn),
            Some(Ok(Output::Thumbnail(preview))) => match preview.image.as_ref() {
                Ok(drawn) => Shown::Ready(drawn),
                Err(error) => Shown::Failed(error),
            },
            Some(Ok(Output::Code(_))) => Shown::Pending,
            Some(Err(error)) => Shown::Failed(error),
            None => Shown::Pending,
        }
    }

    pub(crate) fn code(&self, id: VisualId) -> Option<&[Vec<crate::review::highlight::Span>]> {
        match self.items.get(&id)?.shown.as_ref()?.as_ref().ok()? {
            Output::Code(spans) => Some(spans),
            Output::Image(_) | Output::Thumbnail(_) => None,
        }
    }

    /// [`Self::jobs_within`] with the whole budget to itself.
    #[cfg(test)]
    pub(crate) fn jobs(&mut self, style: &MathStyle) -> Vec<Job> {
        self.jobs_within(MAX_RUNNING, style)
    }

    /// The jobs to start now: queued visuals, what is on screen first, at
    /// most `capacity` of them and [`MAX_RUNNING`] running here at once, with
    /// every formula queued again when the style changed.
    pub(crate) fn jobs_within(&mut self, capacity: usize, style: &MathStyle) -> Vec<Job> {
        self.jobs_at(capacity, style, Instant::now())
    }

    fn jobs_at(&mut self, capacity: usize, style: &MathStyle, now: Instant) -> Vec<Job> {
        let visible = self.visible.take();
        self.admit_visible(&visible);
        // Only visible thumbnails are polled, and only metadata is read unless
        // the background fingerprint changes. No disk I/O happens here.
        for (id, source) in &visible {
            if let Some(item) = self.items.get_mut(id)
                && item.kind == Kind::Thumbnail
                && matches!(item.phase, Phase::Done)
                && item.checked_at.is_some_and(|checked| {
                    now.saturating_duration_since(checked) >= Duration::from_secs(2)
                })
            {
                item.phase = Phase::Queued;
                item.source = Some(source.clone());
            }
        }
        let jobs = self.start_jobs(capacity, &visible, style);
        self.visible.replace(visible);
        jobs
    }

    fn start_jobs(
        &mut self,
        capacity: usize,
        visible: &HashMap<VisualId, Source>,
        style: &MathStyle,
    ) -> Vec<Job> {
        if self.style.as_deref() != Some(style) {
            self.style = Some(Arc::new(style.clone()));
            for item in self.items.values_mut() {
                if matches!(item.source, Some(Source::Math { .. })) {
                    item.phase = Phase::Queued;
                }
            }
        }
        let Some(style) = self.style.clone() else {
            return Vec::new();
        };
        let capacity = capacity.min(MAX_RUNNING.saturating_sub(self.running.len()));
        let mut jobs = Vec::new();
        for on_screen in [true, false] {
            for (id, item) in &mut self.items {
                if jobs.len() >= capacity {
                    return jobs;
                }
                if visible.contains_key(id) != on_screen || !matches!(item.phase, Phase::Queued) {
                    continue;
                }
                let work = match item.source.take() {
                    Some(Source::Math { source, mode }) => {
                        let work = Work::Math(source.clone(), mode, style.clone());
                        item.source = Some(Source::Math { source, mode });
                        work
                    }
                    Some(Source::Code { language, source }) => Work::Code(language, source),
                    Some(Source::Image(image)) => Work::Image(image),
                    Some(Source::Remote(url)) => Work::Remote(url),
                    Some(Source::Thumbnail(file)) => {
                        let previous = match item.shown.as_ref() {
                            Some(Ok(Output::Thumbnail(preview))) => Some(preview.clone()),
                            _ => None,
                        };
                        Work::Thumbnail(file, previous)
                    }
                    None => continue,
                };
                self.tickets += 1;
                item.phase = Phase::Running(self.tickets);
                self.running.insert(self.tickets);
                jobs.push(Job {
                    id: *id,
                    ticket: self.tickets,
                    work,
                });
            }
        }
        jobs
    }

    /// Takes a job's result; one overtaken by a newer job or a forgotten
    /// visual is dropped. Whether the view changed.
    pub(crate) fn finish(&mut self, id: VisualId, ticket: u64, mut drawn: Result<Output>) -> bool {
        self.running.remove(&ticket);
        let Some(item) = self.items.get(&id) else {
            if let Ok(drawn) = drawn {
                self.released.extend(drawn.texture());
            }
            return false;
        };
        if !matches!(item.phase, Phase::Running(running) if running == ticket) {
            if let Ok(drawn) = drawn {
                self.released.extend(drawn.texture());
            }
            return false;
        }
        if item.kind == Kind::Math && self.visible.borrow().contains_key(&id) {
            let new_bytes = drawn.as_ref().map_or(0, Output::texture_bytes);
            let growth = new_bytes.saturating_sub(item.shown_bytes());
            let visible = self.visible.take();
            self.make_math_room(growth, &visible);
            self.visible.replace(visible);
        }
        let Some(item) = self.items.get_mut(&id) else {
            return false;
        };
        if item.kind == Kind::Math {
            self.math_bytes = self.math_bytes.saturating_sub(item.shown_bytes());
            let new_bytes = drawn.as_ref().map_or(0, Output::texture_bytes);
            if new_bytes > MAX_MATH_TEXTURE_BYTES.saturating_sub(self.math_bytes) {
                if let Ok(output) = drawn {
                    self.released.extend(output.texture());
                }
                drawn = Err(Error::MathLimit);
                // A cached failure stays source; a theme change must not
                // restart work that cannot fit and starve other queued jobs.
                item.source = None;
                item.refused_bytes = new_bytes;
            } else {
                self.math_bytes += new_bytes;
                item.refused_bytes = 0;
            }
        }
        item.phase = Phase::Done;
        if item.kind == Kind::Thumbnail {
            item.checked_at = Some(Instant::now());
            if let (Some(Ok(Output::Thumbnail(previous))), Ok(Output::Thumbnail(next))) =
                (&item.shown, &drawn)
                && Arc::ptr_eq(&previous.image, &next.image)
            {
                return false;
            }
        }
        if let Some(Ok(old)) = item.shown.replace(drawn) {
            self.released.extend(old.texture());
        }
        true
    }

    /// Textures to drop from the atlas.
    pub(crate) fn take_released(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.released)
    }

    #[cfg(test)]
    pub(crate) fn rich_budget(&self) -> (usize, usize) {
        (self.rich_count, self.math_bytes)
    }
}
