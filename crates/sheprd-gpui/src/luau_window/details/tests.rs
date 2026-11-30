use super::*;

#[test]
fn parent_lists_child_repositories_and_reads_only_the_selected_checkout() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    for name in ["alpha", "beta"] {
        let dir = tmp.path().join(name);
        fs::create_dir(&dir)?;
        let status = std::process::Command::new("git")
            .arg("init")
            .arg(&dir)
            .output()?;
        assert!(status.status.success());
        fs::write(dir.join(name), "untracked")?;
    }
    let scope = tmp.path().to_string_lossy();
    let selected = tmp.path().join("beta");
    let state = snapshot(&scope, &selected.to_string_lossy(), "alpha");
    assert_eq!(state["git"]["changes"][0]["path"], "beta");
    assert_eq!(state["files"][0]["name"], "alpha");
    assert!(snapshot(&scope, "", "..")["files"].is_null());
    Ok(())
}
