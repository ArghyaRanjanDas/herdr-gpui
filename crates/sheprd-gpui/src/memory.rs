//! Memory: view, create, edit, pin, and forget per-repository agent memory
//! entries (`sheprd-memory`) from a responsive three-column browser in the
//! activity bar.
//!
//! All Git checkout resolution and SQLite reads/writes run on GPUI's
//! background executor; writes serialize through `writes.rs` so overlapping
//! saves, pins, and deletes never cancel one another.
// i18n: migrated

mod editor;
pub(crate) mod io;
pub(crate) mod model;
#[cfg(feature = "integration-test")]
pub(crate) mod native;
mod rail;
mod view;
mod writes;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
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
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use writes::WriteOp;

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
    pub(crate) compact_nav_scroll: ScrollHandle,
    pub(crate) list_scroll: ScrollHandle,
    pub(crate) editor_scroll: ScrollHandle,
    pub(crate) nav: Nav,
    pub(crate) kind_filter: Option<Kind>,
    pub(crate) query: String,
    pub(crate) selected: Option<EntryRef>,
    pub(crate) creating: bool,
    /// In single-column compact mode (`< 540px`), whether the editor is shown.
    pub(crate) compact_editor: bool,
    pub(crate) tab: EditorTab,
    pub(crate) draft: Option<Draft>,
    /// The entry snapshot `draft` started from, so refreshes distinguish local
    /// edits from external changes by an agent or another window.
    pub(crate) draft_base: Option<Draft>,
    pub(crate) error: Option<String>,
    pub(crate) saving: bool,
    pub(super) create_epoch: u64,
    _subscriptions: Vec<Subscription>,
}

