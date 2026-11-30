//! Serialized FIFO SQLite write queue, 5-second deferred delete Undo window,
//! and awaited shutdown flushes for the Memory activity section.
// i18n: migrated

use super::{
    io,
    model::{Draft, EntryRef, PendingDelete},
};
use crate::{SheprdWindow, i18n::fl};
use gpui::{App, Context, Global, Task};
use sheprd_memory::Entry;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// How long a forgotten entry waits in the Undo toast before committing to SQLite.
const UNDO_WINDOW: Duration = Duration::from_secs(5);

/// Pending window-close write flushes kept alive on the app until quit
/// awaits them so closing the last window never drops a queued save, pin,
/// or staged deletion.
#[derive(Default)]
struct PendingFlushes {
    tasks: Vec<(Arc<AtomicBool>, Task<()>)>,
    quit_hooked: bool,
}

impl Global for PendingFlushes {}

fn register_quit_flush(done: Arc<AtomicBool>, task: Task<()>, cx: &mut App) {
    if !cx.has_global::<PendingFlushes>() {
        cx.set_global(PendingFlushes::default());
    }
    let need_hook = {
        let flushes = cx.global_mut::<PendingFlushes>();
        flushes
            .tasks
            .retain(|(finished, _)| !finished.load(Ordering::Acquire));
        flushes.tasks.push((done, task));
        let first = !flushes.quit_hooked;
        flushes.quit_hooked = true;
        first
    };
    if need_hook {
        cx.on_app_quit(|cx| {
            let tasks = if cx.has_global::<PendingFlushes>() {
                std::mem::take(&mut cx.global_mut::<PendingFlushes>().tasks)
            } else {
                Vec::new()
            };
            async move {
                for (_, task) in tasks {
                    task.await;
                }
            }
        })
        .detach();
    }
}

/// One serialized SQLite mutation waiting in the window's write queue.
pub(super) enum WriteOp {
    Save {
        common_dir: PathBuf,
        db_path: PathBuf,
        target_id: Option<i64>,
        draft: Draft,
        expected_creating: bool,
        expected_create_epoch: u64,
        expected_selected: Option<EntryRef>,
    },
    Pin {
        common_dir: PathBuf,
        db_path: PathBuf,
        id: i64,
        pinned: bool,
    },
    Forget {
        common_dir: PathBuf,
        db_path: PathBuf,
        ids: Vec<i64>,
    },
}

fn run_write_op(op: &WriteOp) -> Result<io::RepoSnapshot, sheprd_memory::Error> {
    match op {
        WriteOp::Save {
            common_dir,
            db_path,
            target_id: Some(id),
            draft,
            ..
        } => io::update_entry(common_dir.clone(), db_path, *id, draft),
        WriteOp::Save {
            common_dir,
            db_path,
            target_id: None,
            draft,
            ..
        } => io::create_entry(common_dir.clone(), db_path, draft),
        WriteOp::Pin {
            common_dir,
            db_path,
            id,
            pinned,
        } => io::set_pin(common_dir.clone(), db_path, *id, *pinned),
        WriteOp::Forget {
            common_dir,
            db_path,
            ids,
        } => io::forget_entries(common_dir.clone(), db_path, ids),
    }
}

impl super::State {
    /// Extracts the active write task and every queued/staged mutation
    /// (saves, pins, and deletes in FIFO order) so close/quit can await all
    /// accepted writes before exiting.
    pub(super) fn take_all_pending_writes(&mut self) -> (Option<Task<()>>, Vec<WriteOp>) {
        self.undo_task = None;
        self.pending_refresh = false;
        let active = self.write_task.take();
        let mut remaining: Vec<WriteOp> = self.pending_writes.drain(..).collect();
        if let Some(pending) = self.pending_delete.take() {
            let ids = pending.entries.iter().map(|entry| entry.id).collect();
            remaining.push(WriteOp::Forget {
                common_dir: pending.repo,
                db_path: pending.db_path,
                ids,
            });
        }
        (active, remaining)
    }
}

