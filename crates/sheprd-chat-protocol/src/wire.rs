//! Messages between the chat program and an attached client.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    Agent, Attachment, Change, MAX_ATTACHMENTS, OptionValue, Origin, PermissionId, Transcript,
};

/// The attach protocol version; a client and program must agree exactly.
pub const VERSION: u32 = 1;

/// Additions to [`VERSION`] a client declares it reads in its greeting:
/// 1 is `Change::Activity`, 2 is `Change::Harnesses`, 3 is
/// `Change::PullRequest`, 4 is `Change::Brief`, 5 is threads:
/// `Change::Thread`, `Transcript::thread`, and `EntryKind::Handoff`, 6 is
/// guests: `Permission::guest`, `EntryKind::User::guest`, and
/// `Queued::guest`. A program sends a client of an earlier revision only
/// what that client can decode; it names a guest's words in their text.
pub const REVISION: u32 = 6;

/// The longest prompt a client may send, in bytes.
pub const MAX_PROMPT_SIZE: usize = 256 * 1024;

/// A position in one run's change stream.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct Cursor {
    /// Changes whenever the program starts or reloads its session.
    pub epoch: Uuid,
    /// The number of changes applied since the epoch began.
    pub seq: u64,
}

impl Cursor {
    /// The start of a new epoch: a history no earlier cursor belongs to, so
    /// every client replaces what it holds rather than merging into it.
    pub fn new_epoch() -> Self {
        Self {
            epoch: Uuid::new_v4(),
            seq: 0,
        }
    }
}

/// A client's identity for one command, kept across reconnects so a resend is
/// recognised.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CommandId(pub Uuid);

