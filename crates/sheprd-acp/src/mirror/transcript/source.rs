//! Bounded seeks in a source file. A cursor never names a different generation.

use std::{
    fs::{File, Metadata},
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    time::SystemTime,
};

use sheprd_chat_protocol::{HistoryCursor, HistoryPage, HistoryRequest, Transcript};
use uuid::Uuid;

use super::{BLOCKS, Projection, RECORD, TAIL, TranscriptAgent};
use crate::{
    mirror::{Error, Result},
    session::{
        MAX_ENTRIES, MAX_TRANSCRIPT_MEDIA, MAX_TRANSCRIPT_TEXT, entry_media, entry_size, keep_from,
    },
};

/// Codex emits a native completion and its canonical message as neighboring
/// records. Probe at most 1 MiB on either side, never scan/index the full log.
/// This reconciles pairs crossing page boundaries while raw buffers stay
/// bounded. Pairs separated by more than this remain best-effort log imports.
const NEIGHBOR: u64 = RECORD as u64;

pub(crate) struct Source {
    agent: TranscriptAgent,
    path: PathBuf,
    pinned: Option<File>,
    latest: Option<Stamp>,
    observed: Option<Stamp>,
    epoch: Uuid,
    // A bounded witness at the old EOF distinguishes append from a rewrite.
    witness: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64),
    #[cfg(not(unix))]
    identity: Option<SystemTime>,
}

impl Stamp {
    fn of(metadata: &Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            #[cfg(unix)]
            identity: (metadata.dev(), metadata.ino()),
            #[cfg(not(unix))]
            identity: metadata.created().ok(),
        }
    }
}

fn regular(metadata: Metadata) -> Result<Metadata> {
    if metadata.is_file() {
        Ok(metadata)
    } else {
        Err(Error::NotRegularFile)
    }
}

impl Source {
    pub(crate) fn new(path: PathBuf, agent: TranscriptAgent) -> Self {
        Self {
            agent,
            path,
            pinned: None,
            latest: None,
            observed: None,
            epoch: Uuid::new_v4(),
            witness: Vec::new(),
        }
    }

    /// Observers keep the exact file they verified rather than following a path.
    pub(crate) fn pinned(path: PathBuf, agent: TranscriptAgent, file: File) -> Self {
        Self {
            pinned: Some(file),
            ..Self::new(path, agent)
        }
    }

    fn open(&mut self) -> Result<(File, Stamp)> {
        let mut file = match &self.pinned {
            Some(file) => file.try_clone()?,
            None => {
                regular(std::fs::metadata(&self.path)?)?;
                File::open(&self.path)?
            }
        };
        let stamp = Stamp::of(&regular(file.metadata()?)?);
        if self.observed != Some(stamp) || stamp.modified.is_none() {
            if let Some(old) = self.observed {
                let rewritten = stamp.identity != old.identity
                    || stamp.len < old.len
                    || (stamp.len == old.len && stamp.modified != old.modified);
                let unchanged_prefix = if !rewritten {
                    let start = old.len.saturating_sub(self.witness.len() as u64);
                    file.seek(SeekFrom::Start(start))?;
                    let mut bytes = vec![0; self.witness.len()];
                    file.read_exact(&mut bytes)?;
                    bytes == self.witness
                } else {
                    false
                };
                if !unchanged_prefix {
                    self.epoch = Uuid::new_v4();
                    self.latest = None;
                }
            }
            file.seek(SeekFrom::Start(stamp.len.saturating_sub(256)))?;
            self.witness.clear();
            (&mut file).take(256).read_to_end(&mut self.witness)?;
            self.observed = Some(stamp);
        }
        Ok((file, stamp))
    }

    pub(crate) fn read(&mut self) -> Result<Option<Transcript>> {
        let (mut file, stamp) = self.open()?;
        if stamp.modified.is_some() && self.latest == Some(stamp) {
            return Ok(None);
        }
        let transcript = self.window(&mut file, stamp.len, 0, stamp.len, true, true)?;
        self.latest = Some(stamp);
        Ok(Some(transcript))
    }

    /// A stale cursor is refused; the caller can explicitly request Latest.
    pub(crate) fn page(&mut self, request: HistoryRequest) -> Result<Transcript> {
        let (mut file, stamp) = self.open()?;
        let (start, end, backwards, live) = match request {
            HistoryRequest::Latest => (0, stamp.len, true, true),
            HistoryRequest::Older { cursor } | HistoryRequest::Newer { cursor }
                if cursor.epoch != self.epoch || cursor.offset > stamp.len =>
            {
                return Err(Error::StaleHistory);
            }
            HistoryRequest::Older { cursor } => (0, cursor.offset, true, false),
            HistoryRequest::Newer { cursor } => (cursor.offset, stamp.len, false, false),
        };
        self.window(&mut file, stamp.len, start, end, backwards, live)
    }

    fn cursor(&self, offset: u64) -> HistoryCursor {
        HistoryCursor {
            epoch: self.epoch,
            offset,
        }
    }

