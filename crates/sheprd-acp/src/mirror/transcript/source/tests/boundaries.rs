use super::*;
use serde_json::Value;

fn completed(id: &str, text: &str) -> Value {
    json!({"type":"event_msg","payload":{"type":"item_completed","item":{
        "type":"AgentMessage","id":id,"phase":"final_answer",
        "content":[{"type":"Text","text":text}]
    }}})
}

fn canonical(id: &str, text: &str) -> Value {
    json!({"type":"response_item","payload":{
        "type":"message","id":id,"role":"assistant","phase":"final_answer",
        "content":[{"type":"output_text","text":text}]
    }})
}

fn line(value: Value) -> Vec<u8> {
    format!("{value}\n").into_bytes()
}

#[test]
fn native_pairs_crossing_pages_keep_one_id_and_prefer_canonical_in_both_orders() {
    for (first, second) in [
        (
            completed("same-id", "Fallback"),
            canonical("same-id", "Canonical"),
        ),
        (
            canonical("same-id", "Canonical"),
            completed("same-id", "Fallback"),
        ),
    ] {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&line(first)).unwrap();
        // Adversarial spacing remains inside the documented bounded probe.
        file.write_all(&line(
            json!({"type":"ignored", "padding":"x".repeat(NEIGHBOR as usize / 2)}),
        ))
        .unwrap();
        let boundary = file.as_file().metadata().unwrap().len();
        file.write_all(&line(second)).unwrap();
        file.write_all(&line(canonical("other-id", "Another message")))
            .unwrap();
        let mut source = Source::new(file.path().to_owned(), TranscriptAgent::Codex);
        let cursor = source.cursor(boundary);
        let older = source.page(HistoryRequest::Older { cursor }).unwrap();
        assert_eq!(older.entries.len(), 1);
        assert_eq!(older.entries[0].id.0, BLOCKS as u64);
        assert_eq!(older.entries[0].kind.text(), Some("Canonical"));
        let newer = source.page(HistoryRequest::Newer { cursor }).unwrap();
        assert_eq!(newer.entries.len(), 1);
        assert_eq!(newer.entries[0].kind.text(), Some("Another message"));
        let latest = source.page(HistoryRequest::Latest).unwrap();
        assert_eq!(latest.entries[0], older.entries[0]);
        assert_eq!(latest.entries[1], newer.entries[0]);
    }
}

#[test]
fn native_pairs_at_an_entry_budget_seam_do_not_duplicate_on_newer_navigation() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(&line(completed("same-id", "Fallback")))
        .unwrap();
    for i in 0..MAX_ENTRIES {
        file.write_all(&line(canonical(&format!("message-{i}"), "Other message")))
            .unwrap();
    }
    file.write_all(&line(canonical("same-id", "Canonical")))
        .unwrap();
    let mut source = Source::new(file.path().to_owned(), TranscriptAgent::Codex);
    let latest = source.read().unwrap().unwrap();
    let older = source
        .page(HistoryRequest::Older {
            cursor: history(&latest).older.unwrap(),
        })
        .unwrap();
    assert_eq!(older.entries.len(), 1);
    assert_eq!(older.entries[0].kind.text(), Some("Canonical"));
    let newer = source
        .page(HistoryRequest::Newer {
            cursor: history(&older).newer.unwrap(),
        })
        .unwrap();
    assert_eq!(newer.entries, latest.entries);
    assert!(
        newer
            .entries
            .iter()
            .all(|entry| entry.kind.text() != Some("Canonical"))
    );
}

#[test]
fn ignored_appends_do_not_move_a_large_logs_visible_page_boundary() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.as_file().set_len(TAIL + 100).unwrap();
    file.seek(SeekFrom::End(0)).unwrap();
    file.write_all(b"\n").unwrap();
    file.write_all(&line(canonical("same-id", "Visible")))
        .unwrap();
    let mut source = Source::new(file.path().to_owned(), TranscriptAgent::Codex);
    let before = source.read().unwrap().unwrap();
    file.write_all(&line(
        json!({"type":"event_msg","payload":{"type":"ignored"}}),
    ))
    .unwrap();
    let after = source.read().unwrap().unwrap();
    assert_eq!(before, after);
    assert!(crate::mirror::changes(&before, &after).unwrap().is_empty());
}

