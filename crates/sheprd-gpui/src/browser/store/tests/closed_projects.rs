use super::*;
use crate::browser::store::closed_projects::{
    MAX_CLOSED_PROJECT_FILE_BYTES, MAX_CLOSED_PROJECTS, Saved as SavedClosedProjects,
};
use sheprd_session::{Keeper, Workspace, Worktree};

fn workspace(cwd: &str, label: &str) -> Workspace {
    Workspace {
        ahead_behind: Some((2, 1)),
        branch: Some("feature/persist-sidebar-row".into()),
        cwd: cwd.into(),
        custom_label: true,
        id: "w_1".into(),
        keeper: Keeper::Herdr1,
        label: label.into(),
        status: sheprd_client::protocol::AgentStatus::Working,
        tabs: Vec::new(),
        tokens: Vec::new(),
        worktree: Some(Worktree {
            key: "/work/repo/.git".into(),
            label: "repo".into(),
            linked: true,
        }),
    }
}

#[test]
fn closed_projects_are_scoped_deduplicated_and_persisted() {
    let scope = Scope::local("/tmp/herdr.sock".as_ref());
    let other = Scope::endpoint("ssh:box");
    let mut store = Store::default();
    store.remember_closed_project(
        &scope,
        "boot",
        &workspace(project_dir().as_str(), "Project"),
        None,
    );
    let first = store.closed_projects(&scope).next().unwrap().clone();
    assert!(store.closed_project(&scope, &first.id).is_some());
    assert!(store.closed_project(&other, &first.id).is_none());

    store.remember_closed_project(
        &scope,
        "boot",
        &workspace(project_dir().as_str(), "Renamed"),
        None,
    );
    assert_eq!(store.closed_projects(&scope).count(), 1);
    assert_eq!(
        store.closed_project(&scope, &first.id).unwrap().label,
        "Renamed"
    );

    let bytes = serde_json::to_vec(&SavedClosedProjects {
        projects: store.closed_projects.clone(),
    })
    .unwrap();
    let restored: SavedClosedProjects = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored.projects, store.closed_projects);
    let displayed = restored.projects[0].workspace();
    assert_eq!(displayed.cwd, project_dir().as_str());
    assert_eq!(
        displayed.branch.as_deref(),
        Some("feature/persist-sidebar-row")
    );
    assert_eq!(displayed.worktree.unwrap().key, "/work/repo/.git");
    assert_eq!(displayed.status, sheprd_client::protocol::AgentStatus::Idle);
}

#[test]
fn invalid_closed_projects_are_ignored() {
    let saved = serde_json::json!({"projects":[
        {"id":"bad","scope":"local","cwd":project_dir(),"label":"project"},
        {"id":"closed-project-1","scope":"local","cwd":"relative","label":"project"},
        {"id":"closed-project-2","scope":"local","cwd":project_dir(),"label":"project"}
    ]});
    let mut parsed: SavedClosedProjects = serde_json::from_value(saved).unwrap();
    parsed.projects.retain(ClosedProject::valid);
    assert_eq!(parsed.projects.len(), 1);
    assert_eq!(parsed.projects[0].id, "closed-project-2");
}

#[test]
fn the_largest_valid_closed_project_list_fits_the_read_limit() {
    let scope = "\\".repeat(1024);
    let temp = std::env::temp_dir().display().to_string();
    let cwd = format!(
        "{temp}{}",
        "\\".repeat(sheprd_session::saved::MAX_CWD_BYTES - temp.len())
    );
    let label = "\\".repeat(sheprd_session::saved::MAX_LABEL_CHARS);
    let branch = "\\".repeat(1024);
    let key = "\\".repeat(8192);
    let projects = (0..MAX_CLOSED_PROJECTS)
        .map(|index| ClosedProject {
            id: format!("closed-project-{index}"),
            scope: scope.clone(),
            cwd: cwd.clone(),
            label: label.clone(),
            custom_label: true,
            branch: Some(branch.clone()),
            worktree: Some(ClosedProjectWorktree {
                key: key.clone(),
                label: label.clone(),
                linked: true,
            }),
            pr: Some(crate::pull_request::SavedPullRequest {
                number: u64::MAX,
                url: format!("https://github.com/org/repo/pull/{}", "1".repeat(2000)),
                title: "あ".repeat(512),
                state: crate::pull_request::State::Merged,
                is_draft: false,
                head_ref_name: branch.clone(),
                base_ref_name: branch.clone(),
                additions: 1000,
                deletions: 500,
                changed_files: 42,
            }),
        })
        .collect();
    let bytes = serde_json::to_vec(&SavedClosedProjects { projects }).unwrap();
    assert!(bytes.len() as u64 <= MAX_CLOSED_PROJECT_FILE_BYTES);
}

