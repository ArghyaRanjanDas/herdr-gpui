//! GUI-only overrides leave daemon and ACP roots unchanged.

use super::{Config, Error, Result, config_root};
use std::path::PathBuf;

pub(crate) const GUI_CONFIG_PATH: &str = "HERDR_GPUI_CONFIG_PATH";
pub(crate) const GUI_STATE_DIR: &str = "HERDR_GPUI_STATE_DIR";

/// GUI-only paths must never fall back to the installed app after a typo.
pub(crate) fn gui_path_override(
    name: &'static str,
    value: Option<std::ffi::OsString>,
) -> Result<Option<PathBuf>> {
    value
        .map(PathBuf::from)
        .map(|path| {
            if path.is_absolute() {
                Ok(path)
            } else {
                Err(Error::GuiPathOverride(name).into())
            }
        })
        .transpose()
}

impl Config {
    /// This app's config file: `HERDR_GPUI_CONFIG_PATH` when set, else the
    /// one beside Herdr's own config.
    pub fn path() -> Result<PathBuf> {
        gui_config_path(std::env::var_os(GUI_CONFIG_PATH), config_root)
    }
}

pub(super) fn gui_config_path(
    value: Option<std::ffi::OsString>,
    root: impl FnOnce() -> Result<PathBuf>,
) -> Result<PathBuf> {
    match gui_path_override(GUI_CONFIG_PATH, value)? {
        Some(path) => Ok(path),
        None => Ok(root()?.join("herdr/config-gpui.toml")),
    }
}
