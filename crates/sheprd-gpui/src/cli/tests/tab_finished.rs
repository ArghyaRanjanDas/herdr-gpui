use super::*;
use control::{ControlCommand, TabCommand};

fn tab_command(args: &[&str]) -> Result<TabCommand, CliError> {
    LaunchOptions::parse(args.iter().copied()).map(|options| match options.mode {
        LaunchMode::Control(invocation) => match invocation.command {
            ControlCommand::Tab(cmd) => cmd,
            other => panic!("expected tab command, got {other:?}"),
        },
        other => panic!("expected control mode, got {other:?}"),
    })
}

#[test]
fn tab_list_and_close_finished_options_parse() {
    assert_eq!(
        tab_command(&["tab"]).unwrap(),
        TabCommand::List { workspace: false }
    );
    assert_eq!(
        tab_command(&["tab", "list"]).unwrap(),
        TabCommand::List { workspace: false }
    );
    assert_eq!(
        tab_command(&["tab", "list", "--workspace"]).unwrap(),
        TabCommand::List { workspace: true }
    );
    assert_eq!(
        tab_command(&["tab", "--workspace"]).unwrap(),
        TabCommand::List { workspace: true }
    );
    assert_eq!(
        tab_command(&["tab", "--workspace", "list"]).unwrap(),
        TabCommand::List { workspace: true }
    );
    assert_eq!(
        tab_command(&["tab", "close-finished"]).unwrap(),
        TabCommand::CloseFinished {
            ids: None,
            dry_run: false,
        }
    );
    assert_eq!(
        tab_command(&["tab", "close-finished", "--dry-run", "4", "9"]).unwrap(),
        TabCommand::CloseFinished {
            ids: Some(vec![4, 9]),
            dry_run: true,
        }
    );
}

#[test]
fn tab_close_finished_rejects_invalid_ids_and_unknown_flags() {
    for invalid in [
        &["tab", "close-finished", "abc"][..],
        &["tab", "close-finished", "-1"][..],
        &["tab", "close-finished", "--force"][..],
        &["tab", "close-finished", "--yes"][..],
        &["tab", "close-finished", "--host", "box"][..],
        &["tab", "close-finished", "--workspace"][..],
        &["tab", "close", "--workspace", "4"][..],
        &["tab", "focus", "--workspace", "4"][..],
    ] {
        assert!(tab_command(invalid).is_err(), "{invalid:?}");
    }
    let mut too_many = vec!["tab", "close-finished"];
    let ids: Vec<String> = (1..=65).map(|n| n.to_string()).collect();
    for id in &ids {
        too_many.push(id.as_str());
    }
    assert_eq!(tab_command(&too_many), Err(CliError::InvalidValue("ID")));
}
