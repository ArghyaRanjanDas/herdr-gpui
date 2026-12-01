//! Resolve sidebar tokens, omitting missing values and empty rows.

use super::{
    agents::{agent_names, agent_place, state_label_in, status_key, status_text},
    segment_budgets,
};
use crate::config::{AgentLayout, AgentToken, Rows, SpaceLayout, SpaceToken, TokenStyle};
use gpui::SharedString;
use sheprd_client::protocol::{AgentStatus, ClientShellAgent, ClientShellSnapshot};
use std::collections::HashMap;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ResolvedToken {
    pub(super) kind: TokenKind,
    pub(super) style: TokenStyle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TokenKind {
    StateIcon,
    Text(SharedString, TextRole),
    GitStatus { ahead: usize, behind: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TextRole {
    Status,
    Workspace,
    Agent,
    Secondary,
    Muted,
}

impl TokenKind {
    pub(super) fn text(&self) -> Option<&SharedString> {
        match self {
            Self::Text(text, _) => Some(text),
            _ => None,
        }
    }
}

impl ResolvedToken {
    #[cfg(test)]
    pub(super) fn unstyled(kind: TokenKind) -> Self {
        Self {
            kind,
            style: TokenStyle::default(),
        }
    }
}

fn token_values(tokens: &[(String, String)]) -> HashMap<&str, &str> {
    tokens
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

fn shared_text<'a>(strings: &mut HashMap<&'a str, SharedString>, text: &'a str) -> SharedString {
    strings
        .entry(text)
        .or_insert_with(|| SharedString::from(text))
        .clone()
}

/// Resolves each configured token. Rules on the status token match `state`,
/// the English status, so a rule keeps working in every language.
fn resolve_rows<T>(
    rows: &Rows<T>,
    state: &str,
    mut value: impl FnMut(&T) -> Option<TokenKind>,
) -> Vec<Vec<ResolvedToken>> {
    rows.iter()
        .filter_map(|row| {
            let resolved: Vec<_> = row
                .iter()
                .filter_map(|configured| {
                    let kind = value(&configured.token)?;
                    let style = match &kind {
                        TokenKind::Text(_, TextRole::Status) => configured.style_for(state)?,
                        TokenKind::Text(text, _) => configured.style_for(text)?,
                        _ => configured.style,
                    };
                    Some(ResolvedToken { kind, style })
                })
                .collect();
            (!resolved.is_empty()).then_some(resolved)
        })
        .collect()
}

/// What an agent's configured rows can show, whichever Herdr runs it.
struct AgentContext<'a> {
    identity: Option<&'a str>,
    name: Option<&'a str>,
    workspace: &'a str,
    tab: Option<&'a str>,
    pane: Option<&'a str>,
    status: AgentStatus,
    /// Its integration's own words for its statuses.
    state_labels: &'a [(String, String)],
    terminal_title: Option<&'a str>,
    terminal_title_stripped: Option<&'a str>,
    /// Values plugins reported for it, by `$name`.
    tokens: HashMap<&'a str, &'a str>,
}

/// The rows for one agent. `machine` is the host label when more than one
/// endpoint is shown. An agent whose workspace has gone has no rows.
pub(super) fn agent_rows(
    layout: &AgentLayout,
    agent: &ClientShellAgent,
    snapshot: &ClientShellSnapshot,
    machine: Option<&str>,
) -> Option<Vec<Vec<ResolvedToken>>> {
    let (workspace, tab) = agent_place(agent, snapshot)?;
    let pane = agent
        .title
        .as_deref()
        .and_then(sheprd_client::text::caption)
        .or_else(|| {
            snapshot
                .panes
                .iter()
                .find(|pane| pane.pane_id == agent.pane_id)
                .and_then(|pane| pane.label.as_deref())
        });
    let context = AgentContext {
        identity: agent.agent.as_deref(),
        name: agent_names(agent).into_iter().flatten().next(),
        workspace,
        tab,
        pane,
        status: agent.agent_status,
        state_labels: &agent.state_labels,
        terminal_title: agent.terminal_title.as_deref(),
        terminal_title_stripped: agent.terminal_title_stripped.as_deref(),
        tokens: token_values(&agent.tokens),
    };
    Some(resolve_agent(layout, &context, machine))
}

/// The rows for one Herdr 2 agent: its terminal's title stands for the
/// terminal title tokens, and the labels plugins set on its terminal for
/// the custom ones.
pub(super) fn core_agent_rows(
    layout: &AgentLayout,
    agent: &super::CoreAgent<'_>,
    machine: Option<&str>,
) -> Vec<Vec<ResolvedToken>> {
    let (workspace, tab) = agent.place().unwrap_or(("", None));
    let title = agent
        .info
        .and_then(|info| info.title.as_deref())
        .and_then(sheprd_client::text::caption);
    let context = AgentContext {
        identity: agent.agent.identity.as_deref(),
        name: Some(agent.agent.name.as_str()),
        workspace,
        tab,
        pane: title,
        status: agent.agent.status,
        state_labels: &[],
        terminal_title: title,
        terminal_title_stripped: title,
        tokens: agent.plugin_values().collect(),
    };
    resolve_agent(layout, &context, machine)
}

fn resolve_agent(
    layout: &AgentLayout,
    agent: &AgentContext<'_>,
    machine: Option<&str>,
) -> Vec<Vec<ResolvedToken>> {
    let status = match agent.status {
        AgentStatus::Unknown => AgentStatus::Idle,
        status => status,
    };
    // An integration may name `unknown` itself: its labels are looked up
    // by the status the agent reports, only the fallback by the mapped one.
    let fallback = status_text(status);
    let state_text = state_label_in(agent.state_labels, agent.status, &fallback);
    let state_rule = state_label_in(agent.state_labels, agent.status, status_key(status));
    let mut strings = HashMap::new();
    let mut text = |value, role| TokenKind::Text(shared_text(&mut strings, value), role);
    let mut rows = resolve_rows(layout.rows_for(agent.identity), &state_rule, |token| {
        Some(match token {
            AgentToken::StateIcon => TokenKind::StateIcon,
            AgentToken::StateText => text(&state_text, TextRole::Status),
            AgentToken::Machine => text(machine?, TextRole::Secondary),
            AgentToken::Workspace => text(agent.workspace, TextRole::Workspace),
            AgentToken::Tab => text(agent.tab?, TextRole::Secondary),
            AgentToken::Pane => text(agent.pane?, TextRole::Secondary),
            AgentToken::Agent => text(agent.name?, TextRole::Agent),
            AgentToken::TerminalTitle => text(agent.terminal_title?, TextRole::Muted),
            AgentToken::TerminalTitleStripped => {
                text(agent.terminal_title_stripped?, TextRole::Muted)
            }
            AgentToken::Custom(name) => text(agent.tokens.get(name.as_str())?, TextRole::Muted),
        })
    });
    if rows.is_empty() {
        rows.push(vec![ResolvedToken {
            kind: TokenKind::StateIcon,
            style: TokenStyle::default(),
        }]);
    }
    rows
}

pub(super) struct SpaceContext<'a> {
    pub(super) label: &'a str,
    pub(super) branch: Option<&'a str>,
    pub(super) status: AgentStatus,
    pub(super) closed: bool,
    pub(super) ahead_behind: Option<(usize, usize)>,
    pub(super) tokens: &'a [(String, String)],
    pub(super) indented: bool,
}

pub(super) fn space_rows(
    layout: &SpaceLayout,
    context: SpaceContext<'_>,
) -> Vec<Vec<ResolvedToken>> {
    let state = if context.closed {
        crate::i18n::fl!("sidebar-status-closed")
    } else {
        status_text(context.status)
    };
    let rule_state = if context.closed {
        "closed"
    } else {
        status_key(context.status)
    };
    let mut strings = HashMap::new();
    let mut text = |value, role| TokenKind::Text(shared_text(&mut strings, value), role);
    let tokens = token_values(context.tokens);
    let mut rows = resolve_rows(&layout.rows, rule_state, |token| {
        Some(match token {
            SpaceToken::StateIcon => TokenKind::StateIcon,
            SpaceToken::StateText => text(&state, TextRole::Status),
            SpaceToken::Workspace => text(context.label, TextRole::Workspace),
            SpaceToken::Branch | SpaceToken::GitStatus if context.indented => return None,
            SpaceToken::Branch => text(context.branch?, TextRole::Secondary),
            SpaceToken::GitStatus => {
                let (ahead, behind) = context.ahead_behind.filter(|(a, b)| *a > 0 || *b > 0)?;
                TokenKind::GitStatus { ahead, behind }
            }
            SpaceToken::Custom(name) => text(tokens.get(name.as_str())?, TextRole::Muted),
        })
    });
    if rows.is_empty() {
        rows.push(Vec::new());
    }
    rows
}

/// Upstream joins tokens with a middle dot, except after the state icon and
/// before the git counters, which sit a single space apart.
pub(super) fn separator(previous: &ResolvedToken, current: &ResolvedToken) -> &'static str {
    if matches!(previous.kind, TokenKind::StateIcon)
        || matches!(current.kind, TokenKind::GitStatus { .. })
    {
        " "
    } else {
        " \u{b7} "
    }
}