#[test]
fn closed_projects_survive_store_reload_in_their_own_state_file() {
    let directory = tempfile::tempdir().unwrap();
    let tabs_path = directory.path().join("browser-tabs.json");
    let scope = Scope::local("/tmp/herdr.sock".as_ref());
    let mut store = Store::load_at(Some(tabs_path.clone()), std::time::Duration::ZERO).unwrap();
    store.remember_closed_project(
        &scope,
        "boot",
        &workspace(project_dir().as_str(), "Project"),
        None,
    );
    store.closed_project_writer.take().unwrap().finish();
    store.writer.take().unwrap().finish();
    drop(store);

    let restored = Store::load_at(Some(tabs_path), std::time::Duration::ZERO).unwrap();
    assert_eq!(restored.closed_projects(&scope).count(), 1);
    assert_eq!(
        restored.closed_projects(&scope).next().unwrap().cwd,
        project_dir().as_str()
    );
}

#[test]
fn an_explicit_close_removes_the_row_for_good() {
    let scope = Scope::local("/tmp/herdr.sock".as_ref());
    let mut store = Store::default();
    store.remember_closed_project(
        &scope,
        "boot",
        &workspace(project_dir().as_str(), "Project"),
        None,
    );
    let id = store.closed_projects(&scope).next().unwrap().id.clone();
    assert!(store.forget_closed_project(&scope, &id));
    assert_eq!(store.closed_projects(&scope).count(), 0);

    store.suppress_project_close(&scope, "boot", "w_1", project_dir().as_str());
    store.remember_closed_project(
        &scope,
        "boot",
        &workspace(project_dir().as_str(), "Project"),
        None,
    );
    store.remember_closed_project(
        &scope,
        "boot",
        &workspace(project_dir().as_str(), "Project"),
        None,
    );
    assert_eq!(
        store.closed_projects(&scope).count(),
        0,
        "a folder closed from its menu never comes back as a row"
    );
}

fn project_dir() -> String {
    std::env::temp_dir()
        .join("Chrome")
        .join("project")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn closed_projects_persist_and_validate_merged_pr_links() {
    let scope = Scope::local("/tmp/herdr.sock".as_ref());
    let mut store = Store::default();
    let merged = crate::pull_request::SavedPullRequest {
        number: 1742,
        url: "https://github.com/org/repo/pull/1742".into(),
        title: "feat(memory): share repository memory".into(),
        state: crate::pull_request::State::Merged,
        is_draft: false,
        head_ref_name: "worktree/memory".into(),
        base_ref_name: "main".into(),
        additions: 312,
        deletions: 48,
        changed_files: 6,
    };
    store.remember_closed_project(
        &scope,
        "boot",
        &workspace(project_dir().as_str(), "memory"),
        Some(merged.clone()),
    );
    let id = store.closed_projects(&scope).next().unwrap().id.clone();
    assert_eq!(
        store.closed_project(&scope, &id).unwrap().pr,
        Some(merged.clone())
    );

    // Re-remembering without a fresh PR keeps the saved merged PR link when
    // the repository and branch still match.
    store.remember_closed_project(
        &scope,
        "boot",
        &workspace(project_dir().as_str(), "memory"),
        None,
    );
    assert_eq!(
        store.closed_project(&scope, &id).unwrap().pr,
        Some(merged.clone())
    );

    // Switching branches before closing drops the old branch's saved PR.
    let mut switched = workspace(project_dir().as_str(), "memory");
    switched.branch = Some("feature/other-branch".into());
    store.remember_closed_project(&scope, "boot", &switched, None);
    assert_eq!(store.closed_project(&scope, &id).unwrap().pr, None);

    // Restore merged PR on the original branch for JSON round-trip validation.
    store.remember_closed_project(
        &scope,
        "boot",
        &workspace(project_dir().as_str(), "memory"),
        Some(merged.clone()),
    );

    // Non-ASCII titles up to 512 characters (over 512 bytes) remain valid.
    let mut non_ascii = merged.clone();
    non_ascii.title = "あ".repeat(200);
    assert!(non_ascii.title.len() > 512);
    assert!(non_ascii.valid());
    assert!(store.update_closed_project_pr(&scope, &id, non_ascii));
    assert!(store.update_closed_project_pr(&scope, &id, merged.clone()));

    // Round-trip through JSON and verify invalid PR URLs are rejected.
    let bytes = serde_json::to_vec(&SavedClosedProjects {
        projects: store.closed_projects.clone(),
    })
    .unwrap();
    let restored: SavedClosedProjects = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored.projects[0].pr, Some(merged.clone()));

    let mut bad = restored.projects[0].clone();
    bad.pr.as_mut().unwrap().url = "javascript:alert(1)".into();
    assert!(!bad.valid());
    assert!(!store.update_closed_project_pr(&scope, &id, bad.pr.unwrap()));
}