impl CommandId {
    pub fn random() -> Self {
        Self(Uuid::new_v4())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    /// Sheprd.
    Gui,
    /// A command-line client, such as a script.
    Cli,
    /// The remote control daemon, on behalf of paired phones.
    Remote,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum ClientMessage {
    /// The first message on a connection.
    Hello {
        client: ClientKind,
        /// The [`REVISION`] this client reads; 0 from clients that predate
        /// revisions.
        #[serde(default)]
        revision: u32,
        /// The last cursor this client applied, to resume without a snapshot.
        #[serde(default)]
        since: Option<Cursor>,
        version: u32,
    },
    Command {
        command: Command,
        id: CommandId,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "command")]
pub enum Command {
    /// Reads a bounded page of an observed native log without sending agent input.
    ReadHistory {
        page: crate::HistoryRequest,
    },
    /// Sends a prompt now, or queues it behind the running turn.
    Prompt {
        text: String,
        /// Files sent with it, at most [`MAX_ATTACHMENTS`].
        #[serde(default)]
        attachments: Vec<Attachment>,
        /// Where it was typed; none from clients that predate origins.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<Origin>,
    },
    /// Relays a guest's prompt: someone other than the person, named by
    /// the tool that relays it. It waits as a permission request until the
    /// person allows or denies it, and its `Ack` comes only then: none, or
    /// [`Rejection::Denied`]. A connection that sends one may from then on
    /// send only these; any other command is refused with
    /// [`Rejection::GuestOnly`]. Programs before guests refuse it with
    /// [`Rejection::Unsupported`]. See `docs/chat-guests.md`.
    GuestPrompt {
        text: String,
        guest: crate::Guest,
    },
    /// Ends the running turn and declines its pending permission requests.
    /// Queued prompts stay, held until sent now or withdrawn.
    Cancel,
    Answer {
        option: String,
        permission: PermissionId,
    },
    /// Answers a permission request that carries a [`Question`](crate::Question):
    /// option labels, or the person's own words, one unless it takes several.
    AnswerQuestion {
        answers: Vec<String>,
        permission: PermissionId,
    },
    SetMode {
        id: String,
    },
    /// Changes a setting, such as the model or the thinking level.
    SetOption {
        id: String,
        value: OptionValue,
    },
    /// Withdraws a queued prompt before it is sent.
    Unqueue {
        id: CommandId,
    },
    /// Sends a queued prompt ahead of the others: into the running turn when
    /// the agent steers, else in place of it, as the turn is stopped.
    SendNow {
        id: CommandId,
    },
    /// Answers permission requests with their allow option from now on,
    /// including those waiting, or goes back to asking.
    SetAutoAccept {
        on: bool,
    },
    /// Ends one running sub-agent or background shell the agent marked
    /// stoppable, leaving the turn and everything else running.
    StopActivity {
        call_id: String,
    },
    /// Runs another agent in the chat, in place of the one it runs, while
    /// the transcript's `harnesses` offers it.
    SetAgent {
        agent: Agent,
    },
    /// Lists a pull request the agent worked on, by its GitHub address, as
    /// `sheprd chat pr add` asks for one changed without `gh`.
    AddPullRequest {
        url: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum ServerMessage {
    /// The first message on a connection.
    Welcome {
        agent: String,
        /// The Herdr pane the program runs in, when it runs in one.
        #[serde(default)]
        pane: Option<String>,
        version: u32,
    },
    /// The whole transcript as of `cursor`; replaces whatever the client had.
    Snapshot {
        cursor: Cursor,
        transcript: Box<Transcript>,
    },
    /// One change, which brings the client to `cursor`.
    Change { change: Change, cursor: Cursor },
    /// The outcome of one command.
    Ack {
        id: CommandId,
        #[serde(default)]
        rejected: Option<Rejection>,
    },
    /// The program closes the connection after this message.
    Bye { reason: ByeReason },
}

/// Why a command did nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    #[error("the prompt is empty")]
    EmptyPrompt,
    #[error("the prompt is longer than the program accepts")]
    PromptTooLong,
    #[error("the agent cannot take prompts")]
    NotReady,
    #[error("no turn is running")]
    NotWorking,
    #[error("that permission request was already answered")]
    UnknownPermission,
    #[error("that is not one of the request's options")]
    UnknownOption,
    #[error("the answer is empty, too long, or has more choices than the question takes")]
    InvalidAnswer,
    #[error("the agent has no such mode")]
    UnknownMode,
    #[error("the agent has no such setting, or it does not take that value")]
    UnknownSetting,
    #[error("that prompt is no longer queued")]
    UnknownQueued,
    #[error("the program could not deliver the command to the agent")]
    AgentUnavailable,
    #[error("a prompt takes at most {MAX_ATTACHMENTS} files")]
    TooManyAttachments,
    #[error("too many prompts are waiting; wait for the turn to end")]
    QueueFull,
    #[error("an attached file does not exist or cannot be read")]
    UnknownFile,
    #[error("that work has already ended or cannot be stopped")]
    UnknownActivity,
    /// The chat cannot switch agents now: its agent is in a turn, or, from
    /// a program before agents could change mid-conversation, a prompt
    /// already reached it.
    #[error("the chat's agent cannot change while it is working")]
    AgentFixed,
    #[error("that agent is not installed where the chat runs")]
    AgentMissing,
    #[error(
        "that is not a GitHub pull request address, such as https://github.com/OWNER/REPO/pull/7"
    )]
    InvalidPullRequest,
    #[error("the chat already lists {} pull requests", crate::MAX_PULL_REQUESTS)]
    TooManyPullRequests,
    /// The person declined the guest's prompt.
    #[error("the person declined the guest's prompt")]
    Denied,
    /// A connection that relays guest prompts sends nothing else.
    #[error("a connection that relays guest prompts can send only guest prompts")]
    GuestOnly,
    #[error("the guest's name or tool is empty, too long, or holds control characters or quotes")]
    InvalidGuest,
    /// A guest's prompt holds characters that do not show as themselves.
    #[error("the guest's prompt holds control, invisible, or direction-changing characters")]
    HiddenText,
    /// A command this program's version does not know, from a newer client.
    #[error("this chat program is older than Sheprd; start a new chat to use that")]
    Unsupported,
    #[serde(other)]
    #[error("the program refused the command")]
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "reason")]
pub enum ByeReason {
    /// The client speaks another protocol version.
    Version { supported: u32 },
    /// The program is exiting.
    Exiting,
    /// The first message was not `Hello`.
    Handshake,
}
