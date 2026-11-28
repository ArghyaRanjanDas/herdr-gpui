//! The step catalog: the only things a script can make happen. Each step is
//! declared once below; the table gives the Luau global, the summary
//! `herdr-automate steps` prints, and the typed arguments.

use crate::args::{Site, Text};
use mlua::{Lua, MultiValue, Table, Value};
use serde::Serialize;
use std::{fmt, time::Duration};

mod types;

pub use types::{AgentMode, Dedupe, IssueSort, PrCondition};

/// The `.herdr/worktree.toml` scripts `run` may start; `archive` removes
/// the worktree, so it stays behind the app's own dialog.
const WORKTREE_SCRIPTS: &[&str] = &["setup", "run"];

/// The longest a single step may be given to finish.
pub const MAX_STEP_TIMEOUT: Duration = Duration::from_secs(24 * 3_600);
/// The most agents one fan-out step may prompt or start in a run.
pub const MAX_FANOUT_LIMIT: u64 = 16;
/// The most prompts one multi-turn agent step may chain.
pub const MAX_PROMPTS: usize = 8;
/// The most labels one issue filter may list.
pub const MAX_LABELS: usize = 16;

macro_rules! kinds {
    ($($variant:ident => $name:literal, $usage:literal, $summary:literal;)*) => {
        /// Which step a script called.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum Kind {
            $($variant,)*
        }

        impl Kind {
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// The Luau global that calls this step.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }

            /// How a script calls it.
            pub fn usage(self) -> &'static str {
                match self {
                    $(Self::$variant => $usage,)*
                }
            }

            pub fn summary(self) -> &'static str {
                match self {
                    $(Self::$variant => $summary,)*
                }
            }
        }
    };
}

kinds! {
    // keep-sorted start
    Agent => "agent", "agent { harness = \"claude\", mode = \"chat\", prompt = \"...\", worktree = \"name\", base = \"main\" }", "Start an agent or native chat in a new worktree and send its prompt(s)";
    IssueAgents => "issue_agents", "issue_agents { harness = \"claude\", mode = \"chat\", sort = \"importance\", limit = 3, prompts = { \"...\" } }", "Pull open issues, sort them, and start agent chats in new worktrees";
    Notify => "notify", "notify(\"text\")", "Post a notification on the host, and in Sheprd when it is open";
    PrAgents => "pr_agents", "pr_agents { when = \"ci_failed\", prompt = \"...\", limit = 4 }", "Check open PRs that have an opened agent and prompt matching agents";
    PromptAgent => "prompt_agent", "prompt_agent { target = \"pane\", prompt = \"...\" }", "Send a prompt to an already-opened agent or native chat";
    Pull => "pull", "pull(\"main\")", "Fast-forward a branch in the repository's main checkout; fails if it is dirty or has diverged";
    Run => "run", "run(\"setup\") or run(\"run\")", "Run the setup or run script from .herdr/worktree.toml and keep its output";
    Sh => "sh", "sh(\"command\")", "Run a shell command and keep its output; the plan marks it as an arbitrary command";
    Worktree => "worktree", "worktree { name = \"name\", base = \"main\" }", "Create a worktree";
    // keep-sorted end
}

/// One step a script asked for, with its arguments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "step")]
pub enum Step {
    Agent {
        harness: String,
        #[serde(default, skip_serializing_if = "AgentMode::is_terminal")]
        mode: AgentMode,
        prompt: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        follow_ups: Vec<String>,
        worktree: Option<String>,
        base: Option<String>,
        /// Whether the step waits for the agent to finish.
        wait: bool,
    },
    IssueAgents {
        harness: String,
        mode: AgentMode,
        prompt: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        follow_ups: Vec<String>,
        base: Option<String>,
        sort: IssueSort,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        labels: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exclude_labels: Vec<String>,
        limit: u32,
        once_per: Dedupe,
        wait: bool,
    },
    Notify {
        text: String,
    },
    PrAgents {
        when: PrCondition,
        prompt: String,
        limit: u32,
        idle_only: bool,
        once_per: Dedupe,
        wait: bool,
    },
    PromptAgent {
        target: String,
        prompt: String,
        idle_only: bool,
        wait: bool,
    },
    Pull {
        branch: String,
    },
    Run {
        name: String,
    },
    Sh {
        command: String,
    },
    Worktree {
        name: String,
        base: Option<String>,
    },
}

