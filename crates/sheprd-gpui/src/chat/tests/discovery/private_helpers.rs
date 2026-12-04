use super::*;
use std::os::unix::fs::PermissionsExt;

#[test]
fn private_helpers_precede_versioned_and_standard_helpers() {
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("home with spaces");
    let private = home.join(".local/share/herdr-rich/herdr-acp");
    let installed = home
        .join(".local/share/herdr-remote-control/bin")
        .join(crate::APP_VERSION)
        .join("sheprd-acp");
    let standard = home.join(".herdr/bin/sheprd-acp");
    let helpers = [
        (&private, "private"),
        (&installed, "installed"),
        (&standard, "standard"),
    ];
    for (path, label) in helpers {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("#!/bin/sh\nprintf '%s\\n' {label} \"$@\"\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let script = remote_program_script("observe codex test-session 41 73 --pane test-pane");
    for (path, label) in helpers {
        let output = sheprd_client::new_command("/bin/sh")
            .args(["-c", &script])
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/nonexistent")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{label}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("{label}\nobserve\ncodex\ntest-session\n41\n73\n--pane\ntest-pane\n")
        );
        std::fs::remove_file(path).unwrap();
    }
}
