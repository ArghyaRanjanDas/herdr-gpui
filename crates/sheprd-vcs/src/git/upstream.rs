//! Counts against the branch's configured upstream, without fetching.

use super::identity::discover_local;
use std::{io::Read, path::Path, time::Instant};

const MAX_CONFIG_BYTES: u64 = 256 * 1024;
const MAX_REF_BYTES: u64 = 256;

/// Ahead and behind, or none when the branch has no usable upstream.
pub fn read(
    dir: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Option<(usize, usize)>> {
    if let Some(fast) = fast_read(dir) {
        return Ok(fast);
    }
    let output = match crate::git::git(
        dir,
        &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"],
        "count upstream commits",
        deadline,
        cancelled,
    ) {
        Ok(output) => output,
        Err(crate::Error::Git(crate::git::Error::Failed { .. })) => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut counts = output.split_whitespace();
    let parsed = counts
        .next()
        .and_then(|ahead| ahead.parse().ok())
        .zip(counts.next().and_then(|behind| behind.parse().ok()));
    Ok(parsed.filter(|_| counts.next().is_none()))
}

/// Resolves the common fast cases without spawning `git`: non-Git folders,
/// detached HEAD, or a branch whose local `.git/config` upstream resolves to
/// the same OID as HEAD. Returns `None` when `git rev-list` is needed (e.g.
/// diverged commits, missing/global upstream config, or complex config syntax).
fn fast_read(dir: &str) -> Option<Option<(usize, usize)>> {
    if std::env::var_os("GIT_CONFIG_GLOBAL").is_some()
        || std::env::var_os("GIT_CONFIG_PARAMETERS").is_some()
        || std::env::var_os("GIT_CONFIG_COUNT").is_some()
    {
        return None;
    }
    let local = match discover_local(dir)? {
        Some(local) => local,
        None => return Some(None),
    };
    let Some(branch) = local.branch.as_deref() else {
        return Some(None);
    };
    let config = read_bounded(&local.common.join("config"), MAX_CONFIG_BYTES)?;
    let lower = config.to_ascii_lowercase();
    if lower.contains("[include") || lower.contains("worktreeconfig") {
        return None;
    }
    let (remote, merge) = branch_upstream(&config, branch)?;
    let upstream_ref = if remote == "." {
        merge
    } else {
        let short = merge.strip_prefix("refs/heads/")?;
        format!("refs/remotes/{remote}/{short}")
    };
    let head_oid = resolve_ref(&local.common, &format!("refs/heads/{branch}"))?;
    let upstream_oid = resolve_ref(&local.common, &upstream_ref)?;
    (head_oid == upstream_oid).then_some(Some((0, 0)))
}

enum Section<'a> {
    Branch(&'a str),
    Other,
    Unsupported,
}

fn parse_section_header(line: &str) -> Section<'_> {
    let Some(rest) = line.strip_prefix('[') else {
        return Section::Unsupported;
    };
    let name_len = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
        .count();
    if name_len == 0 {
        return Section::Unsupported;
    }
    let (name, rest) = rest.split_at(name_len);
    if name.eq_ignore_ascii_case("include") || name.eq_ignore_ascii_case("includeif") {
        return Section::Unsupported;
    }
    if let Some(after) = rest.strip_prefix(']') {
        return if is_empty_or_comment(after) {
            Section::Other
        } else {
            Section::Unsupported
        };
    }
    if rest.starts_with('.') {
        return if name.eq_ignore_ascii_case("branch") {
            Section::Unsupported
        } else {
            Section::Other
        };
    }
    let trimmed = rest.trim_start_matches([' ', '\t']);
    if trimmed.len() == rest.len() {
        return Section::Unsupported;
    }
    let Some(after_open) = trimmed.strip_prefix('"') else {
        return Section::Unsupported;
    };
    let Some(close) = after_open.find('"') else {
        return Section::Unsupported;
    };
    let subsection = &after_open[..close];
    if subsection.contains('\\') {
        return Section::Unsupported;
    }
    let Some(after_bracket) = after_open[close + 1..].strip_prefix(']') else {
        return Section::Unsupported;
    };
    if !is_empty_or_comment(after_bracket) {
        return Section::Unsupported;
    }
    if name.eq_ignore_ascii_case("branch") {
        Section::Branch(subsection)
    } else {
        Section::Other
    }
}

fn is_empty_or_comment(tail: &str) -> bool {
    let tail = tail.trim_start();
    tail.is_empty() || tail.starts_with('#') || tail.starts_with(';')
}

fn parse_config_value(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.contains('\\') {
        return None;
    }
    if let Some(after_open) = trimmed.strip_prefix('"') {
        let close = after_open.find('"')?;
        let value = &after_open[..close];
        if !is_empty_or_comment(&after_open[close + 1..]) {
            return None;
        }
        return Some(value);
    }
    let without_comment = trimmed
        .split(['#', ';'])
        .next()
        .unwrap_or(trimmed)
        .trim_end();
    if without_comment.contains('"') {
        return None;
    }
    Some(without_comment)
}

fn branch_upstream(config: &str, branch: &str) -> Option<(String, String)> {
    let mut in_section = false;
    let mut remote = None;
    let mut merge = None;
    for raw in config.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            match parse_section_header(line) {
                Section::Branch(name) => in_section = name == branch,
                Section::Other => in_section = false,
                Section::Unsupported => return None,
            }
            continue;
        }
        if !in_section {
            continue;
        }
        if line.ends_with('\\') {
            return None;
        }
        let (key, raw_value) = line.split_once('=')?;
        let key = key.trim();
        let value = parse_config_value(raw_value)?;
        if key.eq_ignore_ascii_case("remote") {
            remote = Some(value.to_owned());
        } else if key.eq_ignore_ascii_case("merge") {
            merge = Some(value.to_owned());
        }
    }
    remote.zip(merge)
}

fn resolve_ref(common: &Path, full_ref: &str) -> Option<String> {
    if let Some(text) = read_bounded(&common.join(full_ref), MAX_REF_BYTES) {
        let oid = text.trim();
        if is_oid(oid) {
            return Some(oid.to_owned());
        }
    }
    let packed = read_bounded(&common.join("packed-refs"), MAX_CONFIG_BYTES)?;
    for line in packed.lines() {
        if line.starts_with('#') || line.starts_with('^') {
            continue;
        }
        let Some((oid, name)) = line.split_once(' ') else {
            continue;
        };
        if name.trim() == full_ref && is_oid(oid) {
            return Some(oid.to_owned());
        }
    }
    None
}

fn is_oid(text: &str) -> bool {
    (text.len() == 40 || text.len() == 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn read_bounded(path: &Path, limit: u64) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