impl Step {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Agent { .. } => Kind::Agent,
            Self::IssueAgents { .. } => Kind::IssueAgents,
            Self::Notify { .. } => Kind::Notify,
            Self::PrAgents { .. } => Kind::PrAgents,
            Self::PromptAgent { .. } => Kind::PromptAgent,
            Self::Pull { .. } => Kind::Pull,
            Self::Run { .. } => Kind::Run,
            Self::Sh { .. } => Kind::Sh,
            Self::Worktree { .. } => Kind::Worktree,
        }
    }
}

/// A step and how the script wants it run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Call {
    #[serde(flatten)]
    pub step: Step,
    /// When true, a failure stops the run; when false the script gets the
    /// result and decides.
    pub check: bool,
    #[serde(rename = "timeout_seconds", serialize_with = "seconds")]
    pub timeout: Option<Duration>,
}

fn seconds<S: serde::Serializer>(
    timeout: &Option<Duration>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match timeout {
        Some(timeout) => serializer.serialize_some(&timeout.as_secs()),
        None => serializer.serialize_none(),
    }
}

impl Call {
    /// Reads a call to `kind` from the script's arguments.
    pub(crate) fn read(kind: Kind, args: MultiValue) -> mlua::Result<Self> {
        let site = Site {
            function: kind.name(),
        };
        let mut args = args.into_iter();
        let first = args.next().unwrap_or(Value::Nil);
        let second = args.next().unwrap_or(Value::Nil);
        match kind {
            Kind::Agent
            | Kind::IssueAgents
            | Kind::PrAgents
            | Kind::PromptAgent
            | Kind::Worktree => {
                let Value::Table(table) = first else {
                    let expected = match kind {
                        Kind::IssueAgents => "a table, as in issue_agents { ... }",
                        Kind::PrAgents => "a table, as in pr_agents { ... }",
                        Kind::PromptAgent => "a table, as in prompt_agent { ... }",
                        Kind::Worktree => "a table, as in worktree { ... }",
                        _ => "a table, as in agent { ... }",
                    };
                    return Err(site.refuse(crate::Problem::Type {
                        field: "argument",
                        expected,
                    }));
                };
                let (check, timeout) = options(site, &table)?;
                let step = match kind {
                    Kind::Agent => read_agent(site, &table)?,
                    Kind::IssueAgents => read_issue_agents(site, &table)?,
                    Kind::PrAgents => read_pr_agents(site, &table)?,
                    Kind::PromptAgent => read_prompt_agent(site, &table)?,
                    _ => {
                        site.only(&table, &["name", "base", "check", "timeout"])?;
                        Step::Worktree {
                            name: site.required_text(&table, Text::reference("name"))?,
                            base: site.optional_text(&table, Text::reference("base"))?,
                        }
                    }
                };
                Ok(Self {
                    step,
                    check,
                    timeout,
                })
            }
            Kind::Notify | Kind::Pull | Kind::Run | Kind::Sh => {
                let step = match kind {
                    Kind::Notify => Step::Notify {
                        text: site.text(first, Text::body("text", 1_024))?,
                    },
                    Kind::Pull => Step::Pull {
                        branch: site.text(first, Text::reference("branch"))?,
                    },
                    Kind::Run => {
                        let name = site.text(first, Text::name("name"))?;
                        if !WORKTREE_SCRIPTS.contains(&name.as_str()) {
                            return Err(site.refuse(crate::Problem::Range {
                                field: "name",
                                range: "`setup` or `run`, a script from .herdr/worktree.toml",
                            }));
                        }
                        Step::Run { name }
                    }
                    _ => {
                        let command = site.text(first, Text::body("command", 4_096))?;
                        if !crate::tokens::shell_tokens_placeable(&command) {
                            return Err(site.refuse(crate::Problem::Shape {
                                field: "command",
                                rule: "free of comments, heredocs, `$'…'`, `$\"…\"` and `${…}`, with \
                                       every quote closed, when it uses an earlier step's output, \
                                       so the output can be quoted safely",
                            }));
                        }
                        Step::Sh { command }
                    }
                };
                let (check, timeout) = match second {
                    Value::Nil => (true, None),
                    Value::Table(table) => {
                        site.only(&table, &["check", "timeout"])?;
                        options(site, &table)?
                    }
                    _ => {
                        return Err(site.refuse(crate::Problem::Type {
                            field: "options",
                            expected: "a table such as { check = false }",
                        }));
                    }
                };
                Ok(Self {
                    step,
                    check,
                    timeout,
                })
            }
        }
    }
}

