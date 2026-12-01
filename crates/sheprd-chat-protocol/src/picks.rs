//! Where `sheprd-acp` keeps what each built-in agent offered when it last
//! opened a session on this host, and the model and thinking the person
//! last picked for it in any chat here. The chat program writes both; a
//! client reads the picks too, so an agent it starts outside a chat, such
//! as one the orchestrator dispatches, runs with the model chosen in chats
//! rather than whatever the agent's own configuration names.
//!
//! A file that is missing, too large, or no longer decodes is not known.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use crate::{Agent, ConfigOption, OptionCategory, OptionValue, Settings};

/// The most a file may hold; a long model list with descriptions fits.
pub const MAX_FILE: u64 = 256 * 1024;

/// Where the files live: `settings` beside the chats' restore records.
pub fn dir() -> Option<PathBuf> {
    let restore = crate::restore::restore_dir()?;
    Some(restore.parent()?.join("settings"))
}

/// The file with what `agent` offered when it last opened a session.
pub fn offered_path(dir: &Path, agent: Agent) -> PathBuf {
    dir.join(format!("{}.json", agent.name()))
}

/// The file with the person's last picks for `agent`.
pub fn picked_path(dir: &Path, agent: Agent) -> PathBuf {
    dir.join(format!("{}.picked.json", agent.name()))
}

/// The value `path` holds, or `None` when it is missing, too large, or no
/// longer decodes.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_FILE {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

/// The model and thinking the person last picked for `agent`, in any chat
/// on this host.
pub fn picked(dir: &Path, agent: Agent) -> Option<Settings> {
    read_json::<Settings>(&picked_path(dir, agent))
        .filter(|settings| settings.is_for(agent) && !settings.options.is_empty())
}

/// The options `agent` offered, read only for their categories.
#[derive(Deserialize)]
struct Offered {
    #[serde(default)]
    options: Vec<ConfigOption>,
}

/// The model last picked for `agent` in a chat on this host, by the id the
/// agent gave it: the setting among the picks that `agent` offered as its
/// model. `None` when nothing was picked, the agent's own default was, or
/// the agent's offer is not known, as a pick's id alone does not say what
/// it sets.
pub fn picked_model(dir: &Path, agent: Agent) -> Option<String> {
    let offered = read_json::<Offered>(&offered_path(dir, agent))?;
    let model = offered
        .options
        .iter()
        .find(|option| option.category == OptionCategory::Model)?;
    picked(dir, agent)?
        .options
        .into_iter()
        .find(|setting| setting.id == model.id)
        .and_then(|setting| match setting.value {
            OptionValue::Choice { id } if id != "default" => Some(id),
            _ => None,
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
