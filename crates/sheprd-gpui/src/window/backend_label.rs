//! Backend identity follows the displayed pane and the workspace being inspected.
use crate::{
    SheprdWindow,
    browser::{Location, Shown, Slot, Store, scope},
    i18n::fl,
};
use gpui::{prelude::*, *};
use sheprd_backend::{TerminalBackend, TerminalId};
use sheprd_chat_protocol::ChatService;
use sheprd_session::Keeper;

fn terminal_label(backend: TerminalBackend) -> String {
    match backend {
        TerminalBackend::Herdr => fl!("settings-tabs-backend-herdr"),
        TerminalBackend::Core => fl!("settings-tabs-backend-core"),
        TerminalBackend::Tmux => fl!("settings-tabs-backend-tmux"),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WorkspaceBackend {
    Single(TerminalBackend),
    Mixed,
}

impl WorkspaceBackend {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Single(backend) => backend.name(),
            Self::Mixed => "mixed",
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::Single(backend) => terminal_label(backend),
            Self::Mixed => fl!("worktree-popover-mixed"),
        }
    }
}

fn owners<'a>(mut terminals: impl Iterator<Item = &'a TerminalId>) -> Option<WorkspaceBackend> {
    let first = TerminalBackend::owner(terminals.next()?);
    Some(if terminals.any(|id| TerminalBackend::owner(id) != first) {
        WorkspaceBackend::Mixed
    } else {
        WorkspaceBackend::Single(first)
    })
}

impl SheprdWindow {
    pub(crate) fn workspace_backend(
        &self,
        index: usize,
        keeper: Keeper,
        id: &str,
        cx: &App,
    ) -> Option<WorkspaceBackend> {
        if keeper == Keeper::Herdr1 {
            return Some(WorkspaceBackend::Single(TerminalBackend::Herdr));
        }
        let scope = scope(&self.endpoints[index]);
        let store = cx.try_global::<Store>()?;
        let saved = store
            .in_workspace(&scope, id)
            .filter_map(|tab| match &tab.location {
                Some(Location::CoreTerminal { panes, observe, .. }) => {
                    let (panes, mirror) = self
                        .core_terminals
                        .tab_layout(tab.id)
                        .unwrap_or((panes, *observe));
                    (!mirror).then(|| panes.terminals())
                }
                _ => None,
            })
            .flatten();
        let fallback = (Some(index) == self.core_host() && id == sheprd_session::DEFAULT_WORKSPACE)
            .then(|| self.core_terminals.fallback_terminal())
            .flatten();
        owners(saved.chain(fallback))
    }

    fn pane_label(&self, backend: TerminalBackend, chat: Option<&str>) -> String {
        let chat = chat
            .filter(|key| self.chats.shown(key))
            .and_then(|key| self.chats.pane(key));
        match chat.and_then(|pane| pane.session.transcript().service) {
            Some(ChatService::T3Code) => "T3 Code".to_owned(), // i18n: product name
            _ => terminal_label(backend),
        }
    }

    /// Keep native chat controls clear without resizing the PTY on pane focus changes.
    pub(crate) fn backend_label_height(&self) -> Pixels {
        px(self.config.ui.size * 0.85 * 1.5 + 8.)
    }

    pub(super) fn with_backend_label(
        &self,
        body: AnyElement,
        shown: &Shown,
        slot: Slot,
        primary: bool,
        cx: &App,
    ) -> AnyElement {
        let label = match shown {
            Shown::Page(id) => {
                let Some(tab) = cx.try_global::<Store>().and_then(|store| store.get(*id)) else {
                    return body;
                };
                let Some(Location::CoreTerminal { panes, active, .. }) = &tab.location else {
                    return body;
                };
                let terminal = self
                    .core_terminals
                    .active_terminal(*id)
                    .or_else(|| active.as_ref().filter(|id| panes.contains(id)))
                    .unwrap_or_else(|| panes.first());
                let chat = self
                    .core_terminals
                    .drives(*id)
                    .then(|| self.core_chat_key(*id, terminal));
                self.pane_label(TerminalBackend::owner(terminal), chat.as_deref())
            }
            Shown::Terminal if primary => {
                if let Some(terminal) = self.core_terminals.fallback_terminal() {
                    self.pane_label(TerminalBackend::owner(terminal), None)
                } else if self.focused_herdr_tab().is_some() {
                    let pane = self
                        .live
                        .snapshot
                        .as_ref()
                        .and_then(|snap| snap.focused_pane_id.as_deref());
                    self.pane_label(TerminalBackend::Herdr, pane)
                } else {
                    return body;
                }
            }
            Shown::Elsewhere(_) | Shown::Terminal => terminal_label(TerminalBackend::Herdr),
            Shown::Empty => return body,
        };
        let size = self.config.ui.size * 0.85;
        // Plain divs without mouse listeners or occlusion let pointer input reach the terminal.
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .child(body)
            .child(
                div()
                    .absolute()
                    .right(px(8.))
                    .bottom(px(4.))
                    .debug_selector(move || slot.selector("tab-backend"))
                    .rounded(px(3.))
                    .px(px(5.))
                    .bg(rgb(self.theme.background).opacity(0.84))
                    .text_size(px(size))
                    .line_height(px(size * 1.5))
                    .text_color(rgb(self.theme.muted))
                    .child(label),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{WorkspaceBackend, owners};
    use sheprd_backend::{TerminalBackend, TerminalId};

    #[test]
    fn workspace_backend_uses_its_actual_terminals() {
        let core = TerminalId::new("t1").unwrap();
        let tmux = TerminalId::new("tmux-00000000-0000-4000-8000-000000000001").unwrap();
        assert_eq!(owners(std::iter::empty()), None);
        assert_eq!(
            owners([&core].into_iter()),
            Some(WorkspaceBackend::Single(TerminalBackend::Core))
        );
        assert_eq!(
            owners([&tmux, &tmux].into_iter()),
            Some(WorkspaceBackend::Single(TerminalBackend::Tmux))
        );
        assert_eq!(
            owners([&tmux, &core].into_iter()),
            Some(WorkspaceBackend::Mixed)
        );
    }
}
