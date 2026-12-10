#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use serde_json::json;
use std::io::Write as _;

mod boundaries;

fn record(index: usize, size: usize) -> Vec<u8> {
    let text = format!("message {index}: {}", "x".repeat(size));
    format!(
        "{}\n",
        json!({"type":"user","uuid":index.to_string(),"message":{"content":text}})
    )
    .into_bytes()
}

fn history(transcript: &Transcript) -> &HistoryPage {
    transcript.history.as_ref().unwrap()
}

#[test]
fn bounded_pages_reach_the_beginning_then_every_record_forward_with_stable_ids() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    for i in 0..MAX_ENTRIES * 2 + 7 {
        file.write_all(&record(i, 0)).unwrap();
    }
    let mut source = Source::new(file.path().to_owned(), TranscriptAgent::Claude);
    let latest = source.read().unwrap().unwrap();
    assert!(history(&latest).is_live);
    assert!(history(&latest).newer.is_none());
    let mut seen = latest.entries.clone();
    let mut page = latest.clone();
    let mut requests = 0;
    while let Some(cursor) = history(&page).older {
        page = source.page(HistoryRequest::Older { cursor }).unwrap();
        assert!(!history(&page).is_live);
        assert!(page.entries.len() <= MAX_ENTRIES);
        let mut older = page.entries.clone();
        older.extend(seen);
        seen = older;
        requests += 1;
        assert!(requests < 10);
    }
    assert_eq!(seen.len(), MAX_ENTRIES * 2 + 7);
    assert!(seen.windows(2).all(|p| p[0].id < p[1].id));
    let mut forwards = page.entries.clone();
    while let Some(cursor) = history(&page).newer {
        page = source.page(HistoryRequest::Newer { cursor }).unwrap();
        assert!(!history(&page).is_live);
        forwards.extend(page.entries.clone());
        requests += 1;
        assert!(requests < 10);
    }
    assert_eq!(forwards, seen);
    assert_eq!(source.page(HistoryRequest::Latest).unwrap(), latest);
}

#[test]
fn text_budget_boundaries_do_not_leave_gaps() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    for i in 0..180 {
        file.write_all(&record(i, 32 * 1024)).unwrap();
    }
    let mut source = Source::new(file.path().to_owned(), TranscriptAgent::Claude);
    let mut page = source.read().unwrap().unwrap();
    let mut seen = page.entries.clone();
    while let Some(cursor) = history(&page).older {
        page = source.page(HistoryRequest::Older { cursor }).unwrap();
        assert!(page.entries.iter().map(entry_size).sum::<usize>() <= MAX_TRANSCRIPT_TEXT);
        let mut older = page.entries.clone();
        older.extend(seen);
        seen = older;
    }
    assert_eq!(seen.len(), 180);
    let mut forwards = page.entries.clone();
    while let Some(cursor) = history(&page).newer {
        page = source.page(HistoryRequest::Newer { cursor }).unwrap();
        forwards.extend(page.entries.clone());
    }
    assert_eq!(forwards, seen);
}

#[test]
fn raw_windows_make_progress_over_huge_records() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(&record(0, 0)).unwrap();
    // Larger than a whole raw page, never allocated or parsed as one record.
    let chunk = [b' '; 4096];
    for _ in 0..(TAIL / chunk.len() as u64 + 2) {
        file.write_all(&chunk).unwrap();
    }
    file.write_all(b"\n").unwrap();
    file.write_all(&record(1, 0)).unwrap();
    let mut source = Source::new(file.path().to_owned(), TranscriptAgent::Claude);
    let mut page = source.read().unwrap().unwrap();
    assert_eq!(page.entries.len(), 1);
    let mut found = false;
    for _ in 0..4 {
        let Some(cursor) = history(&page).older else {
            break;
        };
        page = source.page(HistoryRequest::Older { cursor }).unwrap();
        found |= page
            .entries
            .iter()
            .any(|e| e.kind.text().is_some_and(|t| t.starts_with("message 0:")));
    }
    assert!(found);
    assert!(history(&page).older.is_none());
    // Every cursor, even across an empty skipped-record page, advances.
    let mut previous = 0;
    for _ in 0..4 {
        let Some(cursor) = history(&page).newer else {
            break;
        };
        assert!(cursor.offset > previous);
        previous = cursor.offset;
        page = source.page(HistoryRequest::Newer { cursor }).unwrap();
    }
    assert!(history(&page).newer.is_none());
    assert_eq!(page.entries.len(), 1);
}