impl SheprdWindow {
    /// Awaited by `cx.on_app_quit`: finishes the in-flight write and commits
    /// every queued save, pin, and staged deletion before the process exits.
    pub(crate) fn flush_memory_on_quit(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let (active, remaining) = self.memory.take_all_pending_writes();
        if active.is_none() && remaining.is_empty() {
            return Task::ready(());
        }
        cx.spawn(async move |_, cx| {
            if let Some(active) = active {
                active.await;
            }
            if !remaining.is_empty() {
                cx.background_executor()
                    .spawn(async move {
                        for op in remaining {
                            let _ = run_write_op(&op);
                        }
                    })
                    .await;
            }
        })
    }

    /// Called by `cx.on_release`: keeps the active write and all queued saves,
    /// pins, and staged deletions running after the window closes, and
    /// registers the task with app quit so closing the last window awaits them.
    pub(crate) fn flush_memory_on_release(&mut self, cx: &mut App) {
        let (active, remaining) = self.memory.take_all_pending_writes();
        if active.is_none() && remaining.is_empty() {
            return;
        }
        let done = Arc::new(AtomicBool::new(false));
        let finish_flag = Arc::clone(&done);
        let task = cx.spawn(async move |cx| {
            if let Some(active) = active {
                active.await;
            }
            if !remaining.is_empty() {
                cx.background_executor()
                    .spawn(async move {
                        for op in remaining {
                            let _ = run_write_op(&op);
                        }
                    })
                    .await;
            }
            finish_flag.store(true, Ordering::Release);
        });
        register_quit_flush(done, task, cx);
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
                    super::model::DraftError::BranchEmpty => fl!("memory-error-branch-empty"),
                    super::model::DraftError::Memory(message) => message,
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
        let create_epoch = page.create_epoch;
        let selected = page.selected.clone();
        let target_id = (!creating)
            .then(|| selected.as_ref().map(|sel| sel.id))
            .flatten();
        if let Some(page) = &mut self.memory.page {
            page.error = None;
        }
        self.enqueue_memory_write(
            WriteOp::Save {
                common_dir,
                db_path,
                target_id,
                draft,
                expected_creating: creating,
                expected_create_epoch: create_epoch,
                expected_selected: selected,
            },
            cx,
        );
    }