impl Page {
    /// True when the user has modified the editor relative to the baseline
    /// snapshot they opened (or is composing a new entry).
    pub(crate) fn is_locally_dirty(&self) -> bool {
        if self.creating {
            return true;
        }
        self.draft
            .as_ref()
            .zip(self.draft_base.as_ref())
            .is_some_and(|(draft, base)| draft != base)
    }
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
    pending_writes: VecDeque<WriteOp>,
    write_task: Option<Task<()>>,
    in_flight_saves: usize,
    write_epoch: u64,
    pending_refresh: bool,
    last_refresh: Option<Instant>,
    last_candidates: Vec<io::Candidate>,
    shown: bool,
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
            compact_nav_scroll: ScrollHandle::new(),
            list_scroll: ScrollHandle::new(),
            editor_scroll: ScrollHandle::new(),
            nav: default_nav,
            kind_filter: None,
            query: String::new(),
            selected: None,
            creating: false,
            compact_editor: false,
            tab: EditorTab::Entry,
            draft: None,
            draft_base: None,
            error: None,
            saving: self.memory.in_flight_saves > 0,
            create_epoch: 0,
            _subscriptions: vec![sub_search, sub_branch, sub_name, sub_text, sub_details],
        });
        self.reconcile_memory_selection(cx);
        cx.notify();
    }

    /// Reloads discovered repositories and their memory stores off the UI thread.
    ///
    /// Reads never overwrite the result of an overlapping write: if writes are
    /// queued/in flight when refresh is requested (or run while the read is in
    /// flight), the stale read is discarded and a fresh reload runs once the
    /// write queue drains.
    pub(crate) fn refresh_memory(&mut self, cx: &mut Context<Self>) {
        let candidates = self.memory_candidates();
        self.refresh_memory_for(candidates, cx);
    }

    pub(super) fn refresh_memory_for(
        &mut self,
        candidates: Vec<io::Candidate>,
        cx: &mut Context<Self>,
    ) {
        self.memory.last_candidates = candidates.clone();
        if self.memory.write_task.is_some() || !self.memory.pending_writes.is_empty() {
            self.memory.pending_refresh = true;
            return;
        }
        let start_epoch = self.memory.write_epoch;
        self.memory.pending_refresh = false;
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
                let overlapped_write = this.memory.write_epoch != start_epoch
                    || this.memory.write_task.is_some()
                    || !this.memory.pending_writes.is_empty();
                if overlapped_write {
                    if this.memory.write_task.is_none() && this.memory.pending_writes.is_empty() {
                        let candidates = this.memory.last_candidates.clone();
                        this.refresh_memory_for(candidates, cx);
                    } else {
                        this.memory.pending_refresh = true;
                    }
                    cx.notify();
                    return;
                }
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
        self.memory.pending_refresh = false;
        self.memory.last_candidates = self.memory_candidates();
        self.memory.last_refresh = Some(Instant::now());
        self.ensure_memory_page(cx);
        self.install_memory_repos(repos, cx);
    }

    /// Replaces the loaded repositories and reconciles navigation/selection
    /// without clobbering an unsaved local draft.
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

    /// Keeps selection pointing at a visible entry and refreshes an untouched
    /// editor from external updates without moving cursors when text is unchanged.
    pub(crate) fn reconcile_memory_selection(&mut self, cx: &mut Context<Self>) {
        let hidden = self.memory.hidden_set();
        let Some(page) = &self.memory.page else {
            return;
        };
        if page.creating {
            return;
        }
        let hidden_selected = page
            .selected
            .as_ref()
            .is_some_and(|sel| hidden.contains(&(sel.repo.clone(), sel.id)));
        let still_exists = !hidden_selected
            && page
                .selected
                .as_ref()
                .is_some_and(|sel| self.memory.find_entry(sel).is_some());
        if still_exists {
            if let Some(sel) = page.selected.clone()
                && let Some((repo, entry)) = self.memory.find_entry(&sel)
            {
                let locally_dirty = page.is_locally_dirty();
                if !locally_dirty || page.draft.is_none() {
                    let fresh = Draft::from_entry(
                        repo.common_dir.clone(),
                        entry,
                        repo.active_branch.as_deref(),
                    );
                    if page.draft.as_ref() != Some(&fresh)
                        || page.draft_base.as_ref() != Some(&fresh)
                    {
                        self.set_memory_draft(Some(fresh.clone()), Some(fresh), cx);
                    }
                }
            }
            return;
        }
        // If the user has unsaved edits open and the entry is not currently in
        // `repos`, never discard their draft. Only promote to Create mode once a
        // successful read of that repository confirms the entry is gone; a failed
        // or missing read keeps the original selected ID so a later Save updates
        // in place instead of inserting a duplicate.
        if !hidden_selected && page.is_locally_dirty() && page.draft.is_some() {
            let confirmed_gone = page.selected.as_ref().is_some_and(|sel| {
                self.memory
                    .repo(&sel.repo)
                    .is_some_and(|repo| repo.error.is_none())
            });
            if confirmed_gone && let Some(page) = &mut self.memory.page {
                page.creating = true;
                page.create_epoch = page.create_epoch.wrapping_add(1);
                page.selected = None;
                page.draft_base = None;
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
            let fresh = Draft::from_entry(
                repo.common_dir.clone(),
                entry,
                repo.active_branch.as_deref(),
            );
            self.set_memory_draft(Some(fresh.clone()), Some(fresh), cx);
        } else {
            self.set_memory_draft(None, None, cx);
        }
    }

    pub(crate) fn select_memory_nav(&mut self, nav: Nav, cx: &mut Context<Self>) {
        if let Some(page) = &mut self.memory.page {
            page.nav = nav;
            page.creating = false;
            page.compact_editor = false;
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
            page.compact_editor = true;
            page.tab = EditorTab::Entry;
            page.error = None;
            page.editor_scroll.set_offset(Point::default());
        }
        self.set_memory_draft(Some(draft.clone()), Some(draft), cx);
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
            page.create_epoch = page.create_epoch.wrapping_add(1);
            page.compact_editor = true;
            page.tab = EditorTab::Entry;
            page.error = None;
            page.editor_scroll.set_offset(Point::default());
        }
        self.set_memory_draft(Some(draft), None, cx);
        cx.notify();
    }

    pub(crate) fn revert_memory_draft(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &self.memory.page else {
            return;
        };
        if page.creating {
            let previous = page.selected.clone();
            if let Some(page) = &mut self.memory.page {
                page.creating = false;
                page.compact_editor = false;
                page.error = None;
            }
            // Clear the cancelled draft explicitly before restoring the selected
            // entry so cancelled text can never be mistaken for local edits.
            self.set_memory_draft(None, None, cx);
            if let Some(sel) = previous
                && !self
                    .memory
                    .hidden_set()
                    .contains(&(sel.repo.clone(), sel.id))
                && self.memory.find_entry(&sel).is_some()
            {
                self.select_memory_entry(sel, cx);
                if let Some(page) = &mut self.memory.page {
                    page.compact_editor = false;
                }
            } else {
                self.reconcile_memory_selection(cx);
            }
            cx.notify();
            return;
        }
        let Some(sel) = page.selected.clone() else {
            return;
        };
        self.select_memory_entry(sel, cx);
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
            if let Some(page) = &mut self.memory.page {
                page.compact_editor = false;
            }
        } else {
            if let Some(page) = &mut self.memory.page {
                page.selected = None;
            }
            self.set_memory_draft(None, None, cx);
        }
    }

    fn set_memory_draft(
        &mut self,
        draft: Option<Draft>,
        base: Option<Draft>,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = &mut self.memory.page else {
            return;
        };
        page.draft = draft.clone();
        page.draft_base = base;
        let (branch, name, text, details) = match draft {
            Some(draft) => (draft.branch, draft.name, draft.text, draft.details),
            None => (String::new(), String::new(), String::new(), String::new()),
        };
        let branch_input = page.branch_input.clone();
        let name_input = page.name_input.clone();
        let text_input = page.text_input.clone();
        let details_input = page.details_input.clone();
        // Skip resetting any input whose text is unchanged so refreshes never
        // move the user's cursor or clear their text selection, and update
        // quietly so syncing from model state never emits a deferred `Changed`.
        branch_input.update(cx, |input, cx| {
            if input.text() != branch {
                input.set_text_quiet(&branch, cx);
            }
        });
        name_input.update(cx, |input, cx| {
            if input.text() != name {
                input.set_text_quiet(&name, cx);
            }
        });
        text_input.update(cx, |input, cx| {
            if input.text() != text {
                input.set_text_quiet(&text, cx);
            }
        });
        details_input.update(cx, |input, cx| {
            if input.text() != details {
                input.set_text_quiet(&details, cx);
            }
        });
    }
}
