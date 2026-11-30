//! The stdio MCP servers a chat gives its agent: the one reading the chat's
//! own thread ([`crate::thread_mcp`]), and any the program that started the
//! chat named with `--mcp-server`. ACP agents take them in `session/new` and
//! `session/load`; Claude and Codex, reached natively, on their command
//! lines; Pi takes none.

use acp::v1 as wire;
use serde_json::{Map, Value, json};

/// One stdio MCP server, as ACP's `McpServerStdio` names it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Server {
    pub(crate) args: Vec<String>,
    /// Variables added to what the server inherits, in order.
    pub(crate) env: Vec<(String, String)>,
    pub(crate) name: String,
    /// UTF-8, as JSON and TOML carry it.
    pub(crate) program: String,
}

impl Server {
    /// The server for thread `id`, when this program's own path is known
    /// and is UTF-8.
    pub(crate) fn thread(id: sheprd_chat_protocol::thread::ThreadId) -> Option<Self> {
        let program = std::env::current_exe()
            .ok()?
            .into_os_string()
            .into_string()
            .ok()?;
        Some(Self {
            args: crate::thread_mcp::args(id),
            env: Vec::new(),
            name: crate::thread_mcp::NAME.to_owned(),
            program,
        })
    }

    /// `--mcp-server`'s value: one ACP `McpServerStdio` as JSON,
    /// `{"name", "command", "args", "env": [{"name", "value"}]}`.
    pub(crate) fn parse(text: &str) -> Result<Self, crate::cli::Error> {
        let invalid = |why: String| crate::cli::Error::InvalidMcpServer(why);
        let given: wire::McpServerStdio =
            serde_json::from_str(text).map_err(|error| invalid(error.to_string()))?;
        if !name_is_plain(&given.name) {
            return Err(invalid(format!(
                "its name `{}` must be letters, digits, `-` or `_`",
                given.name
            )));
        }
        if given.name == crate::thread_mcp::NAME {
            return Err(invalid(format!("`{}` is the chat's own", given.name)));
        }
        let program = given
            .command
            .into_os_string()
            .into_string()
            .map_err(|_| invalid("its command must be UTF-8".to_owned()))?;
        if program.is_empty() {
            return Err(invalid("its command is empty".to_owned()));
        }
        Ok(Self {
            args: given.args,
            env: last_wins(given.env),
            name: given.name,
            program,
        })
    }

    /// The server as an ACP session request lists it.
    pub(crate) fn acp(&self) -> wire::McpServer {
        wire::McpServer::Stdio(
            wire::McpServerStdio::new(&self.name, &self.program)
                .args(self.args.clone())
                .env(
                    self.env
                        .iter()
                        .map(|(name, value)| wire::EnvVariable::new(name, value))
                        .collect(),
                ),
        )
    }
}

/// `env` with one entry per name, the last given winning as ACP has it,
/// kept where the name first came: Codex's inline table refuses a repeated
/// key, and every harness then sees the same value.
fn last_wins(env: Vec<wire::EnvVariable>) -> Vec<(String, String)> {
    let mut kept: Vec<(String, String)> = Vec::with_capacity(env.len());
    for variable in env {
        match kept.iter_mut().find(|(name, _)| *name == variable.name) {
            Some((_, value)) => *value = variable.value,
            None => kept.push((variable.name, variable.value)),
        }
    }
    kept
}

/// A name Codex's `-c mcp_servers.NAME.…` keys and Claude's tool names
/// both take as written.
fn name_is_plain(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// `claude --mcp-config`'s value: `servers` as JSON.
pub(crate) fn claude_config(servers: &[Server]) -> String {
    let servers: Map<String, Value> = servers
        .iter()
        .map(|server| {
            let mut entry = json!({
                "type": "stdio",
                "command": server.program,
                "args": server.args,
            });
            if !server.env.is_empty() {
                entry["env"] = server
                    .env
                    .iter()
                    .map(|(name, value)| (name.clone(), Value::from(value.as_str())))
                    .collect::<Map<_, _>>()
                    .into();
            }
            (server.name.clone(), entry)
        })
        .collect();
    json!({"mcpServers": servers}).to_string()
}

/// `codex -c` overrides that add `servers`. JSON strings and arrays of
/// strings are TOML values as written; `env` is an inline table of them.
pub(crate) fn codex_overrides(servers: &[Server]) -> Vec<String> {
    let mut overrides = Vec::new();
    for server in servers {
        let name = &server.name;
        let program = Value::from(server.program.clone());
        let args = Value::from(server.args.clone());
        overrides.extend([
            "-c".to_owned(),
            format!("mcp_servers.{name}.command={program}"),
            "-c".to_owned(),
            format!("mcp_servers.{name}.args={args}"),
        ]);
        if !server.env.is_empty() {
            let table = server
                .env
                .iter()
                .map(|(key, value)| {
                    format!(
                        "{} = {}",
                        Value::from(key.as_str()),
                        Value::from(value.as_str())
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            overrides.extend([
                "-c".to_owned(),
                format!("mcp_servers.{name}.env={{{table}}}"),
            ]);
        }
    }
    overrides
}

/// How an agent gets the chat's MCP servers.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) enum Given {
    /// It does not: its harness takes no MCP servers, or the chat has none.
    #[default]
    Not,
    /// On its own command line, as a natively reached agent takes them;
    /// `reads` when they include the server reading the chat's thread.
    Launched { reads: bool },
    /// In `session/new` and `session/load`, as every ACP agent takes them.
    InSession(Vec<Server>),
}

impl Given {
    /// Whether the agent can read its thread.
    pub(crate) fn reads(&self) -> bool {
        match self {
            Self::Not => false,
            Self::Launched { reads } => *reads,
            Self::InSession(servers) => servers
                .iter()
                .any(|server| server.name == crate::thread_mcp::NAME),
        }
    }

    /// The servers an ACP session request lists.
    pub(crate) fn in_session(&self) -> Vec<wire::McpServer> {
        match self {
            Self::InSession(servers) => servers.iter().map(Server::acp).collect(),
            Self::Not | Self::Launched { .. } => Vec::new(),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
