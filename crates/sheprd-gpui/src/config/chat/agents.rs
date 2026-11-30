//! `[chat] agents`: which installed agents the app offers for chats. Left
//! out, every agent found on the host is offered; a list offers only those
//! it names, so a person who uses one agent sees only that one in the
//! launchers, the composer's agent menu, and the new worktree dialog.
//!
//! ```toml
//! [chat]
//! agents = ["pi"]
//! ```
//!
//! The list only narrows what is offered: a chat started by name, as
//! `sheprd chat new codex` does, still starts.

use serde::Deserialize;
use sheprd_chat_protocol::Agent;

/// The agents chats are offered with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChatAgents {
    /// Every agent found on the host.
    #[default]
    All,
    /// Only these, in [`Agent::ALL`] order and never empty.
    Only(Vec<Agent>),
}

impl ChatAgents {
    /// The allowlist naming `agents`; every agent named is the same as none.
    pub fn only(agents: &[Agent]) -> Self {
        let picked: Vec<Agent> = Agent::ALL
            .iter()
            .copied()
            .filter(|agent| agents.contains(agent))
            .collect();
        if picked.is_empty() || picked.len() == Agent::ALL.len() {
            Self::All
        } else {
            Self::Only(picked)
        }
    }

    pub fn allows(&self, agent: Agent) -> bool {
        match self {
            Self::All => true,
            Self::Only(agents) => agents.contains(&agent),
        }
    }

    /// `agents` without those the list leaves out, in their order.
    pub fn filter(&self, agents: &[Agent]) -> Vec<Agent> {
        agents
            .iter()
            .copied()
            .filter(|&agent| self.allows(agent))
            .collect()
    }

    /// The list with `agent` offered or not. The last agent offered stays,
    /// as a list of none would offer no chat at all.
    pub fn toggled(&self, agent: Agent) -> Self {
        let mut agents = match self {
            Self::All => Agent::ALL.to_vec(),
            Self::Only(agents) => agents.clone(),
        };
        if agents.contains(&agent) {
            if agents.len() == 1 {
                return self.clone();
            }
            agents.retain(|known| *known != agent);
        } else {
            agents.push(agent);
        }
        Self::only(&agents)
    }

    /// The config value: `None` removes the key, so every agent shows.
    pub(crate) fn value(&self) -> Option<toml_edit::Value> {
        match self {
            Self::All => None,
            Self::Only(agents) => Some(
                agents
                    .iter()
                    .map(|agent| agent.name())
                    .collect::<toml_edit::Array>()
                    .into(),
            ),
        }
    }
}

impl<'de> Deserialize<'de> for ChatAgents {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let names = Vec::<String>::deserialize(deserializer)?;
        let mut agents = Vec::with_capacity(names.len());
        for name in names {
            let agent = name.parse::<Agent>().map_err(|_| {
                let known: Vec<&str> = Agent::ALL.iter().map(|agent| agent.name()).collect();
                serde::de::Error::custom(format!(
                    "unknown agent `{name}`, expected one of {}",
                    known.join(", ")
                ))
            })?;
            agents.push(agent);
        }
        Ok(Self::only(&agents))
    }
}
