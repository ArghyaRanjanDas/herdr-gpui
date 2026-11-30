use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn counts_divergence_and_absent_upstream() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let read = || {
        crate::git::upstream::read(
            path.to_str().unwrap(),
            Instant::now() + Duration::from_secs(10),
            &|| false,
        )
        .unwrap()
    };
    git(path, &["init", "-q", "-b", "main"]);
    assert_eq!(read(), None);
    git(path, &["commit", "-q", "--allow-empty", "-m", "base"]);
    git(path, &["branch", "upstream"]);
    git(path, &["branch", "--set-upstream-to=upstream"]);
    assert_eq!(read(), Some((0, 0)));
    git(path, &["commit", "-q", "--allow-empty", "-m", "local"]);
    assert_eq!(read(), Some((1, 0)));
    git(path, &["checkout", "-q", "upstream"]);
    git(path, &["commit", "-q", "--allow-empty", "-m", "remote"]);
    git(path, &["checkout", "-q", "main"]);
    assert_eq!(read(), Some((1, 1)));
    git(path, &["checkout", "-q", "--detach"]);
    assert_eq!(read(), None);
}

#[test]
fn fast_path_handles_case_and_comments_and_falls_back_when_local_upstream_absent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    git(path, &["init", "-q", "-b", "main"]);
    git(path, &["commit", "-q", "--allow-empty", "-m", "base"]);
    git(path, &["branch", "upstream"]);

    // Without a local [branch "main"] section, fast_read returns None so global
    // or system config can still supply an upstream via git.
    assert_eq!(super::fast_read(path.to_str().unwrap()), None);

    // Uppercase section header and inline comment on header/values still resolve.
    let config_path = path.join(".git/config");
    let base_config = std::fs::read_to_string(&config_path).unwrap();
    for header in [
        "[BRANCH \"main\"]\n\tremote = .\n\tmerge = refs/heads/upstream\n",
        "[branch \"main\"] # tracking\n\tremote = . ; local\n\tmerge = \"refs/heads/upstream\" # ref\n",
    ] {
        std::fs::write(&config_path, format!("{base_config}\n{header}")).unwrap();
        assert_eq!(
            super::fast_read(path.to_str().unwrap()),
            Some(Some((0, 0))),
            "header should match fast path: {header}"
        );
        assert_eq!(
            crate::git::upstream::read(
                path.to_str().unwrap(),
                Instant::now() + Duration::from_secs(10),
                &|| false,
            )
            .unwrap(),
            Some((0, 0))
        );
    }

    // Deprecated dot-syntax header falls back to git and still returns real counts.
    std::fs::write(
        &config_path,
        format!("{base_config}\n[branch.main]\n\tremote = .\n\tmerge = refs/heads/upstream\n"),
    )
    .unwrap();
    assert_eq!(super::fast_read(path.to_str().unwrap()), None);
    assert_eq!(
        crate::git::upstream::read(
            path.to_str().unwrap(),
            Instant::now() + Duration::from_secs(10),
            &|| false,
        )
        .unwrap(),
        Some((0, 0))
    );
}