fn read_prompts(site: Site, table: &Table) -> mlua::Result<(String, Vec<String>)> {
    let prompt = site.optional_text(table, Text::body("prompt", 64 * 1024))?;
    let prompts = site.optional_text_list(
        table,
        Text::body("prompts", 64 * 1024),
        MAX_PROMPTS,
        "1 to 8 prompts",
    )?;
    let follow_ups = site.optional_text_list(
        table,
        Text::body("follow_ups", 64 * 1024),
        MAX_PROMPTS - 1,
        "1 to 7 follow-up prompts",
    )?;
    match (prompt, prompts, follow_ups) {
        (Some(_), Some(_), _) => Err(site.refuse(crate::Problem::Shape {
            field: "prompts",
            rule: "pass either `prompt` or `prompts`, not both",
        })),
        (None, Some(_), Some(_)) => Err(site.refuse(crate::Problem::Shape {
            field: "follow_ups",
            rule: "use `prompts` alone rather than combining `prompts` and `follow_ups`",
        })),
        (Some(prompt), None, follow_ups) => Ok((prompt, follow_ups.unwrap_or_default())),
        (None, Some(mut list), None) => {
            let first = list.remove(0);
            Ok((first, list))
        }
        (None, None, _) => Err(site.refuse(crate::Problem::Missing("prompt"))),
    }
}

fn read_mode(site: Site, table: &Table, default: AgentMode) -> mlua::Result<AgentMode> {
    match site.optional_text(table, Text::identifier("mode"))? {
        None => Ok(default),
        Some(text) => AgentMode::parse(&text).ok_or_else(|| {
            site.refuse(crate::Problem::Range {
                field: "mode",
                range: "`terminal` or `chat`",
            })
        }),
    }
}

fn read_agent(site: Site, table: &Table) -> mlua::Result<Step> {
    site.only(
        table,
        &[
            "harness",
            "mode",
            "prompt",
            "prompts",
            "follow_ups",
            "worktree",
            "base",
            "wait",
            "check",
            "timeout",
        ],
    )?;
    let (prompt, follow_ups) = read_prompts(site, table)?;
    Ok(Step::Agent {
        harness: site.required_text(table, Text::identifier("harness"))?,
        mode: read_mode(site, table, AgentMode::Terminal)?,
        prompt,
        follow_ups,
        worktree: site.optional_text(table, Text::reference("worktree"))?,
        base: site.optional_text(table, Text::reference("base"))?,
        wait: site.optional_bool(table, "wait")?.unwrap_or(false),
    })
}

fn read_prompt_agent(site: Site, table: &Table) -> mlua::Result<Step> {
    site.only(
        table,
        &["target", "prompt", "idle_only", "wait", "check", "timeout"],
    )?;
    Ok(Step::PromptAgent {
        target: site.required_text(table, Text::name("target"))?,
        prompt: site.required_text(table, Text::body("prompt", 64 * 1024))?,
        idle_only: site.optional_bool(table, "idle_only")?.unwrap_or(true),
        wait: site.optional_bool(table, "wait")?.unwrap_or(false),
    })
}

fn read_pr_agents(site: Site, table: &Table) -> mlua::Result<Step> {
    site.only(
        table,
        &[
            "when",
            "prompt",
            "limit",
            "idle_only",
            "once_per",
            "wait",
            "check",
            "timeout",
        ],
    )?;
    let when_text = site.required_text(table, Text::name("when"))?;
    let when = PrCondition::parse(&when_text).ok_or_else(|| {
        site.refuse(crate::Problem::Range {
            field: "when",
            range: "`greptile_below_5`, `ci_failed`, `changes_requested`, `conflicts`, or `any`",
        })
    })?;
    let limit = site
        .optional_whole(table, "limit", 1, MAX_FANOUT_LIMIT, "1 to 16")?
        .unwrap_or(4) as u32;
    let default_once = match when {
        PrCondition::GreptileBelow5 => Dedupe::Review,
        _ => Dedupe::Commit,
    };
    let once_per = match site.optional_text(table, Text::name("once_per"))? {
        None => default_once,
        Some(text) => Dedupe::parse_pr(&text).ok_or_else(|| {
            site.refuse(crate::Problem::Range {
                field: "once_per",
                range: "`commit`, `review`, or `none`",
            })
        })?,
    };
    Ok(Step::PrAgents {
        when,
        prompt: site.required_text(table, Text::body("prompt", 64 * 1024))?,
        limit,
        idle_only: site.optional_bool(table, "idle_only")?.unwrap_or(true),
        once_per,
        wait: site.optional_bool(table, "wait")?.unwrap_or(false),
    })
}

