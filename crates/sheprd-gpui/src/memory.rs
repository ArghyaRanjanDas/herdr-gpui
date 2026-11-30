//! Memory: view, create, edit, pin, and forget per-repository agent memory
//! entries (`sheprd-memory`) from a three-column browser in the activity bar.
//!
//! All Git checkout resolution and SQLite reads/writes run on GPUI's
//! background executor; rendering reads prepared state only. Deletions are
//! staged behind a 5-second Undo window before running `DELETE FROM memories`
//! so an accidental click restores the exact row and its `#id`.
// i18n: migrated

mod editor;
pub(crate) mod io;
pub(crate) mod model;
mod view;

#[cfg(feature = "integration-test")]
pub(crate) mod native;

#[cfg(test)]
mod tests;

use crate::{
    SheprdWindow,
    i18n::fl,
    multiline_input::{self, MultilineInput},
    search_input::{self, SearchInput},
};
use gpui::{prelude::*, *};
use model::{Draft, EditorTab, EntryRef, Nav, PendingDelete, RepoMemory, ScopeChoice};
use sheprd_control_protocol::ActivityPanel;
use sheprd_memory::{Entry, Kind};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// How long a forgotten entry waits in the Undo toast before committing to SQLite.
const UNDO_WINDOW: Duration = Duration::from_secs(5);
/// How often the section refreshes open stores while visible on screen.
const REFRESH_EVERY: Duration = Duration::from_secs(15);

/// Lazily initialized UI state while the Memory section is open.
pub(crate) struct Page {
    pub(crate) search: Entity<SearchInput>,
    pub(crate) branch_input: Entity<SearchInput>,
    pub(crate) name_input: Entity<SearchInput>,
    pub(crate) text_input: Entity<MultilineInput>,
    pub(crate) details_input: Entity<MultilineInput>,
    pub(crate) rail_scroll: ScrollHandle,
    pub(crate) list_scroll: ScrollHandle,
    pub(crate) editor_scroll: ScrollHandle,
    pub(crate) nav: Nav,
    pub(crate) kind_filter: Option<Kind>,
    pub(crate) query: String,
    pub(crate) selected: Option<EntryRef>,
    pub(crate) creating: bool,
    pub(crate) tab: EditorTab,
    pub(crate) draft: Option<Draft>,
    pub(crate) error: Option<String>,
    pub(crate) saving: bool,
    syncing_inputs: bool,
    _subscriptions: Vec<Subscription>,
}

/// Window-owned state for the Memory activity bar section.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) repos: Vec<RepoMemory>,
    pub(crate) page: Option<Page>,
    pub(crate) loading: bool,
    pub(crate) pending_delete: Option<PendingDelete>,
    undo_task: Option<Task<()>>,
    load_task: Option<Task<()>>,
    write_task: Option<Task<()>>,
    last_refresh: Option<Instant>,
    last_candidates: Vec<io::Candidate>,
    shown: bool,
}

impl Drop for State {
    fn drop(&mut self) {
        if let Some(pending) = self.pending_delete.take() {
            let ids: Vec<i64> = pending.entries.iter().map(|entry| entry.id).collect();
            let repo = pending.repo;
            let db_path = pending.db_path;
            let _ = std::thread::Builder::new()
                .name("sheprd-memory-flush".into())
                .spawn(move || {
                    let _ = io::forget_entries(repo, &db_path, &ids);
                });
        }
    }
}

impl State {
    pub(crate) fn hidden_set(&self) -> HashSet<(PathBuf, i64)> {
        self.pending_delete
            .as_ref()
            .map(PendingDelete::hidden_set)
            .unwrap_or_default()
    }

    pub(crate) fn repo(&self, common_dir: &Path) -> Option<&RepoMemory> {
        self.repos.iter().find(|repo| repo.common_dir == common_dir)
    }

    pub(crate) fn find_entry(&self, target: &EntryRef) -> Option<(&RepoMemory, &Entry)> {
        let repo = self.repo(&target.repo)?;
        let entry = repo.entries.iter().find(|entry| entry.id == target.id)?;
        Some((repo, entry))
    }
}

