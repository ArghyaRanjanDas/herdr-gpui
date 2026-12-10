#![allow(clippy::unwrap_used)]

use super::*;
use crate::config::gui_paths::gui_config_path;

#[core::prelude::v1::test]
fn gui_config_override_uses_its_own_managed_and_local_files() {
    let path = env::temp_dir().join("herdr-preview/config-gpui.toml");
    let selected = gui_config_path(Some(path.clone().into_os_string()), || {
        panic!("GUI override must not resolve the daemon's config root")
    })
    .unwrap();
    assert_eq!(selected, path);
    assert_eq!(
        selected.with_extension("local.toml"),
        path.parent().unwrap().join("config-gpui.local.toml")
    );
}

#[core::prelude::v1::test]
fn unset_gui_config_override_preserves_the_existing_root() {
    let root = env::temp_dir().join("herdr-user-config");
    assert_eq!(
        gui_config_path(None, || Ok(root.clone())).unwrap(),
        root.join("herdr/config-gpui.toml")
    );
}

#[core::prelude::v1::test]
fn invalid_gui_paths_never_use_the_installed_apps_files() {
    for name in [GUI_CONFIG_PATH, GUI_STATE_DIR] {
        for value in ["", "relative/path", "."] {
            assert!(
                matches!(gui_path_override(name, Some(value.into())), Err(crate::Error::Settings(Error::GuiPathOverride(variable))) if variable == name)
            );
        }
        assert_eq!(gui_path_override(name, None).unwrap(), None);
    }
    assert!(gui_config_path(Some("".into()), || panic!("must not fall back")).is_err());
}

#[core::prelude::v1::test]
fn gui_overrides_leave_daemon_config_and_acp_endpoints_unchanged() {
    let shared = env::temp_dir().join("herdr-shared");
    let private = env::temp_dir().join("herdr-preview");
    let variable = |name: &str| match name {
        "XDG_CONFIG_HOME" | "XDG_STATE_HOME" => Some(shared.clone().into_os_string()),
        GUI_CONFIG_PATH | GUI_STATE_DIR => Some(private.clone().into_os_string()),
        _ => None,
    };
    assert_eq!(
        daemon_config_path(variable),
        shared.join("herdr/config.toml")
    );
    assert_eq!(
        sheprd_chat_protocol::endpoint_dir_with(variable),
        Some(shared.join("herdr/acp"))
    );
}
