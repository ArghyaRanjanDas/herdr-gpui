use super::*;

#[test]
fn worktree_dialog_commands_keep_global_targeting_and_reject_extra_arguments() {
    for (verb, expected) in [
        ("list", control::WorktreeCommand::List),
        ("groups", control::WorktreeCommand::Groups),
        ("open", control::WorktreeCommand::Open),
        ("delete", control::WorktreeCommand::Delete),
    ] {
        let options = LaunchOptions::parse(["worktree", verb, "--json", "--window", "7"]).unwrap();
        let LaunchMode::Control(invocation) = options.mode else {
            panic!("control command")
        };
        assert_eq!(
            invocation.command,
            control::ControlCommand::Worktree(expected)
        );
        assert!(invocation.json);
        assert_eq!(invocation.window, Some(7));
        assert!(LaunchOptions::parse(["worktree", verb, "extra"]).is_err());
    }
    let options = LaunchOptions::parse(["worktree", "create", "feature/remote"]).unwrap();
    let LaunchMode::Control(invocation) = options.mode else {
        panic!("control command")
    };
    assert_eq!(
        invocation.command,
        control::ControlCommand::Worktree(control::WorktreeCommand::Create {
            backend: None,
            branch: Some("feature/remote".into())
        })
    );
}

#[test]
fn create_accepts_the_four_worktree_backends() {
    use sheprd_backend::WorktreeBackend as Backend;
    for (name, backend) in [
        ("herdr", Backend::HERDR),
        ("herdr-core", Backend::CORE),
        ("tmux", Backend::TMUX),
        ("t3code", Backend::T3),
    ] {
        let options =
            LaunchOptions::parse(["worktree", "create", "--backend", name, "feature/test"])
                .unwrap();
        let LaunchMode::Control(invocation) = options.mode else {
            panic!("control command")
        };
        assert_eq!(
            invocation.command,
            control::ControlCommand::Worktree(control::WorktreeCommand::Create {
                branch: Some("feature/test".into()),
                backend: Some(backend)
            })
        );
    }
    assert!(LaunchOptions::parse(["worktree", "create", "--backend", "unknown"]).is_err());
}