    fn window(
        &self,
        file: &mut File,
        len: u64,
        start: u64,
        end: u64,
        backwards: bool,
        live: bool,
    ) -> Result<Transcript> {
        let raw_start = if backwards {
            end.saturating_sub(TAIL).max(start)
        } else {
            start
        };
        let raw_end = if backwards {
            end
        } else {
            end.min(start.saturating_add(TAIL))
        };
        let mut partial = false;
        if raw_start > 0 {
            file.seek(SeekFrom::Start(raw_start - 1))?;
            let mut byte = [0];
            file.read_exact(&mut byte)?;
            partial = byte[0] != b'\n';
        }
        file.seek(SeekFrom::Start(raw_start))?;
        let mut bytes = Vec::new();
        (&mut *file)
            .take(raw_end - raw_start)
            .read_to_end(&mut bytes)?;
        let skip = if partial {
            bytes
                .iter()
                .position(|b| *b == b'\n')
                .map_or(bytes.len(), |i| i + 1)
        } else {
            0
        };
        let offset = raw_start + skip as u64;
        let mut page_start = if offset < raw_end { offset } else { raw_start };
        // The next page re-reads a final incomplete record, unless that record
        // alone exceeds the entire window. Even that case must make progress.
        let mut page_end = bytes
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(raw_end, |i| raw_start + i as u64 + 1);
        let first_end = bytes[skip..]
            .iter()
            .position(|b| *b == b'\n')
            .map(|end| offset + end as u64 + 1);
        let mut projection = Projection::new(self.agent, offset);
        if self.agent == TranscriptAgent::Codex && offset > 0 {
            neighbors(
                file,
                offset.saturating_sub(NEIGHBOR),
                offset,
                &mut projection,
            )?;
        }
        projection.records(self.agent, &bytes[skip..], offset, false);
        // Release the main window before allocating the forward probe.
        drop(bytes);
        if self.agent == TranscriptAgent::Codex && page_end < len {
            neighbors(
                file,
                page_end,
                page_end.saturating_add(NEIGHBOR).min(len),
                &mut projection,
            )?;
        }
        projection.finish_codex_messages();
        let mut transcript = projection.transcript;
        // A pair belongs to the page containing its first record, even if
        // its canonical body was learned from a neighboring record.
        transcript.entries.retain(|entry| {
            let position = record_offset(entry.id.0);
            position >= offset && position < raw_end
        });
        if backwards {
            let mut keep = keep_from(&transcript.entries);
            if keep > 0 {
                let record = record_offset(transcript.entries[keep].id.0);
                // Cursors name records. Put a partially retained record wholly
                // on the older page; only an oversized single record is clipped.
                if record_offset(transcript.entries[keep - 1].id.0) == record
                    && let Some(next) = transcript.entries[keep..]
                        .iter()
                        .position(|entry| record_offset(entry.id.0) != record)
                {
                    keep += next;
                }
            }
            if keep > 0 {
                page_start = record_offset(transcript.entries[keep].id.0);
                transcript.entries.drain(..keep);
                transcript.truncated = true;
            }
        } else {
            let mut text = 0;
            let mut media = 0;
            let mut keep = 0;
            for entry in &transcript.entries {
                text += entry_size(entry);
                media += entry_media(entry);
                if keep > 0
                    && (keep >= MAX_ENTRIES
                        || text > MAX_TRANSCRIPT_TEXT
                        || media > MAX_TRANSCRIPT_MEDIA)
                {
                    break;
                }
                keep += 1;
            }
            if keep < transcript.entries.len() {
                let record = record_offset(transcript.entries[keep].id.0);
                if keep > 0 && record_offset(transcript.entries[keep - 1].id.0) == record {
                    let whole = transcript.entries[..keep]
                        .iter()
                        .position(|entry| record_offset(entry.id.0) == record)
                        .unwrap_or(0);
                    if whole > 0 {
                        keep = whole;
                    }
                }
                let boundary = record_offset(transcript.entries[keep].id.0);
                // A single record may itself be clipped by the existing entry
                // budget; advancing past it avoids a cursor that repeats forever.
                if boundary > start {
                    page_end = boundary;
                } else if let Some(end) = first_end {
                    page_end = end;
                }
                transcript.entries.truncate(keep);
                transcript.truncated = true;
            }
        }
        if page_start > 0
            && let Some(first) = transcript.entries.first()
        {
            // Ignored records before the first visible entry need not move
            // its cursor on every append of a large log. Empty windows keep
            // the raw boundary above so navigation still makes progress.
            page_start = record_offset(first.id.0);
        }
        transcript.history = Some(HistoryPage {
            older: (page_start > 0).then(|| self.cursor(page_start)),
            newer: (!live && page_end < len).then(|| self.cursor(page_end)),
            is_live: live,
        });
        Ok(transcript)
    }
}

fn neighbors(
    file: &mut (impl Read + Seek),
    start: u64,
    end: u64,
    projection: &mut Projection,
) -> Result<()> {
    let end = end.min(start.saturating_add(NEIGHBOR));
    let mut partial = false;
    if start > 0 {
        file.seek(SeekFrom::Start(start - 1))?;
        let mut previous = [0];
        file.read_exact(&mut previous)?;
        partial = previous[0] != b'\n';
    }
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    (&mut *file).take(end - start).read_to_end(&mut bytes)?;
    let skip = if partial {
        bytes
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |i| i + 1)
    } else {
        0
    };
    projection.records(
        TranscriptAgent::Codex,
        &bytes[skip..],
        start + skip as u64,
        true,
    );
    Ok(())
}

fn record_offset(id: u64) -> u64 {
    (id / BLOCKS as u64).saturating_sub(1)
}

#[cfg(test)]
mod tests;