impl SheprdWindow {
    /// Polled on the window tick: keeps the page initialized and stores fresh
    /// while the Memory section is shown, and flushes pending deletes when left.
    pub(crate) fn poll_memory(&mut self, cx: &mut Context<Self>) {
        let shown = self.activity_section() == Some(ActivityPanel::Memory);
        if !shown {
            if self.memory.shown {
                self.memory.shown = false;
                self.commit_pending_memory_delete(cx);
            }
            return;
        }
        let just_opened = !self.memory.shown;
        self.memory.shown = true;
        self.ensure_memory_page(cx);
        let candidates = self.memory_candidates();
        let candidates_changed = candidates != self.memory.last_candidates;
        let due = just_opened
            || candidates_changed
            || self
                .memory
                .last_refresh
                .is_none_or(|at| at.elapsed() >= REFRESH_EVERY);
        if due && self.memory.load_task.is_none() {
            self.refresh_memory(cx);
        }
    }

    /// Local checkout paths discovered from this window's open workspaces,
    /// with the currently focused workspace listed first.
    fn memory_candidates(&self) -> Vec<io::Candidate> {
        let mut out: Vec<io::Candidate> = Vec::new();
        if let Some(focused) = self.selected_workspace_path()
            && !self.selected_is_remote()
        {
            out.push(io::Candidate {
                path: focused,
                focused: true,
            });
        }
        for spec in self.repo_specs() {
            if spec.request.target.is_remote() {
                continue;
            }
            let path = PathBuf::from(&spec.request.checkout);
            if out.iter().any(|existing| existing.path == path) {
                continue;
            }
            out.push(io::Candidate {
                path,
                focused: false,
            });
        }
        out
    }

