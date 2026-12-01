//! The model a dispatched agent starts with when the dialog's Model field is
//! left empty: the one last picked for that agent in a chat on this
//! computer. A dispatched agent runs its own command line, which knows
//! nothing of chats, so without it the agent would start with whatever its
//! own configuration names, a model that may not even work, while the one
//! the person uses every day sits in the chat's picker.

use super::{Dialog, OrchestratorView};
use crate::{orchestrator::actions::valid_model, teleport::AgentKind};
use gpui::{Context, Window};
use sheprd_chat_protocol::{Agent, picks};
use std::path::Path;

/// Agents whose chat names a model by the id their command line takes as
/// `--model`. Another agent's chat ids may mean nothing to its command.
const SAME_IDS: [AgentKind; 4] = [
    AgentKind::Claude,
    AgentKind::Codex,
    AgentKind::Opencode,
    AgentKind::Pi,
];

/// Each agent's model last picked in a chat, by agent.
pub(in crate::orchestrator::view) type Picks = Vec<(AgentKind, String)>;

/// The models last picked in `dir`; reads files, so off the UI thread.
fn read(dir: &Path) -> Picks {
    SAME_IDS
        .iter()
        .filter_map(|&kind| {
            let agent: Agent = kind.name().parse().ok()?;
            let model = picks::picked_model(dir, agent).filter(|model| valid_model(model))?;
            Some((kind, model))
        })
        .collect()
}

impl Dialog {
    /// The model an empty Model field starts the chosen agent with. Picks
    /// are this computer's, so none applies to an agent started elsewhere.
    pub(super) fn picked_model(&self, here: bool) -> Option<&str> {
        let kind = self.kind.filter(|_| here && self.host.is_none())?;
        self.picks
            .as_deref()?
            .iter()
            .find(|(picked, _)| *picked == kind)
            .map(|(_, model)| model.as_str())
    }

    /// Whether submitting now would miss a pick still being read: the
    /// Model field is empty and the agent would start on this computer.
    pub(super) fn awaits_picks(&self, here: bool, model: &str) -> bool {
        self.picks.is_none() && here && self.host.is_none() && model.is_empty()
    }
}

impl OrchestratorView {
    /// Whether the dialog's own host is this computer.
    pub(super) fn dispatches_here(&self) -> bool {
        !self
            .target()
            .is_some_and(sheprd_client::ConnectTarget::is_remote)
    }

    /// Reads the models last picked in chats for the open dialog, then
    /// submits it when Dispatch was pressed while they were being read.
    pub(super) fn load_picks(&self, window: &mut Window, cx: &mut Context<Self>) {
        let dir = picks::dir();
        let reading = cx
            .background_executor()
            .spawn(async move { dir.map(|dir| read(&dir)).unwrap_or_default() });
        cx.spawn_in(window, async move |this, cx| {
            let picks = reading.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(dialog) = &mut this.dialog else {
                    return;
                };
                dialog.picks = Some(picks);
                if std::mem::take(&mut dialog.submit_on_picks) {
                    this.submit_dispatch(window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn write(dir: &Path, agent: &str, model: &str) {
        let offered = r#"{"options":[{"category":"model","id":"model","name":"Model","kind":{"type":"select","current":"x","choices":[]}}]}"#; // i18n: data
        std::fs::write(dir.join(format!("{agent}.json")), offered).unwrap();
        let value = format!(r#"{{"type":"choice","id":"{model}"}}"#); // i18n: data
        let picked =
            format!(r#"{{"agent":"{agent}","options":[{{"id":"model","value":{value}}}]}}"#); // i18n: data
        std::fs::write(dir.join(format!("{agent}.picked.json")), picked).unwrap();
    }

    #[test]
    fn only_models_an_agent_command_line_takes_are_read() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "pi", "github-copilot/claude-opus-5.5");
        // A name the dialog would refuse is not passed either.
        write(dir.path(), "claude", "opus[1m]");
        // Copilot's chat ids are not known to match its command's.
        write(dir.path(), "copilot", "gpt-5.5");
        assert_eq!(
            read(dir.path()),
            vec![(AgentKind::Pi, "github-copilot/claude-opus-5.5".to_owned())]
        );
    }
}
