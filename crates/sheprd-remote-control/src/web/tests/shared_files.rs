use super::*;
use crate::app::shared_files::{prune, publish};
use std::{fs, time::SystemTime};

#[tokio::test]
async fn shared_files_are_private_snapshots_and_expire() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let source = dir.path().join("screen cast.mov");
    let bytes = "film".repeat(40_000);
    fs::write(&source, &bytes).unwrap();
    let link = publish(dir.path(), &source).unwrap();
    fs::remove_file(source).unwrap();
    let key = link.strip_prefix("sheprd://file/").unwrap();
    assert!(key.ends_with("-screen_cast.mov"));
    let path = format!("/api/v2/files/{key}");
    assert_eq!(send(&state, get(&path)).await.0, StatusCode::UNAUTHORIZED);
    let (_, token) = signed_in(&state, 1);
    let request = |path: &str| {
        HttpRequest::get(path)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap()
    };
    let (status, headers, body) = send(&state, request(&path)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_LENGTH], bytes.len().to_string());
    assert_eq!(body, bytes);
    for bad in ["/api/v2/files/lock", &format!("{path}%2F..%2Flock")] {
        assert_eq!(send(&state, request(bad)).await.0, StatusCode::NOT_FOUND);
    }
    let stored = dir.path().join("shared-files").join(key);
    fs::File::options()
        .write(true)
        .open(&stored)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH)
        .unwrap();
    assert_eq!(send(&state, request(&path)).await.0, StatusCode::NOT_FOUND);
    prune(dir.path()).unwrap();
    assert!(!stored.exists());
}

#[test]
fn shared_files_refuse_oversized_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("large.mp4");
    fs::File::create(&file)
        .unwrap()
        .set_len(512 * 1024 * 1024 + 1)
        .unwrap();
    assert!(publish(dir.path(), &file).is_err());
    assert!(!dir.path().join("shared-files").exists());
}
