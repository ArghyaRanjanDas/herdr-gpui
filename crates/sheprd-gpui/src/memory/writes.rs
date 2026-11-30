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
use std::{collections::VecDeque, path::PathBuf, time::Duration};

/// How long a forgotten entry waits in the Undo toast before committing to SQLite.
const UNDO_WINDOW: Duration = Duration::from_secs(5);

/// Pending window-close delete flushes kept alive on the app until quit
/// awaits them so closing the last window never drops a staged deletion.
#[derive(Default)]
struct PendingFlushes {
    tasks: Vec<Task<()>>,
    quit_hooked: bool,
}

impl Global for PendingFlushes {}

fn register_quit_flush(task: Task<()>, cx: &mut App) {
    if !cx.has_global::<PendingFlushes>() {
        cx.set_global(PendingFlushes::default());
    }
    let need_hook = {
        let flushes = cx.global_mut::<PendingFlushes>();
        flushes.tasks.push(task);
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
                for task in tasks {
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

impl super::State {
    /// Extracts any staged or queued delete batches to commit on close/quit.
    pub(super) fn take_pending_deletes(&mut self) -> Vec<(PathBuf, PathBuf, Vec<i64>)> {
        self.undo_task = None;
        let mut batches = Vec::new();
        let mut kept = VecDeque::new();
        while let Some(op) = self.pending_writes.pop_front() {
            match op {
                WriteOp::Forget {
                    common_dir,
                    db_path,
                    ids,
                } => batches.push((common_dir, db_path, ids)),
                other => kept.push_back(other),
            }
        }
        self.pending_writes = kept;
        if let Some(pending) = self.pending_delete.take() {
            let ids = pending.entries.iter().map(|entry| entry.id).collect();
            batches.push((pending.repo, pending.db_path, ids));
        }
        batches
    }
}

impl SheprdWindow {
    /// Awaited by `cx.on_app_quit`: commits any staged or queued Memory
    /// deletions on the background executor before the process exits.
    pub(crate) fn flush_memory_on_quit(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let batches = self.memory.take_pending_deletes();
        if batches.is_empty() {
            return Task::ready(());
        }
        cx.background_executor().spawn(async move {
            for (common_dir, db_path, ids) in batches {
                let _ = io::forget_entries(common_dir, &db_path, &ids);
            }
        })
    }

    /// Called by `cx.on_release`: commits any staged or queued Memory
    /// deletions on the background executor and registers the task with app
    /// quit so closing the last window still awaits SQLite completion.
    pub(crate) fn flush_memory_on_release(&mut self, cx: &mut App) {
        let batches = self.memory.take_pending_deletes();
        if batches.is_empty() {
            return;
        }
        let task = cx.background_executor().spawn(async move {
            for (common_dir, db_path, ids) in batches {
                let _ = io::forget_entries(common_dir, &db_path, &ids);
            }
        });
        register_quit_flush(task, cx);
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
            return;
        };
        enum Completion {
            Save {
                expected_creating: bool,
                expected_selected: Option<EntryRef>,
                saved_draft: Draft,
            },
            Pin,
            Forget,
        }
        let (completion, work) = match op {
            WriteOp::Save {
                common_dir,
                db_path,
                target_id,
                draft,
                expected_creating,
                expected_selected,
            } => {
                let saved_draft = draft.clone();
                let work = cx.background_executor().spawn(async move {
                    match target_id {
                        Some(id) => io::update_entry(common_dir, &db_path, id, &draft),
                        None => io::create_entry(common_dir, &db_path, &draft),
                    }
                });
                (
                    Completion::Save {
                        expected_creating,
                        expected_selected,
                        saved_draft,
                    },
                    work,
                )
            }
            WriteOp::Pin {
                common_dir,
                db_path,
                id,
                pinned,
            } => (
                Completion::Pin,
                cx.background_executor()
                    .spawn(async move { io::set_pin(common_dir, &db_path, id, pinned) }),
            ),
            WriteOp::Forget {
                common_dir,
                db_path,
                ids,
            } => (
                Completion::Forget,
                cx.background_executor()
                    .spawn(async move { io::forget_entries(common_dir, &db_path, &ids) }),
            ),
        };

        self.memory.write_task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.memory.write_task = None;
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
                            expected_selected,
                            saved_draft,
                        },
                        Ok(snapshot),
                    ) => {
                        this.update_repo_snapshot(&snapshot);
                        let editor_unchanged = this.memory.page.as_ref().is_some_and(|page| {
                            page.creating == expected_creating
                                && page.selected == expected_selected
                                && page.draft.as_ref() == Some(&saved_draft)
                        });
                        if editor_unchanged && let Some(id) = snapshot.saved_id {
                            this.select_memory_entry(
                                EntryRef {
                                    repo: snapshot.common_dir,
                                    id,
                                },
                                cx,
                            );
                        } else {
                            this.reconcile_memory_selection(cx);
                        }
                    }
                    (Completion::Pin | Completion::Forget, Ok(snapshot)) => {
                        this.update_repo_snapshot(&snapshot);
                        this.reconcile_memory_selection(cx);
                    }
                    (Completion::Forget, Err(error)) => {
                        if let Some(page) = &mut this.memory.page {
                            page.error =
                                Some(fl!("memory-error-delete", error = error.to_string()));
                        }
                    }
                    (Completion::Save { .. } | Completion::Pin, Err(error)) => {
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
}
