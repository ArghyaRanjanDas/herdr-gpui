use super::*;

fn directory(vars: &[(&str, &str)]) -> Option<PathBuf> {
    state_dir_with(|name| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).into())
    })
}

#[core::prelude::v1::test]
fn explicit_state_home_wins() {
    assert_eq!(
        directory(&[
            ("XDG_STATE_HOME", "state"),
            ("LOCALAPPDATA", "local"),
            ("USERPROFILE", "profile"),
            ("HOME", "home"),
        ]),
        Some(PathBuf::from("state").join("herdr").join("gpui"))
    );
}

#[core::prelude::v1::test]
fn empty_variables_are_ignored_and_missing_roots_disable_storage() {
    assert_eq!(directory(&[]), None);
    assert_eq!(directory(&[("XDG_STATE_HOME", ""), ("HOME", "")]), None);
    assert_eq!(
        directory(&[("XDG_STATE_HOME", ""), ("HOME", "home")]),
        Some(PathBuf::from("home").join(".local/state/herdr/gpui"))
    );
}

#[cfg(windows)]
#[core::prelude::v1::test]
fn windows_existing_home_state_keeps_its_location() {
    assert_eq!(
        directory(&[
            ("XDG_STATE_HOME", ""),
            ("HOME", "home"),
            ("LOCALAPPDATA", "local"),
            ("USERPROFILE", "profile"),
        ]),
        Some(PathBuf::from("home").join(".local/state/herdr/gpui"))
    );
}

#[cfg(windows)]
#[core::prelude::v1::test]
fn windows_logs_and_preferences_work_without_xdg_or_home() {
    assert_eq!(
        directory(&[
            ("HOME", ""),
            ("LOCALAPPDATA", "local"),
            ("USERPROFILE", "profile")
        ]),
        Some(PathBuf::from("local").join("herdr/gpui"))
    );
    assert_eq!(
        directory(&[("LOCALAPPDATA", ""), ("USERPROFILE", "profile")]),
        Some(PathBuf::from("profile").join("AppData/Local/herdr/gpui"))
    );
}

#[core::prelude::v1::test]
fn gui_state_override_is_exact_without_an_extra_herdr_suffix() {
    let private = std::env::temp_dir().join("herdr-preview-state");
    let shared = std::env::temp_dir().join("herdr-shared-state");
    let selected = state_dir_with(|name| match name {
        "HERDR_GPUI_STATE_DIR" => Some(private.clone().into_os_string()),
        "XDG_STATE_HOME" => Some(shared.clone().into_os_string()),
        _ => None,
    });
    assert_eq!(selected, Some(private));
}

#[core::prelude::v1::test]
fn invalid_gui_state_override_disables_storage_instead_of_falling_back() {
    for invalid in ["", ".", "relative/state"] {
        assert_eq!(
            directory(&[
                ("HERDR_GPUI_STATE_DIR", invalid),
                ("XDG_STATE_HOME", "installed-state"),
                ("HOME", "home"),
            ]),
            None
        );
    }
}
