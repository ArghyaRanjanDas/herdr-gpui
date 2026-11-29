//! Finding and revealing an Orchestrator item from elsewhere in the window,
//! such as a chat's rail or a workspace/tab origin indicator.

use super::{OrchestratorView, rows::Tab};
use crate::orchestrator::{Item, Provider};
use gpui::{Context, ScrollStrategy};

impl OrchestratorView {
    /// The listed GitHub pull request at `url`, from any repository.
    pub(crate) fn pull_request_at(&self, url: &str) -> Option<&Item> {
        self.listed()
            .flat_map(|(_, items, _)| items)
            .filter(|item| item.github_pull_request().is_some())
            .find(|item| {
                item.url
                    .as_deref()
                    .is_some_and(|known| known.eq_ignore_ascii_case(url))
            })
    }

    /// Any listed item (issue, pull request, or task) at `url`, from any
    /// repository.
    pub(crate) fn item_by_url(&self, url: &str) -> Option<&Item> {
        self.listed().flat_map(|(_, items, _)| items).find(|item| {
            item.url
                .as_deref()
                .is_some_and(|known| known.eq_ignore_ascii_case(url))
        })
    }

    /// Which Orchestrator list shows the item named by `key`.
    pub(crate) fn tab_for_item(&self, key: &str) -> Option<Tab> {
        let item = self.item(key)?;
        Some(
            if item.pull_request.is_some() || item.key.native_id.starts_with("pr/") {
                Tab::PullRequests
            } else if item.key.source.provider == Provider::Beads && self.has_tasks() {
                Tab::Tasks
            } else {
                Tab::Issues
            },
        )
    }

    /// Opens the item named by `key` on `tab` with its row revealed, selected,
    /// and scrolled to, whatever the search and filters would hide; returns
    /// false when the section has no such item.
    pub(crate) fn open_item_in(&mut self, key: &str, tab: Tab, cx: &mut Context<Self>) -> bool {
        let Some(item) = self.item(key) else {
            return false;
        };
        let pull_request = item.github_pull_request().is_some();
        let key = key.to_owned();
        // Before the page opens: another list's tab closes the open page.
        self.show_list(tab, cx);
        // The row is rebuilt before the page opens, so the page reads the
        // checkout the row shows: with two holding it, the one with a run.
        self.revealed = Some(key.clone());
        self.selected = Some(key.clone());
        self.detail = Some(super::Detail {
            key: key.clone(),
            tab: if pull_request {
                super::DetailTab::Conversation
            } else {
                super::DetailTab::Description
            },
        });
        self.refresh_rows();
        self.open_detail(key.clone(), cx);
        self.scroll
            .scroll_to_item(self.line_of(&key), ScrollStrategy::Center);
        cx.notify();
        true
    }

    /// Opens the item named by `key` on its list (Pull requests, Tasks, or
    /// Issues) with its row revealed, selected, and scrolled to, whatever the
    /// search and filters would hide; `None` when the section has no such item.
    pub(crate) fn open_item(&mut self, key: &str, cx: &mut Context<Self>) -> Option<Tab> {
        let tab = self.tab_for_item(key)?;
        self.open_item_in(key, tab, cx).then_some(tab)
    }

    /// Opens the listed pull request at `url` on its conversation, on the
    /// Pull requests list with its row shown, selected, and scrolled to,
    /// whatever the search and filters would hide; false when the section
    /// does not list it.
    pub(crate) fn open_pull_request_at(&mut self, url: &str, cx: &mut Context<Self>) -> bool {
        let Some(key) = self.pull_request_at(url).map(|item| item.key.canonical()) else {
            return false;
        };
        self.open_item(&key, cx).is_some()
    }
}
