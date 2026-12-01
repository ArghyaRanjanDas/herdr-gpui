use super::*;
use control::{ControlCommand, HostCommand, Invocation};

fn parse(args: &[&str]) -> Result<Invocation, CliError> {
    LaunchOptions::parse(args.iter().copied()).map(|options| match options.mode {
        LaunchMode::Control(invocation) => invocation,
        mode => panic!("{args:?} parsed as {mode:?}"),
    })
}

fn command(args: &[&str]) -> ControlCommand {
    parse(args).unwrap().command
}

#[test]
fn host_pause_and_resume_accept_a_tag() {
    assert_eq!(
        command(&["host", "pause", "--tag", "work"]),
        ControlCommand::Host(HostCommand::PauseTag {
            tag: "work".into(),
            paused: true,
        })
    );
    assert_eq!(
        command(&["host", "resume", "--tag", "personal"]),
        ControlCommand::Host(HostCommand::PauseTag {
            tag: "personal".into(),
            paused: false,
        })
    );
    assert_eq!(
        parse(&["host", "pause", "--tag"]).unwrap_err(),
        CliError::MissingValue("--tag")
    );
    assert!(matches!(
        parse(&["host", "pause", "--tag", "work", "studio"]).unwrap_err(),
        CliError::Unexpected { .. }
    ));
}