    pub(crate) fn toggle_memory_pin(&mut self, target: EntryRef, cx: &mut Context<Self>) {
        let Some((repo, entry)) = self.memory.find_entry(&target) else {
            return;
        };
        self.enqueue_memory_write(
            WriteOp::Pin {
                common_dir: repo.common_dir.clone(),
                db_path: repo.db_path.clone(),
                id: entry.id,
                pinned: !entry.pinned,
            },
            cx,
        );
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

    /// Enqueues any staged delete onto the serialized SQLite write queue.
    pub(crate) fn commit_pending_memory_delete(&mut self, cx: &mut Context<Self>) {
        self.memory.undo_task = None;
        let Some(pending) = self.memory.pending_delete.take() else {
            return;
        };
        let ids: Vec<i64> = pending.entries.iter().map(|entry| entry.id).collect();
        self.enqueue_memory_write(
            WriteOp::Forget {
                common_dir: pending.repo,
                db_path: pending.db_path,
                ids,
            },
            cx,
        );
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

    pub(super) fn enqueue_memory_write(&mut self, op: WriteOp, cx: &mut Context<Self>) {
        self.memory.write_epoch = self.memory.write_epoch.wrapping_add(1);
        if matches!(op, WriteOp::Save { .. }) {
            self.memory.in_flight_saves += 1;
            if let Some(page) = &mut self.memory.page {
                page.saving = true;
            }
        }
        self.memory.pending_writes.push_back(op);
        if self.memory.write_task.is_none() {
            self.drain_memory_writes(cx);
        }
        cx.notify();
    }

    fn drain_memory_writes(&mut self, cx: &mut Context<Self>) {
        let Some(op) = self.memory.pending_writes.pop_front() else {
            if self.memory.pending_refresh && self.memory.load_task.is_none() {
                self.memory.pending_refresh = false;
                let candidates = self.memory.last_candidates.clone();
                self.refresh_memory_for(candidates, cx);
            }
            return;
        };
        enum Completion {
            Save {
                common_dir: PathBuf,
                expected_creating: bool,
                expected_create_epoch: u64,
                expected_selected: Option<EntryRef>,
                saved_draft: Draft,
            },
            Pin {
                common_dir: PathBuf,
            },
            Forget,
        }
        let completion = match &op {
            WriteOp::Save {
                common_dir,
                expected_creating,
                expected_create_epoch,
                expected_selected,
                draft,
                ..
            } => Completion::Save {
                common_dir: common_dir.clone(),
                expected_creating: *expected_creating,
                expected_create_epoch: *expected_create_epoch,
                expected_selected: expected_selected.clone(),
                saved_draft: draft.clone(),
            },
            WriteOp::Pin { common_dir, .. } => Completion::Pin {
                common_dir: common_dir.clone(),
            },
            WriteOp::Forget { .. } => Completion::Forget,
        };
        let work = cx
            .background_executor()
            .spawn(async move { run_write_op(&op) });

        self.memory.write_task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.memory.write_task = None;
                this.memory.write_epoch = this.memory.write_epoch.wrapping_add(1);
                let is_save = matches!(completion, Completion::Save { .. });
                if is_save {
                    this.memory.in_flight_saves = this.memory.in_flight_saves.saturating_sub(1);
                    if let Some(page) = &mut this.memory.page {
                        page.saving = this.memory.in_flight_saves > 0;
                    }
                }
                match (completion, result) {
                    (
                        Completion::Save {
                            expected_creating,
                            expected_create_epoch,
                            expected_selected,
                            saved_draft,
                            ..
                        },
                        Ok(snapshot),
                    ) => {
                        this.finish_memory_save(
                            snapshot,
                            expected_creating,
                            expected_create_epoch,
                            expected_selected,
                            saved_draft,
                            cx,
                        );
                    }
                    (Completion::Pin { .. } | Completion::Forget, Ok(snapshot)) => {
                        this.update_repo_snapshot(&snapshot);
                        this.reconcile_memory_selection(cx);
                    }
                    (Completion::Forget, Err(error)) => {
                        if let Some(page) = &mut this.memory.page {
                            page.error =
                                Some(fl!("memory-error-delete", error = error.to_string()));
                        }
                    }
                    (
                        Completion::Save {
                            common_dir,
                            expected_creating,
                            expected_selected,
                            ..
                        },
                        Err(error),
                    ) => {
                        let missing_id = match error {
                            sheprd_memory::Error::NotFound { id } => Some(id),
                            _ => None,
                        };
                        if let Some(id) = missing_id {
                            this.remove_missing_entry(&common_dir, id);
                        }
                        if let Some(page) = &mut this.memory.page {
                            page.error = Some(fl!("memory-error-save", error = error.to_string()));
                            // Entry was deleted externally before Save ran: keep the
                            // user's text in Create mode so refreshes do not discard it
                            // and retrying Save recreates it cleanly.
                            if missing_id.is_some()
                                && !expected_creating
                                && !page.creating
                                && page.selected == expected_selected
                                && page.draft.is_some()
                            {
                                page.creating = true;
                                page.create_epoch = page.create_epoch.wrapping_add(1);
                                page.selected = None;
                                page.draft_base = None;
                            }
                        }
                        if missing_id.is_some() && !this.memory.last_candidates.is_empty() {
                            this.memory.pending_refresh = true;
                        }
                    }
                    (Completion::Pin { common_dir }, Err(error)) => {
                        let missing_id = match error {
                            sheprd_memory::Error::NotFound { id } => Some(id),
                            _ => None,
                        };
                        if let Some(id) = missing_id {
                            this.remove_missing_entry(&common_dir, id);
                            this.reconcile_memory_selection(cx);
                            if !this.memory.last_candidates.is_empty() {
                                this.memory.pending_refresh = true;
                            }
                        }
                        if let Some(page) = &mut this.memory.page {
                            page.error = Some(fl!("memory-error-save", error = error.to_string()));
                        }
                    }
                }
                this.drain_memory_writes(cx);
                cx.notify();
            });
        }));
    }

    fn finish_memory_save(
        &mut self,
        snapshot: io::RepoSnapshot,
        expected_creating: bool,
        expected_create_epoch: u64,
        expected_selected: Option<EntryRef>,
        saved_draft: Draft,
        cx: &mut Context<Self>,
    ) {
        self.update_repo_snapshot(&snapshot);
        let Some(saved_id) = snapshot.saved_id else {
            self.reconcile_memory_selection(cx);
            return;
        };
        let saved_ref = EntryRef {
            repo: snapshot.common_dir.clone(),
            id: saved_id,
        };
        let editor_unchanged = self.memory.page.as_ref().is_some_and(|page| {
            page.creating == expected_creating
                && (!expected_creating || page.create_epoch == expected_create_epoch)
                && page.selected == expected_selected
                && page.draft.as_ref() == Some(&saved_draft)
        });
        if editor_unchanged {
            self.select_memory_entry(saved_ref, cx);
            return;
        }
        // User kept typing in the same Create form while the write ran: attach
        // the newly created ID and update the baseline while preserving newer
        // typing so a subsequent Save updates that row instead of duplicating it.
        let still_creating_same = expected_creating
            && self.memory.page.as_ref().is_some_and(|page| {
                page.creating
                    && page.create_epoch == expected_create_epoch
                    && page
                        .draft
                        .as_ref()
                        .is_some_and(|draft| draft.repo == snapshot.common_dir)
            });
        if still_creating_same {
            let baseline = self.memory.find_entry(&saved_ref).map(|(repo, entry)| {
                Draft::from_entry(
                    repo.common_dir.clone(),
                    entry,
                    repo.active_branch.as_deref(),
                )
            });
            if let Some(page) = &mut self.memory.page {
                page.creating = false;
                page.selected = Some(saved_ref);
                page.draft_base = baseline;
            }
            return;
        }
        // User kept typing in the same existing entry while Save ran: refresh
        // the baseline to what SQLite now holds without overwriting newer edits.
        let still_editing_same =
            !expected_creating
                && self.memory.page.as_ref().is_some_and(|page| {
                    !page.creating && page.selected.as_ref() == Some(&saved_ref)
                });
        if still_editing_same {
            let baseline = self.memory.find_entry(&saved_ref).map(|(repo, entry)| {
                Draft::from_entry(
                    repo.common_dir.clone(),
                    entry,
                    repo.active_branch.as_deref(),
                )
            });
            if let Some(page) = &mut self.memory.page {
                page.draft_base = baseline;
            }
            return;
        }
        self.reconcile_memory_selection(cx);
    }

    fn update_repo_snapshot(&mut self, snapshot: &io::RepoSnapshot) {
        if let Some(repo) = self
            .memory
            .repos
            .iter_mut()
            .find(|repo| repo.common_dir == snapshot.common_dir)
        {
            repo.entries = snapshot.entries.clone();
            repo.total = snapshot.total;
            repo.pinned = snapshot.pinned;
            repo.error = None;
        }
    }

    fn remove_missing_entry(&mut self, common_dir: &std::path::Path, id: i64) {
        if let Some(repo) = self
            .memory
            .repos
            .iter_mut()
            .find(|repo| repo.common_dir == common_dir)
        {
            repo.entries.retain(|entry| entry.id != id);
            repo.total = repo.entries.len();
            repo.pinned = repo.entries.iter().filter(|entry| entry.pinned).count();
        }
    }
}
