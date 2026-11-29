//! On-demand downloads for paired phones. Only explicit CLI shares enter
//! this directory. The transcript carries an opaque link to a fixed copy.
use std::{
    fs::{self, File},
    io::{self, Read as _},
    path::Path,
    time::Duration,
};
use uuid::Uuid;

const MAX_FILE: u64 = 512 * 1024 * 1024;
const MAX_TOTAL: u64 = 4 * MAX_FILE;
const TTL: Duration = Duration::from_secs(7 * 24 * 3600);
const DIRECTORY: &str = "shared-files";

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"._-".contains(&b)
}

fn filename(path: &Path) -> io::Result<String> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| io::Error::other("the file needs a UTF-8 filename"))?;
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_ascii() && name_byte(c as u8) {
                c
            } else {
                '_'
            }
        })
        .collect();
    if name.len() > 180 {
        return Err(io::Error::other("the filename exceeds 180 characters"));
    }
    Ok(name)
}

/// Copy a regular file atomically into the private, size-limited share store.
pub fn publish(state: &Path, source: &Path) -> io::Result<String> {
    let name = filename(source)?;
    if !source.metadata()?.is_file() {
        return Err(io::Error::other("choose a regular file"));
    }
    let input = File::open(source)?;
    let meta = input.metadata()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err(io::Error::other("choose a regular file up to 512 MiB"));
    }
    let dir = state.join(DIRECTORY);
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("lock"))?;
    lock.lock()?;
    let (used, count) = prune_and_measure(&dir)?;
    if count >= 256 || used.saturating_add(meta.len()) > MAX_TOTAL {
        return Err(io::Error::other("the phone file share store is full"));
    }
    let id = Uuid::new_v4();
    let key = format!("{id}-{name}");
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    if io::copy(&mut input.take(meta.len() + 1), &mut tmp)? != meta.len() {
        return Err(io::Error::other("file size changed during copy"));
    }
    tmp.persist_noclobber(dir.join(&key))
        .map_err(|err| err.error)?;
    Ok(format!("sheprd://file/{key}"))
}

/// Called under the publisher lock, including by the daemon's expiry sweep.
fn prune_and_measure(dir: &Path) -> io::Result<(u64, usize)> {
    let mut used = 0u64;
    let mut count = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name() == "lock" {
            continue;
        }
        let metadata = entry.metadata()?;
        // A temporary left by an interrupted publisher is safe to reclaim
        // while holding the only writer lock.
        if entry.file_name().to_string_lossy().starts_with(".tmp") || expired(&metadata)? {
            fs::remove_file(entry.path())?;
        } else {
            used = used.saturating_add(metadata.len());
            count += 1;
        }
    }
    Ok((used, count))
}

#[cfg(feature = "server")]
pub(crate) fn prune(state: &Path) -> io::Result<()> {
    let dir = state.join(DIRECTORY);
    let lock = match File::options()
        .read(true)
        .write(true)
        .open(dir.join("lock"))
    {
        Ok(lock) => lock,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    match lock.try_lock() {
        Ok(()) => prune_and_measure(&dir).map(|_| ()),
        Err(fs::TryLockError::WouldBlock) => Ok(()),
        Err(fs::TryLockError::Error(err)) => Err(err),
    }
}

fn expired(meta: &fs::Metadata) -> io::Result<bool> {
    Ok(meta.modified()?.elapsed().unwrap_or_default() >= TTL)
}

/// Recognize only links that point into the host’s published store.
pub fn link_key(url: &str) -> Option<&str> {
    valid_key(url.strip_prefix("sheprd://file/")?)
}

fn valid_key(key: &str) -> Option<&str> {
    let (id, name) = key.split_at_checked(36)?;
    let name = name.strip_prefix('-')?;
    if Uuid::parse_str(id).ok()?.to_string() != id
        || name.is_empty()
        || name.len() > 180
        || !name.bytes().all(name_byte)
    {
        return None;
    }
    Some(key)
}

/// The store path for a syntactically valid key. No filesystem access.
pub fn resolve(state: &Path, key: &str) -> Option<std::path::PathBuf> {
    Some(state.join(DIRECTORY).join(valid_key(key)?))
}

#[cfg(feature = "server")]
pub(crate) fn available(meta: &fs::Metadata) -> bool {
    meta.is_file() && meta.len() <= MAX_FILE && expired(meta).is_ok_and(|old| !old)
}
