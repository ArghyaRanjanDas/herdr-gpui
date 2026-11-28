//! The Samples view in the Automations section: ready-to-use Luau scripts
//! showing what Sheprd automations can do, with inline script previews and
//! one-click installation into a repository (where the user reviews and
//! approves them before anything runs).

use super::{Action, HostState, Machine};
use crate::{SheprdWindow, config::corners, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_automation::samples::{self, Sample};

#[derive(Clone, Debug, PartialEq, Eq)]
struct RepoTarget {
    machine: Machine,
    host_label: String,
    repo: String,
}

impl SheprdWindow {
    pub(super) fn automations_samples(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let targets = self.sample_repo_targets();
        let selected = self
            .automations
            .sample_repo
            .as_ref()
            .and_then(|(machine, repo)| {
                targets
                    .iter()
                    .find(|target| target.machine == *machine && target.repo == *repo)
            })
            .or_else(|| targets.first())
            .cloned();

        let mut body = div()
            .debug_selector(|| "automations-samples".into())
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("automations-samples-intro")),
            )
            .child(self.sample_target_picker(&targets, selected.as_ref(), cx));

        for (index, sample) in samples::ALL.iter().enumerate() {
            body = body.child(self.sample_card(index, sample, selected.as_ref(), cx));
        }
        body
    }

    fn sample_target_picker(
        &self,
        targets: &[RepoTarget],
        selected: Option<&RepoTarget>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        if targets.is_empty() {
            return div()
                .debug_selector(|| "automations-samples-no-repo".into())
                .px_3()
                .py_2()
                .rounded(px(corners::PANEL))
                .bg(rgb(theme.surface))
                .text_size(small)
                .text_color(rgb(theme.muted))
                .child(fl!("automations-samples-no-repo"));
        }
        let mut chips = div().flex().flex_wrap().items_center().gap_2();
        for (index, target) in targets.iter().enumerate() {
            let active = selected == Some(target);
            let machine = target.machine.clone();
            let repo = target.repo.clone();
            let label = repo_chip_label(&target.host_label, &target.repo, targets.len() > 1);
            chips = chips.child(
                div()
                    .id(SharedString::from(format!(
                        "automations-sample-repo-{index}"
                    )))
                    .debug_selector(move || format!("automations-sample-repo-{index}"))
                    .px(px(10.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .rounded(px(corners::CONTROL))
                    .border_1()
                    .border_color(rgb(if active {
                        theme.primary()
                    } else {
                        theme.active
                    }))
                    .when(active, |el| {
                        el.bg(rgb(theme.active)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .cursor_pointer()
                    .text_size(small)
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.automations.sample_repo = Some((machine.clone(), repo.clone()));
                        cx.notify();
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.automation_title(fl!("automations-samples-repo")))
            .child(chips)
    }

    fn sample_card(
        &self,
        index: usize,
        sample: &'static Sample,
        selected: Option<&RepoTarget>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let expanded = self.automations.sample_expanded == Some(sample.id);
        let installed =
            selected.is_some_and(|target| self.sample_already_installed(target, sample.filename));
        let host = selected.and_then(|target| self.automations.host(&target.machine));
        let action = selected.map(|target| Action::InstallSample {
            id: sample.id.to_owned(),
            repo: target.repo.clone(),
        });

        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(sample.name))
            .child(self.automation_chip(sample.category, theme.subtext()))
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(sample.schedule),
            )
            .child(div().flex_1())
            .child(
                self.automation_button(
                    format!("automations-sample-toggle-{index}"),
                    "icons/terminal.svg",
                    if expanded {
                        fl!("automations-sample-hide-script")
                    } else {
                        fl!("automations-sample-show-script")
                    },
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.automations.sample_expanded == Some(sample.id) {
                        this.automations.sample_expanded = None;
                    } else {
                        this.automations.sample_expanded = Some(sample.id);
                    }
                    cx.notify();
                })),
            );

        if installed {
            header = header.child(
                self.automation_chip(fl!("automations-sample-added"), theme.ink(theme.palette[2]))
                    .debug_selector(move || format!("automations-sample-added-{index}")),
            );
        } else if let (Some(host), Some(action)) = (host, action) {
            header = header.child(self.automation_action_button(
                format!("automations-sample-add-{index}"),
                "icons/plus.svg",
                fl!("automations-sample-add"),
                host,
                action,
                cx,
            ));
        }

        let sample_id = sample.id;
        let mut card = div()
            .debug_selector(move || sample_id.to_owned())
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(corners::PANEL))
            .bg(rgb(theme.surface))
            .child(header)
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(sample.description),
            );

        if expanded {
            card = card.child(
                div()
                    .border_t_1()
                    .border_color(rgb(theme.active))
                    .pt_2()
                    .child(self.automation_plan(sample.source, "automations-sample-source")),
            );
        }
        card
    }

    fn sample_repo_targets(&self) -> Vec<RepoTarget> {
        let mut targets = Vec::<RepoTarget>::new();
        let mut push_unique = |host: &HostState, repo: &str| {
            let trimmed = repo.trim();
            if trimmed.is_empty() {
                return;
            }
            if !targets
                .iter()
                .any(|known| known.machine == host.machine && known.repo == trimmed)
            {
                targets.push(RepoTarget {
                    machine: host.machine.clone(),
                    host_label: host.label.clone(),
                    repo: trimmed.to_owned(),
                });
            }
        };

        for host in &self.automations.hosts {
            let Some(status) = host.status() else {
                continue;
            };
            for repo in &status.repos {
                push_unique(host, repo);
            }
            for script in &status.scripts {
                if let Some(repo) = &script.repo {
                    push_unique(host, repo);
                }
            }
        }

        for (index, endpoint) in self.endpoints.iter().enumerate() {
            let Some(machine) = Machine::of(&endpoint.connection.target) else {
                continue;
            };
            let Some(host) = self
                .automations
                .host(&machine)
                .filter(|host| host.status().is_some())
            else {
                continue;
            };
            let Some(snapshot) = self.endpoint_snapshot(index) else {
                continue;
            };
            for workspace in &snapshot.workspaces {
                if !workspace.new_workspace_cwd.is_empty() {
                    push_unique(host, &workspace.new_workspace_cwd);
                }
            }
        }
        targets
    }

    fn sample_already_installed(&self, target: &RepoTarget, filename: &str) -> bool {
        let Some(status) = self
            .automations
            .host(&target.machine)
            .and_then(HostState::status)
        else {
            return false;
        };
        status.scripts.iter().any(|script| {
            script.repo.as_deref() == Some(target.repo.as_str())
                && std::path::Path::new(&script.path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    == Some(filename)
        })
    }
}

fn repo_chip_label(host_label: &str, repo: &str, include_host: bool) -> String {
    let base = std::path::Path::new(repo)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(repo);
    if include_host {
        format!("{host_label}: {base}")
    } else {
        base.to_owned()
    }
}