fn read_issue_agents(site: Site, table: &Table) -> mlua::Result<Step> {
    site.only(
        table,
        &[
            "harness",
            "mode",
            "prompt",
            "prompts",
            "follow_ups",
            "base",
            "sort",
            "labels",
            "exclude_labels",
            "limit",
            "once_per",
            "wait",
            "check",
            "timeout",
        ],
    )?;
    let (prompt, follow_ups) = read_prompts(site, table)?;
    let sort = match site.optional_text(table, Text::name("sort"))? {
        None => IssueSort::Importance,
        Some(text) => IssueSort::parse(&text).ok_or_else(|| {
            site.refuse(crate::Problem::Range {
                field: "sort",
                range: "`importance`, `newest`, `oldest`, or `most_commented`",
            })
        })?,
    };
    let limit = site
        .optional_whole(table, "limit", 1, MAX_FANOUT_LIMIT, "1 to 16")?
        .unwrap_or(1) as u32;
    let once_per = match site.optional_text(table, Text::name("once_per"))? {
        None => Dedupe::Issue,
        Some(text) => Dedupe::parse_issue(&text).ok_or_else(|| {
            site.refuse(crate::Problem::Range {
                field: "once_per",
                range: "`issue` or `none`",
            })
        })?,
    };
    let labels = site
        .optional_text_list(table, Text::name("labels"), MAX_LABELS, "1 to 16 labels")?
        .unwrap_or_default();
    let exclude_labels = site
        .optional_text_list(
            table,
            Text::name("exclude_labels"),
            MAX_LABELS,
            "1 to 16 labels",
        )?
        .unwrap_or_default();
    Ok(Step::IssueAgents {
        harness: site.required_text(table, Text::identifier("harness"))?,
        mode: read_mode(site, table, AgentMode::Chat)?,
        prompt,
        follow_ups,
        base: site.optional_text(table, Text::reference("base"))?,
        sort,
        labels,
        exclude_labels,
        limit,
        once_per,
        wait: site.optional_bool(table, "wait")?.unwrap_or(false),
    })
}

fn options(site: Site, table: &Table) -> mlua::Result<(bool, Option<Duration>)> {
    let check = site.optional_bool(table, "check")?.unwrap_or(true);
    let timeout = site.optional_duration(
        table,
        "timeout",
        Duration::from_secs(1),
        MAX_STEP_TIMEOUT,
        "between 1s and 1d",
    )?;
    Ok((check, timeout))
}

