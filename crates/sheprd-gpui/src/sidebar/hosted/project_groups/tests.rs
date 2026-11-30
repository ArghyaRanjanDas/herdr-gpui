use super::*;

#[test]
fn moving_and_removing_a_group_keeps_the_checkout_and_its_workspace() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut groups = Groups {
        dir: Some(tmp.path().join(DIRECTORY)),
        ..Default::default()
    };
    groups.create("Web")?;
    groups.create("Tools")?;
    let web = groups.entries()[0].id;
    let tools = groups.entries()[1].id;
    let cwd = tmp.path().to_string_lossy();
    groups.assign(&cwd, &cwd, "Dashboard", Some(web));
    groups.assign(&cwd, &cwd, "Dashboard", Some(tools));
    assert_eq!(groups.group_of(&cwd), Some(tools));
    let dir = groups
        .session_dir(tools)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    prepare_session(&dir, tools)?;
    let instructions = fs::read_to_string(dir.join("AGENTS.md"))?;
    assert!(instructions.contains(&tools.to_string()));
    groups.toggle(tools);
    assert!(groups.entries()[1].folded);
    assert!(groups.remove(tools));
    assert_eq!(groups.group_of(&cwd), None);
    assert!(dir.is_dir());
    Ok(())
}
