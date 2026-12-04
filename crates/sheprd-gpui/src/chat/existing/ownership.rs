//! A foreground Codex can prove a picker choice through its own locked writer
//! descriptors. Shared servers with unrelated roots cannot provide that proof.

use std::collections::BTreeMap;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use uuid::Uuid;

const MAX_FDS: usize = 64;
const MAX_META: usize = 65_536;
const MAX_INFO: usize = 4_096;
const MAX_PATH: usize = 4_096;

pub(super) fn script(pid: u32, limit: u64) -> String {
    include_str!("ownership.sh")
        .replace("{pid}", &pid.to_string())
        .replace("{limit}", &limit.to_string())
}

struct Descriptor {
    path: String,
    record: Record,
    verified: bool,
}

enum Record {
    Lock { id: Uuid, home: String },
    Transcript(Metadata),
}

#[derive(Deserialize)]
struct Metadata {
    id: Uuid,
    parent_thread_id: Option<Uuid>,
    source: serde_json::Value,
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    payload: Metadata,
}

/// `frame` starts with the existing parent/group/start tuple. A matching final
/// tuple, unchanged descriptors and exclusive locks fence the ownership read.
pub(super) fn root(frame: &str, pid: u32) -> Option<Uuid> {
    let mut lines = frame.lines();
    let initial = lines.next()?;
    if lines.next()? != "ownership-v1" {
        return None;
    }
    let mut descriptors = BTreeMap::new();
    let mut finished = false;
    for line in lines.by_ref() {
        if let Some(final_stat) = line.strip_prefix("stat ") {
            finished = final_stat == initial;
            break;
        }
        let fields: Vec<_> = line.split(' ').collect();
        let fd = fields.get(1)?.parse::<u32>().ok()?;
        let path = path(fields.get(2)?)?;
        match *fields.first()? {
            "L" | "T" if fields.len() == 4 => {
                if descriptors.len() >= MAX_FDS || descriptors.contains_key(&fd) {
                    return None;
                }
                let record = if fields[0] == "L" {
                    held(&decode(fields[3], MAX_INFO)?, pid)?;
                    let (directory, file) = path.rsplit_once('/')?;
                    let id = file.strip_suffix(".lock")?.parse().ok()?;
                    Record::Lock {
                        id,
                        home: directory.strip_suffix("/thread-writer-locks")?.to_owned(),
                    }
                } else {
                    let bytes = decode(fields[3], MAX_META)?;
                    if !bytes.ends_with(b"\n") {
                        return None;
                    }
                    let record: Envelope = serde_json::from_slice(&bytes).ok()?;
                    if record.kind != "session_meta"
                        || !path
                            .rsplit('/')
                            .next()?
                            .ends_with(&format!("-{}.jsonl", record.payload.id))
                    {
                        return None;
                    }
                    Record::Transcript(record.payload)
                };
                descriptors.insert(
                    fd,
                    Descriptor {
                        path,
                        record,
                        verified: false,
                    },
                );
            }
            "V" => {
                let descriptor: &mut Descriptor = descriptors.get_mut(&fd)?;
                if descriptor.verified || descriptor.path != path {
                    return None;
                }
                match &descriptor.record {
                    Record::Lock { .. } if fields.len() == 4 => {
                        held(&decode(fields[3], MAX_INFO)?, pid)?
                    }
                    Record::Transcript(_) if fields.len() == 3 => (),
                    _ => return None,
                }
                descriptor.verified = true;
            }
            _ => return None,
        }
    }
    if !finished || lines.next().is_some() || descriptors.values().any(|fd| !fd.verified) {
        return None;
    }
    primary(&descriptors)
}

fn decode(value: &str, limit: usize) -> Option<Vec<u8>> {
    if value.len() > limit.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD.decode(value).ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

// These are Linux host paths, including when the GUI itself runs on Windows.
fn path(encoded: &str) -> Option<String> {
    let path = String::from_utf8(decode(encoded, MAX_PATH)?).ok()?;
    let components = path.strip_prefix('/')?;
    if components
        .split('/')
        .any(|part| matches!(part, "" | "." | "..") || part.contains('\0'))
    {
        return None;
    }
    Some(path)
}

fn held(info: &[u8], pid: u32) -> Option<()> {
    let text = std::str::from_utf8(info).ok()?;
    text.lines()
        .any(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            fields.len() == 9
                && fields[0] == "lock:"
                && fields[2..5] == ["FLOCK", "ADVISORY", "WRITE"]
                && fields[5].parse::<u32>().ok() == Some(pid)
                && fields[7..9] == ["0", "EOF"]
        })
        .then_some(())
}

fn primary(descriptors: &BTreeMap<u32, Descriptor>) -> Option<Uuid> {
    let mut locks = BTreeMap::new();
    let mut transcripts = BTreeMap::new();
    for descriptor in descriptors.values() {
        match &descriptor.record {
            Record::Lock { id, home } => {
                if locks.insert(*id, home).is_some() {
                    return None;
                }
            }
            Record::Transcript(metadata) => {
                if transcripts
                    .insert(metadata.id, (&descriptor.path, metadata))
                    .is_some()
                {
                    return None;
                }
            }
        }
    }
    if locks.is_empty() || locks.len() != transcripts.len() {
        return None;
    }
    let mut parents = BTreeMap::new();
    for (id, (path, metadata)) in transcripts {
        if !path.starts_with(&format!("{}/sessions/", locks.get(&id)?)) {
            return None;
        }
        parents.insert(id, parent(metadata)?);
    }
    let mut roots = parents
        .iter()
        .filter(|(_, parent)| parent.is_none_or(|id| !parents.contains_key(&id)));
    let root = *roots.next()?.0;
    if roots.next().is_some() {
        return None;
    }
    for id in parents.keys() {
        let mut cursor = *id;
        for _ in 0..parents.len() {
            if cursor == root {
                break;
            }
            cursor = (*parents.get(&cursor)?)?;
        }
        if cursor != root {
            return None;
        }
    }
    Some(root)
}

/// Historical parentage distinguishes subagents but is not inferred from a
/// fork's source thread. A resumed fork may legitimately say `vscode`.
fn parent(metadata: &Metadata) -> Option<Option<Uuid>> {
    if metadata.source.is_string() {
        return matches!(
            metadata.source.as_str()?,
            "cli" | "vscode" | "exec" | "appServer" | "unknown"
        )
        .then_some(metadata.parent_thread_id);
    }
    let parent: Uuid = metadata
        .source
        .pointer("/subagent/thread_spawn/parent_thread_id")?
        .as_str()?
        .parse()
        .ok()?;
    if metadata
        .parent_thread_id
        .is_some_and(|recorded| recorded != parent)
    {
        return None;
    }
    Some(Some(parent))
}

#[cfg(test)]
mod tests;
