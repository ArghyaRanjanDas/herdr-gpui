//! The workspace menu's side of worktree scripts: running one from the menu,
//! the delete dialog's archive script, and the setup a new checkout runs.
//! The scripts themselves are `crate::worktree_scripts`.

use super::super::{Removal, WorkspaceTarget, danger, state::Deletion};
use crate::{SheprdWindow, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_client::Method;

impl SheprdWindow {
    /// Runs one of the menu workspace's scripts in a new tab of its checkout,
    /// once the daemon has named the checkout and the file is trusted.
    pub(super) fn run_workspace_script(
        &mut self,
        kind: crate::worktree_scripts::ScriptKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .menu
            .target
            .as_ref()
            .is_some_and(|target| target.keeper == sheprd_session::Keeper::App)
        {
            return self.run_kept_workspace_script(kind, window, cx);
        }
        let launch = self.menu.target.as_ref().map(|target| {
            let tree = target.worktree.as_ref();
            crate::worktree_scripts::Launch {
                kind,
                endpoint: self.menu.endpoint_target,
                endpoint_id: self.endpoints[self.selected_endpoint].id.clone(),
                boot: target.boot_id.clone(),
                workspace: target.id.clone(),
                repo: tree.map_or_else(|| target.label.clone(), |tree| tree.label.clone()),
                repo_key: tree.map(|tree| tree.key.clone()).unwrap_or_default(),
                checkout: None,
                force: false,
                requested: true,
            }
        });
        let started = match launch {
            Some(launch) if launch.repo_key.is_empty() => {
                Err(crate::worktree_scripts::Error::NotGit.into())
            }
            Some(_) if !self.menu_target_current() || !self.live.status.is_connected() => {
                Err(crate::Error::StaleConnection)
            }
            Some(launch) => self.start_worktree_script(launch, cx),
            None => Err(crate::Error::StaleWorkspace),
        };
        self.dismiss_menu(window, cx);
        if let Err(error) = started {
            self.show_flash(crate::window::Flash::warning(error.to_string()), cx);
        }
    }

    /// Runs one of a kept workspace's scripts in a new herdr-core tab of it:
    /// its folder is the checkout, so no daemon has to name it.
    fn run_kept_workspace_script(
        &mut self,
        kind: crate::worktree_scripts::ScriptKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = self.menu.target.as_ref().map(|target| target.id.clone());
        let launch = workspace
            .and_then(|workspace| self.kept_script_launch(kind, workspace, self.kept_checkout()));
        let started = match launch {
            Some(launch) => self.start_worktree_script(launch, cx),
            None => Err(crate::worktree_scripts::Error::NotGit.into()),
        };
        self.dismiss_menu(window, cx);
        if let Err(error) = started {
            self.show_flash(crate::window::Flash::warning(error.to_string()), cx);
        }
    }

    /// Queues `worktree.remove` for `workspace` on the selected endpoint and
    /// tracks its answer on the window, as the delete dialog does.
    pub(crate) fn queue_worktree_removal(
        &mut self,
        boot_id: &str,
        workspace: &str,
        force: bool,
        cx: &mut Context<Self>,
    ) -> crate::Result<()> {
        let pending = self.endpoints[self.selected_endpoint]
            .connection
            .request_dialog(
                boot_id,
                Method::WorktreeRemove,
                serde_json::json!({"workspace_id": workspace, "force": force, "trust_repository": false}),
            )?;
        let scope = crate::browser::scope(&self.endpoints[self.selected_endpoint]);
        crate::browser::Store::update(cx, |store| {
            store.mark_closing_herdr_workspaces(&scope, &[workspace.to_owned()])
        });
        self.removal = Some(Removal {
            endpoint: (
                self.selection_epoch,
                self.endpoints[self.selected_endpoint].generation,
            ),
            boot_id: boot_id.to_owned(),
            workspace: workspace.to_owned(),
            pending: Some(pending),
            force,
            started: std::time::Instant::now(),
        });
        Ok(())
    }

    /// What the delete dialog says about the checkout's archive script, if anything.
    pub(super) fn archive_note(
        &self,
        target: &WorkspaceTarget,
        deletion: &Deletion,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        use crate::worktree_scripts::{ArchiveCheck, Grant, Trust};
        let theme = &self.theme;
        let note = |text: String| {
            div()
                .debug_selector(|| "dialog-archive-script".into())
                .text_color(rgb(theme.muted))
                .child(text)
        };
        Some(match &deletion.archive {
            // Every deletion there would say so; asking is where it is reported.
            ArchiveCheck::Unread
            | ArchiveCheck::Failed(crate::Error::WorktreeScripts(
                crate::worktree_scripts::Error::UnsupportedHost,
            )) => {
                return None;
            }
            ArchiveCheck::Reading => note(fl!("workspace-dialog-archive-checking")),
            ArchiveCheck::Failed(error) => note(fl!(
                "workspace-dialog-archive-failed",
                error = error.to_string()
            ))
            .text_color(danger(theme)),
            ArchiveCheck::Read(_) => {
                let config = deletion.archive.script()?;
                let trusted = cx.default_global::<Trust>().trusts(&Grant {
                    endpoint: self.endpoints[self.selected_endpoint].id.clone(),
                    repo_key: target
                        .worktree
                        .as_ref()
                        .map(|tree| tree.key.clone())
                        .unwrap_or_default(),
                    digest: config.digest.clone(),
                });
                note(if trusted {
                    fl!("workspace-dialog-archive-trusted")
                } else {
                    fl!("workspace-dialog-archive-untrusted")
                })
            }
        })
    }

    /// Reads the archive script of the checkout the delete dialog names, once
    /// the daemon has named it, so confirming knows whether one runs first.
    pub(in crate::menu) fn read_archive_script(&mut self, cx: &mut Context<Self>) {
        use crate::worktree_scripts::ArchiveCheck;
        let Some(deletion) = &mut self.menu.deletion else {
            return;
        };
        let (Some(path), ArchiveCheck::Unread) = (&deletion.path, &deletion.archive) else {
            return;
        };
        deletion.archive = ArchiveCheck::Reading;
        let target = self.endpoints[self.selected_endpoint]
            .connection
            .target
            .clone();
        let (checkout, expected) = (path.clone(), path.clone());
        let endpoint = self.menu.endpoint_target;
        // Herdr 1 names the main checkout in the daemon's answer; a kept
        // checkout's is read from Git here, for the archive's
        // `HERDR_ROOT_PATH`.
        let kept = self
            .menu
            .target
            .as_ref()
            .is_some_and(|target| target.keeper == sheprd_session::Keeper::App);
        let read = cx.background_executor().spawn(async move {
            let cancelled = std::sync::atomic::AtomicBool::new(false);
            let resolved = kept
                .then(|| {
                    crate::worktree_scripts::kept_script_checkout(&target, &checkout, &cancelled)
                })
                .transpose()?;
            let path = resolved
                .as_ref()
                .map_or(checkout.as_str(), |checkout| checkout.path.as_str());
            let config = crate::worktree_scripts::read_config(&target, path, &cancelled)?;
            Ok::<_, crate::Error>((config, resolved))
        });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |this, cx| {
                if this.menu.endpoint_target != endpoint || !this.menu_target_current() {
                    return;
                }
                let Some(deletion) = &mut this.menu.deletion else {
                    return;
                };
                if deletion.path.as_deref() == Some(expected.as_str())
                    && matches!(deletion.archive, ArchiveCheck::Reading)
                {
                    deletion.archive = match result {
                        Ok((config, resolved)) => {
                            if let Some(checkout) = resolved {
                                deletion.path = Some(checkout.path);
                                deletion.root = checkout.root;
                            }
                            ArchiveCheck::Read(config)
                        }
                        Err(error) => {
                            // An unreadable kept checkout cannot safely skip
                            // its archive and proceed to deletion.
                            if kept {
                                deletion.path = None;
                            }
                            ArchiveCheck::Failed(error)
                        }
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The setup script a created checkout runs, from the daemon's answer:
    /// it names the checkout and the repository's main checkout.
    pub(super) fn setup_launch(
        &self,
        result: &serde_json::Value,
        workspace: &str,
    ) -> Option<crate::worktree_scripts::Launch> {
        let target = self.menu.target.as_ref()?;
        let tree = &result["workspace"]["worktree"];
        let text = |value: &serde_json::Value| {
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let path = text(&tree["checkout_path"])?;
        let known = target.worktree.as_ref();
        Some(crate::worktree_scripts::Launch {
            kind: crate::worktree_scripts::ScriptKind::Setup,
            endpoint: self.menu.endpoint_target,
            endpoint_id: self.endpoints[self.selected_endpoint].id.clone(),
            boot: target.boot_id.clone(),
            workspace: workspace.to_owned(),
            repo: known
                .map(|tree| tree.label.clone())
                .or_else(|| text(&tree["repo_name"]))
                .unwrap_or_else(|| target.label.clone()),
            repo_key: known
                .map(|tree| tree.key.clone())
                .or_else(|| text(&tree["repo_key"]))?,
            checkout: Some(crate::worktree_scripts::Checkout {
                path,
                root: text(&tree["repo_root"]),
            }),
            force: false,
            requested: false,
        })
    }
}