#[test]
fn boundary_probes_read_at_most_one_mib_and_do_not_project_tools() {
    struct Counted {
        inner: std::io::Cursor<Vec<u8>>,
        read: usize,
    }
    impl Read for Counted {
        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
            let count = self.inner.read(bytes)?;
            self.read += count;
            Ok(count)
        }
    }
    impl Seek for Counted {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            self.inner.seek(position)
        }
    }
    let mut bytes = line(json!({"type":"response_item","payload":{
        "type":"function_call","call_id":"tool","name":"read_file","arguments":"{}"
    }}));
    bytes.extend(line(completed("message", "Neighbor")));
    bytes.resize(2 * NEIGHBOR as usize, b' ');
    let mut reader = Counted {
        inner: std::io::Cursor::new(bytes),
        read: 0,
    };
    let mut projection = Projection::new(TranscriptAgent::Codex, 0);
    neighbors(&mut reader, 0, 2 * NEIGHBOR, &mut projection).unwrap();
    projection.finish_codex_messages();
    assert!(reader.read <= NEIGHBOR as usize);
    assert_eq!(projection.transcript.entries.len(), 1);
    assert_eq!(
        projection.transcript.entries[0].kind.text(),
        Some("Neighbor")
    );
}

#[test]
fn ordinary_multiblock_records_stay_whole_at_entry_and_text_budget_seams() {
    for (limit, size) in [
        (MAX_ENTRIES, 0),
        (
            MAX_TRANSCRIPT_TEXT / super::super::super::TEXT,
            super::super::super::TEXT - 64,
        ),
    ] {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let pair = |index| {
            line(
                json!({"type":"assistant","uuid":format!("pair-{index}"),"message":{"content":[
                    {"type":"text","text":format!("First block {index}{}", "x".repeat(size))},
                    {"type":"text","text":format!("Second block {index}{}", "x".repeat(size))}
                ]}}),
            )
        };
        file.write_all(&pair(0)).unwrap();
        for index in 0..limit - 3 {
            file.write_all(&record(index, size)).unwrap();
        }
        file.write_all(&pair(1)).unwrap();
        let mut source = Source::new(file.path().to_owned(), TranscriptAgent::Claude);
        let mut page = source.read().unwrap().unwrap();
        let mut backwards = page.entries.clone();
        while let Some(cursor) = history(&page).older {
            page = source.page(HistoryRequest::Older { cursor }).unwrap();
            assert!(page.entries.len() <= MAX_ENTRIES);
            assert!(page.entries.iter().map(entry_size).sum::<usize>() <= MAX_TRANSCRIPT_TEXT);
            let mut older = page.entries.clone();
            older.extend(backwards);
            backwards = older;
        }
        assert_eq!(backwards.len(), limit + 1);
        assert!(
            backwards[0]
                .kind
                .text()
                .unwrap()
                .starts_with("First block 0")
        );
        assert!(
            backwards[1]
                .kind
                .text()
                .unwrap()
                .starts_with("Second block 0")
        );
        // Start forward traversal at byte zero to cut into the final pair.
        page = source
            .page(HistoryRequest::Newer {
                cursor: source.cursor(0),
            })
            .unwrap();
        let mut forwards = page.entries.clone();
        while let Some(cursor) = history(&page).newer {
            page = source.page(HistoryRequest::Newer { cursor }).unwrap();
            assert!(page.entries.len() <= MAX_ENTRIES);
            assert!(page.entries.iter().map(entry_size).sum::<usize>() <= MAX_TRANSCRIPT_TEXT);
            forwards.extend(page.entries.clone());
        }
        assert_eq!(forwards, backwards);
    }
}

#[test]
fn session_headers_before_the_first_message_do_not_advertise_an_empty_older_page() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(&line(
        json!({"type":"session_meta","payload":{"id":"session"}}),
    ))
    .unwrap();
    file.write_all(&line(canonical("message", "Visible")))
        .unwrap();
    let mut source = Source::new(file.path().to_owned(), TranscriptAgent::Codex);
    assert!(history(&source.read().unwrap().unwrap()).older.is_none());
}