impl fmt::Display for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.step {
            Step::Agent {
                harness,
                mode,
                prompt,
                follow_ups,
                worktree,
                base,
                wait,
            } => {
                if *mode == AgentMode::Chat {
                    write!(f, "agent chat {harness}")?;
                } else {
                    write!(f, "agent {harness}")?;
                }
                match worktree {
                    Some(worktree) => write!(f, " in worktree {worktree}")?,
                    None => f.write_str(" in a new worktree")?,
                }
                if let Some(base) = base {
                    write!(f, " off {base}")?;
                }
                write!(f, ", prompt {} chars", prompt.chars().count())?;
                if !follow_ups.is_empty() {
                    write!(f, " (+{} follow-up)", follow_ups.len())?;
                }
                if *wait {
                    f.write_str(", waits for it to finish")?;
                }
            }
            Step::IssueAgents {
                harness,
                mode,
                prompt,
                follow_ups,
                base,
                sort,
                labels,
                exclude_labels,
                limit,
                once_per,
                wait,
            } => {
                write!(
                    f,
                    "issue_agents {harness} ({mode}) up to {limit}, sorted by {sort}, {once_per}"
                )?;
                if let Some(base) = base {
                    write!(f, " off {base}")?;
                }
                if !labels.is_empty() {
                    write!(f, ", labels [{}]", labels.join(", "))?;
                }
                if !exclude_labels.is_empty() {
                    write!(f, ", excluding [{}]", exclude_labels.join(", "))?;
                }
                write!(f, ", prompt {} chars", prompt.chars().count())?;
                if !follow_ups.is_empty() {
                    write!(f, " (+{} follow-up)", follow_ups.len())?;
                }
                if *wait {
                    f.write_str(", waits to finish")?;
                }
            }
            Step::Notify { text } => write!(f, "notify \"{}\"", shorten(text, 60))?,
            Step::PrAgents {
                when,
                prompt,
                limit,
                idle_only,
                once_per,
                wait,
            } => {
                let target = if *idle_only { "idle agents" } else { "agents" };
                write!(
                    f,
                    "pr_agents when {when}, up to {limit} {target}, {once_per}, prompt {} chars",
                    prompt.chars().count()
                )?;
                if *wait {
                    f.write_str(", waits to finish")?;
                }
            }
            Step::PromptAgent {
                target,
                prompt,
                idle_only,
                wait,
            } => {
                write!(
                    f,
                    "prompt_agent {target}, prompt {} chars",
                    prompt.chars().count()
                )?;
                if !*idle_only {
                    f.write_str(", even if busy")?;
                }
                if *wait {
                    f.write_str(", waits to finish")?;
                }
            }
            Step::Pull { branch } => write!(f, "pull {branch}")?,
            Step::Run { name } => write!(f, "run worktree script {name}")?,
            Step::Sh { command } => write!(f, "sh `{}` (arbitrary command)", shorten(command, 60))?,
            Step::Worktree { name, base } => {
                write!(f, "worktree {name}")?;
                if let Some(base) = base {
                    write!(f, " off {base}")?;
                }
            }
        }
        if let Some(timeout) = self.timeout {
            write!(f, ", timeout {}", crate::schedule::format_duration(timeout))?;
        }
        if !self.check {
            f.write_str(" · the script handles failure")?;
        }
        Ok(())
    }
}

impl Call {
    /// Every full text block a step's one-line summary shortens or leaves out,
    /// which a plan shows in full under it: commands, prompts, follow-ups, or
    /// notifications.
    pub fn full_texts(&self) -> Vec<(&'static str, &str)> {
        match &self.step {
            Step::Agent {
                prompt, follow_ups, ..
            }
            | Step::IssueAgents {
                prompt, follow_ups, ..
            } => {
                let mut texts = vec![("prompt", prompt.as_str())];
                for follow_up in follow_ups {
                    texts.push(("follow-up prompt", follow_up.as_str()));
                }
                texts
            }
            Step::PrAgents { prompt, .. } | Step::PromptAgent { prompt, .. } => {
                vec![("prompt", prompt.as_str())]
            }
            Step::Notify { text } if shorten(text, 60) != *text => vec![("text", text.as_str())],
            Step::Sh { command } if shorten(command, 60) != *command => {
                vec![("command", command.as_str())]
            }
            _ => Vec::new(),
        }
    }
}

/// The first line of `text`, at most `limit` characters.
fn shorten(text: &str, limit: usize) -> String {
    let line = text.lines().next().unwrap_or_default();
    if line.chars().count() <= limit && line.len() == text.len() {
        return line.to_owned();
    }
    let mut short = line.chars().take(limit).collect::<String>();
    short.push('…');
    short
}

/// What the runner reports for a step. A script sees only whether it
/// succeeded; the rest of the result reaches later steps as tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict<H> {
    Succeeded,
    Failed,
    /// The runner stops the run for its own reason: a cap, a cancel, or a
    /// call the approved plan does not have.
    Halt(H),
}

impl<H> Verdict<H> {
    pub(crate) fn to_table(&self, lua: &Lua, step: usize, kind: Kind) -> mlua::Result<Table> {
        let table = lua.create_table()?;
        table.raw_set("ok", matches!(self, Self::Succeeded))?;
        table.raw_set("log_tail", crate::tokens::log_tail(step))?;
        if kind == Kind::Agent {
            table.raw_set("run_id", crate::tokens::run_id(step))?;
        }
        Ok(table)
    }
}