    /// Creates the Memory page's input entities once and refreshes their theme
    /// and UI font whenever appearance changes.
    pub(crate) fn ensure_memory_page(&mut self, cx: &mut Context<Self>) {
        let (font, theme) = (self.config.ui.clone(), self.theme.clone());
        if let Some(page) = &self.memory.page {
            page.search.update(cx, |input, cx| {
                input.set_appearance(font.clone(), theme.clone(), cx)
            });
            page.branch_input.update(cx, |input, cx| {
                input.set_appearance(font.clone(), theme.clone(), cx)
            });
            page.name_input.update(cx, |input, cx| {
                input.set_appearance(font.clone(), theme.clone(), cx)
            });
            page.text_input.update(cx, |input, cx| {
                input.set_appearance(font.clone(), theme.clone(), cx)
            });
            page.details_input
                .update(cx, |input, cx| input.set_appearance(font, theme, cx));
            return;
        }
        let search = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_placeholder_with(|| fl!("memory-search"), cx);
            input.set_appearance(font.clone(), theme.clone(), cx);
            input
        });
        let branch_input = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_placeholder_with(|| fl!("memory-field-branch-placeholder"), cx);
            input.set_appearance(font.clone(), theme.clone(), cx);
            input
        });
        let name_input = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_placeholder_with(|| fl!("memory-field-name-placeholder"), cx);
            input.set_appearance(font.clone(), theme.clone(), cx);
            input
        });
        let text_input = cx.new(|cx| {
            let mut input = MultilineInput::new(cx);
            input.set_placeholder_with(|| fl!("memory-field-text-placeholder"), cx);
            input.set_appearance(font.clone(), theme.clone(), cx);
            input
        });
        let details_input = cx.new(|cx| {
            let mut input = MultilineInput::new(cx);
            input.set_placeholder_with(|| fl!("memory-field-details-placeholder"), cx);
            input.set_appearance(font, theme, cx);
            input
        });

        let sub_search = cx.subscribe(&search, |this, input, _: &search_input::Changed, cx| {
            let text = input.read(cx).text().to_owned();
            if let Some(page) = &mut this.memory.page {
                page.query = text;
            }
            cx.notify();
        });
        let sub_branch = cx.subscribe(
            &branch_input,
            |this, input, _: &search_input::Changed, cx| {
                let text = input.read(cx).text().to_owned();
                if let Some(page) = &mut this.memory.page
                    && !page.syncing_inputs
                    && let Some(draft) = &mut page.draft
                {
                    draft.branch = text;
                    page.error = None;
                    cx.notify();
                }
            },
        );
        let sub_name = cx.subscribe(&name_input, |this, input, _: &search_input::Changed, cx| {
            let text = input.read(cx).text().to_owned();
            if let Some(page) = &mut this.memory.page
                && !page.syncing_inputs
                && let Some(draft) = &mut page.draft
            {
                draft.name = text;
                page.error = None;
                cx.notify();
            }
        });
        let sub_text = cx.subscribe(
            &text_input,
            |this, input, _: &multiline_input::Changed, cx| {
                let text = input.read(cx).text().to_owned();
                if let Some(page) = &mut this.memory.page
                    && !page.syncing_inputs
                    && let Some(draft) = &mut page.draft
                {
                    draft.text = text;
                    page.error = None;
                    cx.notify();
                }
            },
        );
        let sub_details = cx.subscribe(
            &details_input,
            |this, input, _: &multiline_input::Changed, cx| {
                let text = input.read(cx).text().to_owned();
                if let Some(page) = &mut this.memory.page
                    && !page.syncing_inputs
                    && let Some(draft) = &mut page.draft
                {
                    draft.details = text;
                    page.error = None;
                    cx.notify();
                }
            },
        );

        let default_nav = self
            .memory
            .repos
            .first()
            .map(|repo| Nav::RepoAll(repo.common_dir.clone()))
            .unwrap_or(Nav::AllPinned);

        self.memory.page = Some(Page {
            search,
            branch_input,
            name_input,
            text_input,
            details_input,
            rail_scroll: ScrollHandle::new(),
            list_scroll: ScrollHandle::new(),
            editor_scroll: ScrollHandle::new(),
            nav: default_nav,
            kind_filter: None,
            query: String::new(),
            selected: None,
            creating: false,
            tab: EditorTab::Entry,
            draft: None,
            error: None,
            saving: false,
            syncing_inputs: false,
            _subscriptions: vec![sub_search, sub_branch, sub_name, sub_text, sub_details],
        });
        self.reconcile_memory_selection(cx);
        cx.notify();
    }

    /// Reloads discovered repositories and their memory stores off the UI thread.
    pub(crate) fn refresh_memory(&mut self, cx: &mut Context<Self>) {
        let candidates = self.memory_candidates();
        self.memory.last_candidates = candidates.clone();
        self.memory.last_refresh = Some(Instant::now());
        self.memory.loading = true;
        let work = cx
            .background_executor()
            .spawn(async move { io::discover_and_load(&candidates) });
        self.memory.load_task = Some(cx.spawn(async move |this, cx| {
            let repos = work.await;
            let _ = this.update(cx, |this, cx| {
                this.memory.loading = false;
                this.memory.load_task = None;
                this.install_memory_repos(repos, cx);
            });
        }));
        cx.notify();
    }

    /// Installs synthetic repositories for native screenshot captures without
    /// triggering background disk reads.
    #[cfg(feature = "integration-test")]
    pub(crate) fn install_memory_fixture(
        &mut self,
        repos: Vec<RepoMemory>,
        cx: &mut Context<Self>,
    ) {
        self.memory.shown = true;
        self.memory.loading = false;
        self.memory.load_task = None;
        self.memory.last_candidates = self.memory_candidates();
        self.memory.last_refresh = Some(Instant::now());
        self.ensure_memory_page(cx);
        self.install_memory_repos(repos, cx);
    }

    /// Replaces the loaded repositories and reconciles navigation/selection
    /// without clobbering an unsaved draft the user is actively typing.
    pub(crate) fn install_memory_repos(&mut self, repos: Vec<RepoMemory>, cx: &mut Context<Self>) {
        self.memory.repos = repos;
        let Some(page) = &mut self.memory.page else {
            cx.notify();
            return;
        };
        let nav_valid = match &page.nav {
            Nav::AllPinned | Nav::BranchHandoffs => true,
            Nav::RepoAll(dir) | Nav::RepoWide(dir) | Nav::RepoBranch { repo: dir, .. } => {
                self.memory.repos.iter().any(|repo| repo.common_dir == *dir)
            }
        };
        if !nav_valid
            || (matches!(page.nav, Nav::AllPinned)
                && page.selected.is_none()
                && !self.memory.repos.is_empty())
        {
            page.nav = self
                .memory
                .repos
                .first()
                .map(|repo| Nav::RepoAll(repo.common_dir.clone()))
                .unwrap_or(Nav::AllPinned);
        }
        self.reconcile_memory_selection(cx);
        cx.notify();
    }

    /// Keeps selection pointing at a visible entry and hydrates the editor
    /// when not editing a dirty draft or composing a new entry.
    pub(crate) fn reconcile_memory_selection(&mut self, cx: &mut Context<Self>) {
        let hidden = self.memory.hidden_set();
        let Some(page) = &self.memory.page else {
            return;
        };
        if page.creating {
            return;
        }
        let still_exists = page.selected.as_ref().is_some_and(|sel| {
            !hidden.contains(&(sel.repo.clone(), sel.id)) && self.memory.find_entry(sel).is_some()
        });
        if still_exists {
            if let Some(sel) = page.selected.clone()
                && let Some((repo, entry)) = self.memory.find_entry(&sel)
            {
                let dirty = page
                    .draft
                    .as_ref()
                    .is_some_and(|draft| draft.differs_from(entry));
                if !dirty || page.draft.is_none() {
                    let draft = Draft::from_entry(
                        repo.common_dir.clone(),
                        entry,
                        repo.active_branch.as_deref(),
                    );
                    self.set_memory_draft(Some(draft), cx);
                }
            }
            return;
        }
        let first = model::filter_entries(
            &self.memory.repos,
            &page.nav,
            page.kind_filter,
            &page.query,
            &hidden,
        )
        .first()
        .map(|listed| EntryRef {
            repo: listed.repo.common_dir.clone(),
            id: listed.entry.id,
        });
        if let Some(page) = &mut self.memory.page {
            page.selected = first.clone();
        }
        if let Some(sel) = first
            && let Some((repo, entry)) = self.memory.find_entry(&sel)
        {
            let draft = Draft::from_entry(
                repo.common_dir.clone(),
                entry,
                repo.active_branch.as_deref(),
            );
            self.set_memory_draft(Some(draft), cx);
        } else {
            self.set_memory_draft(None, cx);
        }
    }

    pub(crate) fn select_memory_nav(&mut self, nav: Nav, cx: &mut Context<Self>) {
        if let Some(page) = &mut self.memory.page {
            page.nav = nav;
            page.creating = false;
            page.error = None;
            page.list_scroll.set_offset(Point::default());
        }
        self.select_first_visible_memory(cx);
        cx.notify();
    }

    pub(crate) fn select_memory_entry(&mut self, target: EntryRef, cx: &mut Context<Self>) {
        let Some((repo, entry)) = self.memory.find_entry(&target) else {
            return;
        };
        let draft = Draft::from_entry(
            repo.common_dir.clone(),
            entry,
            repo.active_branch.as_deref(),
        );
        if let Some(page) = &mut self.memory.page {
            page.selected = Some(target);
            page.creating = false;
            page.tab = EditorTab::Entry;
            page.error = None;
            page.editor_scroll.set_offset(Point::default());
        }
        self.set_memory_draft(Some(draft), cx);
        cx.notify();
    }

    pub(crate) fn start_new_memory(&mut self, cx: &mut Context<Self>) {
        let target_repo = self
            .memory
            .page
            .as_ref()
            .and_then(|page| {
                page.nav
                    .repo()
                    .map(Path::to_path_buf)
                    .or_else(|| page.selected.as_ref().map(|sel| sel.repo.clone()))
            })
            .or_else(|| {
                self.memory
                    .repos
                    .first()
                    .map(|repo| repo.common_dir.clone())
            });
        let Some(repo_dir) = target_repo else {
            return;
        };
        let branch = self
            .memory
            .repo(&repo_dir)
            .and_then(|repo| repo.active_branch.as_deref());
        let mut draft = Draft::blank(repo_dir, branch);
        if let Some(page) = &self.memory.page
            && let Nav::RepoBranch { branch, .. } = &page.nav
        {
            draft.scope = ScopeChoice::Branch;
            draft.branch = branch.clone();
        }
        if let Some(page) = &mut self.memory.page {
            page.creating = true;
            page.tab = EditorTab::Entry;
            page.error = None;
            page.editor_scroll.set_offset(Point::default());
        }
        self.set_memory_draft(Some(draft), cx);
        cx.notify();
    }

    pub(crate) fn revert_memory_draft(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &self.memory.page else {
            return;
        };
        if page.creating {
            if let Some(page) = &mut self.memory.page {
                page.creating = false;
                page.error = None;
            }
            self.reconcile_memory_selection(cx);
            cx.notify();
            return;
        }
        let Some(sel) = page.selected.clone() else {
            return;
        };
        self.select_memory_entry(sel, cx);
    }

    pub(crate) fn save_memory_draft(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &self.memory.page else {
            return;
        };
        if page.saving {
            return;
        }
        let Some(draft) = page.draft.clone() else {
            return;
        };
        if let Err(err) = draft.validate() {
            if let Some(page) = &mut self.memory.page {
                page.error = Some(match err {
                    model::DraftError::BranchEmpty => fl!("memory-error-branch-empty"),
                    model::DraftError::Memory(message) => message,
                });
            }
            cx.notify();
            return;
        }
        let Some(repo) = self.memory.repo(&draft.repo) else {
            return;
        };
        let common_dir = repo.common_dir.clone();
        let db_path = repo.db_path.clone();
        let creating = page.creating;
        let target_id = (!creating)
            .then(|| page.selected.as_ref().map(|sel| sel.id))
            .flatten();
        if let Some(page) = &mut self.memory.page {
            page.saving = true;
            page.error = None;
        }
        let work = cx.background_executor().spawn(async move {
            match target_id {
                Some(id) => io::update_entry(common_dir, &db_path, id, &draft),
                None => io::create_entry(common_dir, &db_path, &draft),
            }
        });
        self.memory.write_task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.memory.write_task = None;
                if let Some(page) = &mut this.memory.page {
                    page.saving = false;
                }
                match result {
                    Ok(snapshot) => this.apply_memory_snapshot(snapshot, true, cx),
                    Err(error) => {
                        if let Some(page) = &mut this.memory.page {
                            page.error = Some(fl!("memory-error-save", error = error.to_string()));
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(crate) fn toggle_memory_pin(&mut self, target: EntryRef, cx: &mut Context<Self>) {
        let Some((repo, entry)) = self.memory.find_entry(&target) else {
            return;
        };
        let common_dir = repo.common_dir.clone();
        let db_path = repo.db_path.clone();
        let next_pinned = !entry.pinned;
        let id = entry.id;
        let work = cx
            .background_executor()
            .spawn(async move { io::set_pin(common_dir, &db_path, id, next_pinned) });
        self.memory.write_task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.memory.write_task = None;
                match result {
                    Ok(snapshot) => this.apply_memory_snapshot(snapshot, false, cx),
                    Err(error) => {
                        if let Some(page) = &mut this.memory.page {
                            page.error = Some(fl!("memory-error-save", error = error.to_string()));
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Stages `entries` for deferred deletion (5s Undo window before SQLite DELETE).
    pub(crate) fn stage_memory_delete(
        &mut self,
        repo_dir: PathBuf,
        entries: Vec<Entry>,
        from_prune: bool,
        cx: &mut Context<Self>,
    ) {
        if entries.is_empty() {
            return;
        }
        // Commit any earlier pending delete before starting a new undo window.
        self.commit_pending_memory_delete(cx);
        let Some(db_path) = self.memory.repo(&repo_dir).map(|repo| repo.db_path.clone()) else {
            return;
        };
        self.memory.pending_delete = Some(PendingDelete {
            repo: repo_dir,
            db_path,
            entries,
            from_prune,
        });
        self.memory.undo_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_WINDOW).await;
            let _ = this.update(cx, |this, cx| {
                this.commit_pending_memory_delete(cx);
            });
        }));
        self.reconcile_memory_selection(cx);
        cx.notify();
    }

    /// Cancels the pending delete so the original entries remain untouched in SQLite.
    pub(crate) fn undo_memory_delete(&mut self, cx: &mut Context<Self>) {
        self.memory.undo_task = None;
        let Some(pending) = self.memory.pending_delete.take() else {
            return;
        };
        if let Some(first) = pending.entries.first() {
            self.select_memory_entry(
                EntryRef {
                    repo: pending.repo,
                    id: first.id,
                },
                cx,
            );
        }
        cx.notify();
    }

    /// Flushes any staged delete to SQLite on the background executor.
    pub(crate) fn commit_pending_memory_delete(&mut self, cx: &mut Context<Self>) {
        self.memory.undo_task = None;
        let Some(pending) = self.memory.pending_delete.take() else {
            return;
        };
        let common_dir = pending.repo;
        let db_path = pending.db_path;
        let ids: Vec<i64> = pending.entries.iter().map(|entry| entry.id).collect();
        let work = cx
            .background_executor()
            .spawn(async move { io::forget_entries(common_dir, &db_path, &ids) });
        self.memory.write_task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.memory.write_task = None;
                match result {
                    Ok(snapshot) => this.apply_memory_snapshot(snapshot, false, cx),
                    Err(error) => {
                        if let Some(page) = &mut this.memory.page {
                            page.error =
                                Some(fl!("memory-error-delete", error = error.to_string()));
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Stages all stale branch-scoped handoffs of `repo_dir` for deferred deletion.
    pub(crate) fn prune_merged_memory_handoffs(
        &mut self,
        repo_dir: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let hidden = self.memory.hidden_set();
        let Some(stale) = self
            .memory
            .repo(&repo_dir)
            .map(|repo| repo.stale_handoffs(&hidden))
        else {
            return;
        };
        self.stage_memory_delete(repo_dir, stale, true, cx);
    }

    fn apply_memory_snapshot(
        &mut self,
        snapshot: io::RepoSnapshot,
        select_saved: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(repo) = self
            .memory
            .repos
            .iter_mut()
            .find(|repo| repo.common_dir == snapshot.common_dir)
        {
            repo.entries = snapshot.entries;
            repo.total = snapshot.total;
            repo.pinned = snapshot.pinned;
            repo.error = None;
        }
        if select_saved && let Some(id) = snapshot.saved_id {
            self.select_memory_entry(
                EntryRef {
                    repo: snapshot.common_dir,
                    id,
                },
                cx,
            );
            return;
        }
        self.reconcile_memory_selection(cx);
    }

    fn select_first_visible_memory(&mut self, cx: &mut Context<Self>) {
        let hidden = self.memory.hidden_set();
        let first = self.memory.page.as_ref().and_then(|page| {
            model::filter_entries(
                &self.memory.repos,
                &page.nav,
                page.kind_filter,
                &page.query,
                &hidden,
            )
            .first()
            .map(|listed| EntryRef {
                repo: listed.repo.common_dir.clone(),
                id: listed.entry.id,
            })
        });
        if let Some(sel) = first {
            self.select_memory_entry(sel, cx);
        } else {
            if let Some(page) = &mut self.memory.page {
                page.selected = None;
            }
            self.set_memory_draft(None, cx);
        }
    }

    fn set_memory_draft(&mut self, draft: Option<Draft>, cx: &mut Context<Self>) {
        let Some(page) = &mut self.memory.page else {
            return;
        };
        page.draft = draft.clone();
        page.syncing_inputs = true;
        let (branch, name, text, details) = match draft {
            Some(draft) => (draft.branch, draft.name, draft.text, draft.details),
            None => (String::new(), String::new(), String::new(), String::new()),
        };
        let branch_input = page.branch_input.clone();
        let name_input = page.name_input.clone();
        let text_input = page.text_input.clone();
        let details_input = page.details_input.clone();
        branch_input.update(cx, |input, cx| input.set_text_at(&branch, branch.len(), cx));
        name_input.update(cx, |input, cx| input.set_text_at(&name, name.len(), cx));
        text_input.update(cx, |input, cx| input.set_text_at(&text, text.len(), cx));
        details_input.update(cx, |input, cx| {
            input.set_text_at(&details, details.len(), cx)
        });
        if let Some(page) = &mut self.memory.page {
            page.syncing_inputs = false;
        }
    }
}
