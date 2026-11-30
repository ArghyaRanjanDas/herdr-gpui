//! Column 3 of the Memory browser: always-open editor for the selected or new
//! entry, live safety/size validation, and the Agent index preview tab.
// i18n: migrated

use super::{
    Page,
    io::now_unix,
    model::{Draft, DraftError, EditorTab, INDEX_BUDGET, RepoMemory, ScopeChoice},
    view::{Layout, kind_color, kind_label},
};
use crate::{SheprdWindow, config::corners, fonts::StyledFont, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_memory::{Entry, KINDS, MAX_DETAILS, MAX_NAME, MAX_TEXT};

impl SheprdWindow {
    pub(super) fn render_memory_editor(
        &self,
        page: &Page,
        layout: Layout,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let selected = (!page.creating)
            .then(|| {
                page.selected
                    .as_ref()
                    .and_then(|sel| self.memory.find_entry(sel))
            })
            .flatten();
        let preview_repo = self.memory_preview_repo(page, selected);

        let entry_tab_label = if page.creating {
            fl!("memory-tab-new")
        } else if let Some((_, entry)) = selected {
            fl!("memory-tab-entry", id = entry.id)
        } else if let Some(sel) = &page.selected {
            fl!("memory-tab-entry", id = sel.id)
        } else {
            fl!("memory-title")
        };

        let hover = theme.active;
        let header = div()
            .debug_selector(|| "memory-editor-tabs".into())
            .flex_none()
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .gap_1()
            .border_b_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.sidebar_background()))
            .when(layout == Layout::Compact, |bar| {
                bar.child(
                    div()
                        .id("memory-compact-back")
                        .debug_selector(|| "memory-compact-back".into())
                        .px(px(8.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .gap_1()
                        .rounded(px(corners::SMALL))
                        .text_size(px(self.config.ui.size - 1.))
                        .text_color(rgb(theme.subtext()))
                        .cursor_pointer()
                        .hover(move |style| style.bg(rgb(hover)))
                        .child(
                            svg()
                                .path("icons/arrow-left.svg")
                                .size(px(12.))
                                .text_color(rgb(theme.subtext())),
                        )
                        .child(fl!("memory-back"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(page) = &mut this.memory.page {
                                page.compact_editor = false;
                                cx.notify();
                            }
                        })),
                )
            })
            .child(self.memory_tab_button(
                "memory-tab-entry",
                entry_tab_label,
                page.tab == EditorTab::Entry,
                EditorTab::Entry,
                cx,
            ))
            .child(self.memory_tab_button(
                "memory-tab-index",
                fl!("memory-tab-index"),
                page.tab == EditorTab::Index,
                EditorTab::Index,
                cx,
            ))
            .child(div().flex_1())
            .when(page.tab == EditorTab::Entry, |bar| {
                bar.when_some(selected, |bar, (_, entry)| {
                    bar.child(
                        div()
                            .text_size(px(self.config.ui.size - 1.))
                            .text_color(rgb(theme.muted))
                            .child(fl!("memory-entry-uses", count = entry.uses)),
                    )
                })
            });

        let panel = div()
            .debug_selector(|| "memory-editor".into())
            .flex()
            .flex_col()
            .when(layout == Layout::Wide, |el| {
                el.w(px(390.)).min_w(px(290.)).flex_shrink(1.)
            })
            .when(layout == Layout::Medium, |el| {
                el.flex_1().min_w(px(260.)).max_w(px(360.))
            })
            .when(layout == Layout::Compact, |el| el.flex_1().min_w_0())
            .h_full()
            .min_h_0()
            .bg(rgb(theme.background))
            .child(header);

        match page.tab {
            EditorTab::Index => panel.child(self.render_memory_index_preview(preview_repo)),
            EditorTab::Entry => match &page.draft {
                Some(draft) => self.render_memory_form(panel, page, draft, selected, cx),
                None => panel.child(
                    div()
                        .p_5()
                        .text_color(rgb(theme.muted))
                        .child(fl!("memory-empty-select")),
                ),
            },
        }
    }

    fn memory_preview_repo<'a>(
        &'a self,
        page: &Page,
        selected: Option<(&'a RepoMemory, &'a Entry)>,
    ) -> Option<&'a RepoMemory> {
        page.nav
            .repo()
            .and_then(|dir| self.memory.repo(dir))
            .or_else(|| selected.map(|(repo, _)| repo))
            .or_else(|| self.memory.repos.first())
    }

    fn memory_tab_button(
        &self,
        id: &'static str,
        label: String,
        active: bool,
        tab: EditorTab,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let small = px(self.config.ui.size - 1.);
        div()
            .id(id)
            .debug_selector(move || id.into())
            .px(px(10.))
            .h(px(24.))
            .flex()
            .items_center()
            .rounded(px(corners::SMALL))
            .text_size(small)
            .cursor_pointer()
            .when(active, |el| {
                el.bg(rgb(theme.background))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme.foreground))
            })
            .when(!active, |el| el.text_color(rgb(theme.subtext())))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(page) = &mut this.memory.page {
                    page.tab = tab;
                    cx.notify();
                }
            }))
    }

    fn render_memory_form(
        &self,
        panel: Div,
        page: &Page,
        draft: &Draft,
        selected: Option<(&RepoMemory, &Entry)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = px(self.config.ui.size - 1.);
        let validation = draft.validate();
        let has_typed =
            !draft.text.is_empty() || !draft.details.is_empty() || !draft.name.is_empty();
        let dirty =
            page.is_locally_dirty() || selected.is_some_and(|(_, entry)| draft.differs_from(entry));
        let can_save = !page.saving && dirty && validation.is_ok();
        let repo_label = self
            .memory
            .repo(&draft.repo)
            .map(|repo| repo.label.clone())
            .unwrap_or_default();

        let kinds = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(KINDS.iter().map(|&kind| {
                let active = draft.kind == kind;
                let hue = kind_color(theme, kind);
                let hover = theme.active;
                div()
                    .id(SharedString::from(format!(
                        "memory-draft-kind-{}",
                        kind.as_str()
                    )))
                    .px(px(8.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .border_1()
                    .text_size(px(self.config.ui.size - 1.5))
                    .cursor_pointer()
                    .when(active, |el| {
                        el.bg(rgba((hue << 8) | 0x26))
                            .border_color(rgb(hue))
                            .text_color(rgb(hue))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |el| {
                        el.border_color(rgb(theme.active))
                            .text_color(rgb(theme.subtext()))
                            .hover(move |style| style.bg(rgb(hover)))
                    })
                    .child(kind_label(kind))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(page) = &mut this.memory.page
                            && let Some(draft) = &mut page.draft
                        {
                            draft.kind = kind;
                            page.error = None;
                            cx.notify();
                        }
                    }))
            }));

        let scope_toggle = div()
            .p(px(2.))
            .flex()
            .gap(px(2.))
            .rounded(px(corners::CONTROL))
            .bg(rgb(theme.active))
            .child(self.memory_scope_button(
                "memory-scope-repo",
                fl!("memory-scope-repo"),
                draft.scope == ScopeChoice::Repository,
                ScopeChoice::Repository,
                cx,
            ))
            .child(self.memory_scope_button(
                "memory-scope-branch",
                fl!("memory-scope-branch"),
                draft.scope == ScopeChoice::Branch,
                ScopeChoice::Branch,
                cx,
            ));

        let text_bytes = draft.text.trim().len();
        let name_bytes = draft.name.trim().len();
        let details_kb = draft.details.trim().len().div_ceil(1024);

        let pin_row = div()
            .id("memory-draft-pin")
            .debug_selector(|| "memory-draft-pin".into())
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .text_size(small)
            .child(
                div()
                    .size(px(15.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(corners::SMALL))
                    .border_1()
                    .border_color(rgb(if draft.pinned {
                        theme.primary()
                    } else {
                        theme.muted
                    }))
                    .when(draft.pinned, |box_el| box_el.bg(rgb(theme.primary())))
                    .when(draft.pinned, |box_el| {
                        box_el.child(
                            svg()
                                .path("icons/check.svg")
                                .size(px(10.))
                                .text_color(rgb(theme.text_on(theme.primary()))),
                        )
                    }),
            )
            .child(div().flex_1().min_w_0().child(fl!("memory-field-pinned")))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(page) = &mut this.memory.page
                    && let Some(draft) = &mut page.draft
                {
                    draft.pinned = !draft.pinned;
                    page.error = None;
                    cx.notify();
                }
            }));

        let validation_banner = page.error.clone().or_else(|| {
            if !has_typed {
                return None;
            }
            match &validation {
                Ok(()) => None,
                Err(DraftError::BranchEmpty) => Some(fl!("memory-error-branch-empty")),
                Err(DraftError::Memory(message)) => Some(message.clone()),
            }
        });

        let mut body = div()
            .id("memory-editor-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&page.editor_scroll)
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(small)
                    .child(
                        div()
                            .text_color(rgb(theme.subtext()))
                            .child(fl!("memory-field-repository")),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(repo_label)),
            )
            .child(self.memory_field(fl!("memory-field-kind"), None, kinds))
            .child(self.memory_field(fl!("memory-field-scope"), None, scope_toggle))
            .when(draft.scope == ScopeChoice::Branch, |form| {
                form.child(self.memory_field(
                    fl!("memory-field-branch"),
                    None,
                    page.branch_input.clone(),
                ))
            })
            .child(self.memory_field(
                fl!("memory-field-name"),
                Some((
                    fl!("memory-bytes-counter", used = name_bytes, max = MAX_NAME),
                    name_bytes > MAX_NAME,
                )),
                page.name_input.clone(),
            ))
            .child(self.memory_field(
                fl!("memory-field-text"),
                Some((
                    fl!("memory-bytes-counter", used = text_bytes, max = MAX_TEXT),
                    text_bytes > MAX_TEXT,
                )),
                self.memory_multiline_frame(page.text_input.clone(), 66.),
            ))
            .child(self.memory_field(
                fl!("memory-field-details"),
                Some((
                    fl!(
                        "memory-kb-counter",
                        used = details_kb,
                        max = MAX_DETAILS / 1024
                    ),
                    draft.details.trim().len() > MAX_DETAILS,
                )),
                self.memory_multiline_frame(page.details_input.clone(), 92.),
            ))
            .child(pin_row);

        if let Some(error) = validation_banner {
            let bad = theme.ink(theme.palette[1]);
            body = body.child(
                div()
                    .debug_selector(|| "memory-validation-error".into())
                    .px(px(10.))
                    .py_2()
                    .rounded(px(corners::CONTROL))
                    .border_1()
                    .border_color(rgba((bad << 8) | 0x80))
                    .bg(rgba((bad << 8) | 0x1c))
                    .text_size(small)
                    .text_color(rgb(bad))
                    .child(error),
            );
        }

        if let Some((_, entry)) = selected {
            let now = now_unix();
            let used = crate::ago::text(crate::ago::since(entry.used, now));
            let updated = crate::ago::text(crate::ago::since(entry.updated, now));
            let created = crate::ago::text(crate::ago::since(entry.created, now));
            body = body.child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(theme.active))
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .text_size(px(self.config.ui.size - 1.5))
                    .text_color(rgb(theme.muted))
                    .child(fl!("memory-entry-id", id = entry.id))
                    .child("·")
                    .child(fl!("memory-entry-created", ago = created))
                    .child("·")
                    .child(fl!("memory-entry-updated", ago = updated))
                    .child("·")
                    .child(fl!("memory-entry-used", ago = used)),
            );
        }

        let footer = self.render_memory_footer(page, selected, dirty, can_save, cx);
        panel.child(body).child(footer)
    }

    fn render_memory_footer(
        &self,
        page: &Page,
        selected: Option<(&RepoMemory, &Entry)>,
        dirty: bool,
        can_save: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = px(self.config.ui.size - 1.);
        let danger = theme.ink(theme.palette[1]);
        let hover = theme.active;

        let leading = if let Some((repo, entry)) = selected {
            let repo_dir = repo.common_dir.clone();
            let entry_clone = entry.clone();
            div()
                .id("memory-forget-button")
                .debug_selector(|| "memory-forget-button".into())
                .px(px(10.))
                .h(px(26.))
                .flex()
                .items_center()
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgba((danger << 8) | 0x66))
                .text_size(small)
                .text_color(rgb(danger))
                .cursor_pointer()
                .hover(move |style| style.bg(rgba((danger << 8) | 0x20)))
                .child(fl!("memory-forget", id = entry.id))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.stage_memory_delete(
                        repo_dir.clone(),
                        vec![entry_clone.clone()],
                        false,
                        cx,
                    );
                }))
                .into_any_element()
        } else {
            div()
                .id("memory-cancel-button")
                .px(px(10.))
                .h(px(26.))
                .flex()
                .items_center()
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(theme.active))
                .text_size(small)
                .cursor_pointer()
                .hover(move |style| style.bg(rgb(hover)))
                .child(fl!("memory-cancel"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.revert_memory_draft(cx);
                }))
                .into_any_element()
        };

        let save_label = if page.creating {
            fl!("memory-create")
        } else {
            fl!("memory-save")
        };
        let save_button = div()
            .id("memory-save-button")
            .debug_selector(|| "memory-save-button".into())
            .px(px(12.))
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(px(corners::CONTROL))
            .text_size(small)
            .font_weight(FontWeight::SEMIBOLD)
            .bg(rgb(theme.primary()))
            .text_color(rgb(theme.text_on(theme.primary())))
            .when(can_save, |btn| btn.cursor_pointer())
            .when(!can_save, |btn| btn.opacity(0.45))
            .child(save_label)
            .on_click(cx.listener(move |this, _, _, cx| {
                if can_save {
                    this.save_memory_draft(cx);
                }
            }));

        div()
            .flex_none()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.sidebar_background()))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(leading)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(dirty && !page.creating, |row| {
                        row.child(
                            div()
                                .id("memory-revert-button")
                                .px(px(10.))
                                .h(px(26.))
                                .flex()
                                .items_center()
                                .rounded(px(corners::CONTROL))
                                .border_1()
                                .border_color(rgb(theme.active))
                                .text_size(small)
                                .cursor_pointer()
                                .hover(move |style| style.bg(rgb(hover)))
                                .child(fl!("memory-revert"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.revert_memory_draft(cx);
                                })),
                        )
                    })
                    .child(save_button),
            )
    }

    fn render_memory_index_preview(&self, repo: Option<&RepoMemory>) -> AnyElement {
        let theme = &self.theme;
        let small = px(self.config.ui.size - 1.);
        let Some(repo) = repo else {
            return div()
                .p_4()
                .text_size(small)
                .text_color(rgb(theme.muted))
                .child(fl!("memory-empty-repos"))
                .into_any_element();
        };
        let hidden = self.memory.hidden_set();
        let index = repo.preview_index(&hidden);
        let heading = match &repo.active_branch {
            Some(branch) => fl!(
                "memory-index-heading",
                repo = repo.label.as_str(),
                branch = branch.as_str()
            ),
            None => fl!("memory-index-heading-detached", repo = repo.label.as_str()),
        };
        let text = if index.lines.is_empty() {
            fl!("memory-index-empty")
        } else {
            index.lines.join("\n")
        };
        let chars: usize = index
            .lines
            .iter()
            .map(|line| line.chars().count() + 1)
            .sum();
        div()
            .id("memory-index-scroll")
            .debug_selector(|| "memory-index-preview".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(heading),
            )
            .child(
                div()
                    .p_3()
                    .rounded(px(corners::PANEL))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .bg(rgb(theme.surface))
                    .text_font(&self.config.terminal)
                    .text_size(px((self.config.ui.size - 1.5).max(10.)))
                    .child(text),
            )
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(fl!(
                        "memory-index-budget",
                        shown = index.lines.len(),
                        total = index.total,
                        chars = chars,
                        budget = INDEX_BUDGET
                    )),
            )
            .into_any_element()
    }

    fn memory_scope_button(
        &self,
        id: &'static str,
        label: String,
        active: bool,
        scope: ScopeChoice,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let small = px(self.config.ui.size - 1.);
        div()
            .id(id)
            .flex_1()
            .h(px(22.))
            .px_2()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(corners::SMALL))
            .text_size(small)
            .cursor_pointer()
            .when(active, |el| {
                el.bg(rgb(theme.background))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme.foreground))
            })
            .when(!active, |el| el.text_color(rgb(theme.subtext())))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(page) = &mut this.memory.page
                    && let Some(draft) = &mut page.draft
                {
                    draft.scope = scope;
                    page.error = None;
                    cx.notify();
                }
            }))
    }

    fn memory_field(
        &self,
        label: String,
        counter: Option<(String, bool)>,
        control: impl IntoElement,
    ) -> Div {
        let theme = &self.theme;
        let small = px(self.config.ui.size - 1.);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(small)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme.subtext()))
                            .child(label),
                    )
                    .when_some(counter, |row, (text, over)| {
                        row.child(
                            div()
                                .text_color(rgb(if over {
                                    theme.ink(theme.palette[1])
                                } else {
                                    theme.muted
                                }))
                                .child(text),
                        )
                    }),
            )
            .child(control)
    }

    fn memory_multiline_frame(
        &self,
        input: Entity<crate::multiline_input::MultilineInput>,
        min_h: f32,
    ) -> Div {
        let theme = &self.theme;
        div()
            .min_h(px(min_h))
            .px_2()
            .py(px(6.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .child(input)
    }
}