#[test]
fn a_supported_record_crossing_the_raw_tail_boundary_is_recovered_on_the_older_page() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    let first = record(0, 0);
    let last = record(1, 0);
    // Sparse invalid padding puts the tail boundary halfway through `first`.
    file.as_file().set_len(TAIL - 1).unwrap();
    file.seek(SeekFrom::Start(TAIL - 1)).unwrap();
    file.write_all(b"\n").unwrap();
    file.write_all(&first).unwrap();
    let padding = TAIL - first.len() as u64 / 2 - last.len() as u64;
    file.seek(SeekFrom::Current(padding as i64 - 1)).unwrap();
    file.write_all(b"\n").unwrap();
    file.write_all(&last).unwrap();
    let mut source = Source::new(file.path().to_owned(), TranscriptAgent::Claude);
    let latest = source.read().unwrap().unwrap();
    assert_eq!(latest.entries.len(), 1);
    assert!(
        latest.entries[0]
            .kind
            .text()
            .unwrap()
            .starts_with("message 1:")
    );
    let older = source
        .page(HistoryRequest::Older {
            cursor: history(&latest).older.unwrap(),
        })
        .unwrap();
    assert_eq!(older.entries.len(), 1);
    assert!(
        older.entries[0]
            .kind
            .text()
            .unwrap()
            .starts_with("message 0:")
    );
    assert_eq!(older.entries[0].id.0, (TAIL + 1) * BLOCKS as u64);
}

#[test]
fn appends_keep_cursors_but_truncation_rewrite_and_rotation_refuse_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log");
    std::fs::write(&path, record(0, 0)).unwrap();
    let mut source = Source::new(path.clone(), TranscriptAgent::Claude);
    let first = source.read().unwrap().unwrap();
    let epoch = history(&first).is_live;
    assert!(epoch);
    let cursor = source.cursor(0);
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(&record(1, 0))
        .unwrap();
    assert_eq!(
        source
            .page(HistoryRequest::Newer { cursor })
            .unwrap()
            .entries
            .len(),
        2
    );
    std::fs::write(&path, record(8, 1)).unwrap();
    assert!(matches!(
        source.page(HistoryRequest::Newer { cursor }),
        Err(Error::StaleHistory)
    ));
    let cursor = source.cursor(0);
    let replacement = dir.path().join("next");
    std::fs::write(&replacement, record(9, 1)).unwrap();
    std::fs::rename(&replacement, &path).unwrap();
    assert!(matches!(
        source.page(HistoryRequest::Newer { cursor }),
        Err(Error::StaleHistory)
    ));
    let cursor = source.cursor(0);
    std::fs::write(&path, b"").unwrap();
    assert!(matches!(
        source.page(HistoryRequest::Newer { cursor }),
        Err(Error::StaleHistory)
    ));
    let empty = source.page(HistoryRequest::Latest).unwrap();
    assert!(empty.entries.is_empty());
    assert!(history(&empty).older.is_none());
    assert!(history(&empty).newer.is_none());
}

#[test]
fn incomplete_records_wait_and_pinned_sources_never_follow_replaced_paths() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log");
    let bytes = record(0, 0);
    std::fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    let mut source = Source::pinned(
        path.clone(),
        TranscriptAgent::Claude,
        File::open(&path).unwrap(),
    );
    assert!(source.read().unwrap().unwrap().entries.is_empty());
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"\n")
        .unwrap();
    let first = source.read().unwrap().unwrap();
    assert_eq!(first.entries.len(), 1);
    let replacement = dir.path().join("replacement");
    std::fs::write(&replacement, record(1, 0)).unwrap();
    std::fs::rename(&replacement, &path).unwrap();
    assert_eq!(source.page(HistoryRequest::Latest).unwrap(), first);
}
