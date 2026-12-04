//! `chat`: the native views of `herdr-acp` chats over their panes.
use super::{Args, CliError, Switch, unknown};
use sheprd_control_protocol::protocol::chat::HistoryAction;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatCommand {
    /// The window's chat panes and how each shows.
    Status,
    History {
        action: HistoryAction,
        pane: Option<String>,
    },
    /// Open a tab running a chat with `agent`.
    New {
        agent: sheprd_chat_protocol::Agent,
        /// The pane whose workspace and folder it starts in, else the caller's.
        pane: Option<String>,
    },
    /// Move a pane's terminal agent into a chat there.
    Convert {
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// The person's text shortcuts, which every chat's composer offers.
    Shortcuts,
    /// Show the chat view over a pane (`On`), or its terminal (`Off`).
    View {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
}

pub(super) fn chat(args: &mut Args) -> Result<ChatCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(ChatCommand::Status);
    };
    let switch = match verb.to_str() {
        Some("status" | "list") => return Ok(ChatCommand::Status),
        Some("shortcuts") => return Ok(ChatCommand::Shortcuts),
        Some("history") => {
            let pane = args.text_option("--pane")?;
            let mut action = HistoryAction::Status;
            for (flag, selected) in [
                ("--older", HistoryAction::Older),
                ("--newer", HistoryAction::Newer),
                ("--latest", HistoryAction::Latest),
            ] {
                if args.flag(flag) {
                    if action != HistoryAction::Status {
                        return Err(CliError::InvalidValue("--older|--newer|--latest"));
                    }
                    action = selected;
                }
            }
            return Ok(ChatCommand::History { action, pane });
        }
        Some("new") => {
            let pane = args.text_option("--pane")?;
            let agent = args
                .required_text("an agent, such as claude")?
                .parse()
                .map_err(|_| CliError::InvalidValue("AGENT"))?;
            return Ok(ChatCommand::New { agent, pane });
        }
        Some("convert") => {
            return Ok(ChatCommand::Convert {
                pane: args.text_option("--pane")?,
            });
        }
        Some("show") => Switch::On,
        Some("hide") => Switch::Off,
        Some("toggle") => Switch::Toggle,
        _ => return Err(unknown("chat", verb)),
    };
    Ok(ChatCommand::View {
        switch,
        pane: args.text_option("--pane")?,
    })
}
