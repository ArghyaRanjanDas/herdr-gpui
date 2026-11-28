//! The desktop's browser tabs in each workspace a phone lists, and where a
//! phone asks this daemon for the pages it serves them.

use super::model::Home;
use crate::control::browser_tabs::{BrowserTab, BrowserTabs, TabPage};
use serde::{Deserialize, Serialize};

/// A browser tab, as a phone lists and opens it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Browser {
    /// The desktop's tab id.
    pub(crate) tab: String,
    pub(crate) title: String,
    pub(crate) kind: BrowserKind,
    /// A web page's address, as the desktop shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) url: Option<String>,
    /// For a page this daemon serves, a local file or one on this
    /// computer's loopback: the path and query to ask for first, under
    /// `/api/v2/browser/{tab}/page`. Absent for a page anyone can open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) start: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BrowserKind {
    File,
    Web,
}

impl Home {
    /// Lists each of `tabs` in its workspace, when Sheprd sent them for
    /// the layout of `boot`.
    pub(crate) fn list_browsers(&mut self, tabs: &BrowserTabs, boot: &str) {
        if tabs.boot_id != boot {
            return;
        }
        for workspace in &mut self.workspaces {
            workspace.browsers = tabs
                .tabs
                .iter()
                .filter(|tab| tab.workspace_id == workspace.id)
                .map(Browser::of)
                .collect();
        }
    }
}

impl Browser {
    fn of(tab: &BrowserTab) -> Self {
        let (kind, url, start, fallback) = match &tab.page {
            TabPage::File { entry, .. } => {
                let name = entry.rsplit('/').next().unwrap_or(entry).to_owned();
                (BrowserKind::File, None, Some(file_start(entry)), name)
            }
            page @ TabPage::Web { url } => {
                let parsed = url::Url::parse(url).ok();
                let start =
                    page.loopback_port()
                        .and(parsed.as_ref())
                        .map(|url| match url.query() {
                            Some(query) => format!("{}?{query}", url.path()),
                            None => url.path().to_owned(),
                        });
                let host = parsed
                    .as_ref()
                    .and_then(url::Url::host_str)
                    .unwrap_or_default()
                    .to_owned();
                (BrowserKind::Web, Some(url.clone()), start, host)
            }
        };
        let title = if tab.title.trim().is_empty() {
            fallback
        } else {
            tab.title.clone()
        };
        Self {
            tab: tab.id.to_string(),
            title,
            kind,
            url,
            start,
        }
    }
}

/// `/entry`, each name percent-encoded.
fn file_start(entry: &str) -> String {
    const SEGMENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    entry
        .split('/')
        .map(|part| format!("/{}", percent_encoding::utf8_percent_encode(part, SEGMENT)))
        .collect()
}