/// Glyph budget for each token of a row that must fit `available` glyphs,
/// or `None` for a token dropped entirely. Fixed-width tokens (the icon and
/// the git counters) always stay. When even one glyph per text token does not
/// fit, text tokens are dropped from the left until the rest fit, then the
/// survivors grow a glyph at a time in turn, as upstream shares a line.
pub(super) fn budgets(
    row: &[ResolvedToken],
    fixed_width: impl Fn(&TokenKind) -> usize,
    available: usize,
) -> Vec<Option<usize>> {
    let fixed: Vec<usize> = row.iter().map(|token| fixed_width(&token.kind)).collect();
    let flexible: Vec<usize> = row
        .iter()
        .map(|token| token.kind.text().map_or(0, |text| text.width()))
        .collect();
    let minimum = |active: &[bool]| -> usize {
        (0..row.len())
            .filter(|index| active[*index])
            .fold((0, None), |(total, previous), index| {
                let gap =
                    previous.map_or(0, |prev| separator(&row[prev], &row[index]).chars().count());
                (
                    total + fixed[index] + usize::from(flexible[index] > 0) + gap,
                    Some(index),
                )
            })
            .0
    };
    let mut active = vec![true; row.len()];
    if minimum(&active) > available {
        for (index, width) in flexible.iter().enumerate() {
            if *width > 0 {
                active[index] = false;
            }
        }
        for index in (0..row.len()).rev() {
            if flexible[index] == 0 {
                continue;
            }
            active[index] = true;
            if minimum(&active) > available {
                active[index] = false;
            }
        }
    }
    let lengths: Vec<_> = flexible
        .iter()
        .zip(&active)
        .map(|(width, active)| if *active { *width } else { 0 })
        .collect();
    let minimum_text: usize = lengths.iter().map(|width| usize::from(*width > 0)).sum();
    let reserved = minimum(&active).saturating_sub(minimum_text);
    let budgets = segment_budgets(&lengths, available.saturating_sub(reserved));
    (0..row.len())
        .map(|index| active[index].then_some(budgets[index].max(fixed[index])))
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
