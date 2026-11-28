//! `tab`, `code`, `devices`, `orchestrator`, and `review`.
mod items;
mod lend;
mod machine_agent;

use super::{Context, Output, unexpected};
use crate::{
    cli::control::{CodeCommand, FileAt, MachineCommand, OrchestratorCommand, TabCommand},
    control::{
        ErrorCode,
        protocol::{
            Request, Response,
            tabs::{
                AgentStatus, CloseFinishedSummary, MachineImageInfo, MachineInfo, Reply, TabInfo,
                TabOp,
            },
        },
    },
};
use std::{fmt::Write as _, path::Path};

fn rejected(code: ErrorCode, message: impl Into<String>) -> crate::Error {
    crate::control::Error::Rejected {
        code,
        message: message.into(),
    }
    .into()
}

fn agent_status_name(status: AgentStatus) -> &'static str {
    match status {
        AgentStatus::Idle => "idle",
        AgentStatus::Working => "working",
        AgentStatus::Blocked => "blocked",
        AgentStatus::Done => "done",
        AgentStatus::Unknown => "unknown",
    }
}

/// One line per tab: its ID, kind, title, what it shows, and where.
fn describe(tabs: &[TabInfo]) -> String {
    let mut text = String::new();
    for tab in tabs {
        let _ = write!(text, "{}\t{}\t{}", tab.id, tab.kind.name(), tab.title);
        if let Some(location) = &tab.location {
            let _ = write!(text, "\t{location}");
        }
        let _ = write!(text, "\t(workspace {}", tab.workspace);
        if let Some(pane) = &tab.opened_by {
            let _ = write!(text, ", opened by {pane}");
        }
        if tab.caller {
            text.push_str(", caller");
        }
        if tab.mirror {
            text.push_str(", mirror");
        }
        if !tab.panes.is_empty() {
            text.push_str(", panes: ");
            for (index, pane) in tab.panes.iter().enumerate() {
                if index > 0 {
                    text.push_str(", ");
                }
                let _ = write!(
                    text,
                    "{}={}/{}",
                    pane.id,
                    agent_status_name(pane.agent_status),
                    pane.lifecycle.name()
                );
                if let Some(agent) = &pane.agent {
                    let _ = write!(text, " [{agent}]");
                }
            }
        }
        if let Some(eligibility) = &tab.close_finished {
            if eligibility.eligible {
                text.push_str(", close-finished: eligible");
            } else if let Some(reason) = eligibility.reason {
                let _ = write!(text, ", close-finished: {}", reason.name());
            }
        }
        let _ = writeln!(text, ")");
    }
    text.trim_end().to_owned()
}

fn describe_close_finished(summary: &CloseFinishedSummary) -> String {
    let mut text = String::new();
    if summary.dry_run {
        let _ = writeln!(
            text,
            "Dry run: would close {} finished tab(s), skip {} tab(s) in workspace {}",
            summary.closed.len(),
            summary.skipped.len(),
            summary.workspace
        );
    } else if summary.closed.is_empty() {
        let _ = writeln!(
            text,
            "No finished tabs closed ({} skipped) in workspace {}",
            summary.skipped.len(),
            summary.workspace
        );
    } else {
        let _ = writeln!(
            text,
            "Closed {} finished tab(s), skipped {} tab(s) in workspace {}",
            summary.closed.len(),
            summary.skipped.len(),
            summary.workspace
        );
    }
    let verb = if summary.dry_run {
        "would close"
    } else {
        "closed"
    };
    for tab in &summary.closed {
        let _ = write!(text, "  {verb}\t{}\t{}", tab.id, tab.title);
        if !tab.panes.is_empty() {
            let _ = write!(text, "\t[{}]", tab.panes.join(","));
        }
        text.push('\n');
    }
    for tab in &summary.skipped {
        let _ = write!(text, "  skipped\t{}", tab.id);
        if let Some(title) = &tab.title {
            let _ = write!(text, "\t{title}");
        }
        let _ = writeln!(text, "\t{}\t{}", tab.reason.name(), tab.detail);
    }
    if summary.omitted > 0 {
        let _ = writeln!(text, "  ({} more entries omitted)", summary.omitted);
    }
    text.trim_end().to_owned()
}

pub(super) fn list(pages: bool, context: &Context) -> crate::Result<Output> {
    list_tabs(pages, false, context)
}

fn format_list_reply(
    pages: bool,
    workspace: bool,
    tabs: Vec<TabInfo>,
    omitted: usize,
) -> crate::Result<Output> {
    let mut text = if tabs.is_empty() {
        if pages {
            "No page tabs are open".to_owned()
        } else if workspace {
            "No tabs are open in this workspace".to_owned()
        } else {
            "No app tabs are open".to_owned()
        }
    } else {
        describe(&tabs)
    };
    if omitted > 0 {
        let _ = write!(text, "\n({omitted} more tabs omitted)");
    }
    if workspace || omitted > 0 {
        Output::data(
            text,
            &serde_json::json!({ "tabs": tabs, "omitted": omitted }),
        )
    } else {
        Output::data(text, &tabs)
    }
}

fn list_tabs(pages: bool, workspace: bool, context: &Context) -> crate::Result<Output> {
    match context.call(Request::Tab, TabOp::List { pages, workspace })? {
        Response::Tab {
            reply: Reply::Tabs { tabs, omitted },
        } => format_list_reply(pages, workspace, tabs, omitted),
        response => Err(unexpected(response)),
    }
}

fn close_finished(
    ids: Option<Vec<u64>>,
    dry_run: bool,
    context: &Context,
) -> crate::Result<Output> {
    match context.call(Request::Tab, TabOp::CloseFinished { ids, dry_run })? {
        Response::Tab {
            reply: Reply::ClosedFinished(summary),
        } => Output::data(describe_close_finished(&summary), &summary),
        response => Err(unexpected(response)),
    }
}

pub(super) fn tab(command: TabCommand, context: &Context) -> crate::Result<Output> {
    match command {
        TabCommand::List { workspace } => list_tabs(false, workspace, context),
        TabCommand::Focus { id } => context.act(Request::Tab, TabOp::Focus { id }),
        TabCommand::Close { id } => context.act(Request::Tab, TabOp::Close { id }),
        TabCommand::CloseFinished { ids, dry_run } => close_finished(ids, dry_run, context),
    }
}

/// The app reads the file itself, so it gets an absolute, resolved path to
/// a regular file, checked here where the caller's directory is known.
fn local_file(path: &Path) -> crate::Result<String> {
    let resolved = path.canonicalize().map_err(|error| {
        rejected(
            ErrorCode::NotFound,
            format!("Cannot open {}: {error}", path.display()),
        )
    })?;
    if !resolved.is_file() {
        return Err(rejected(
            ErrorCode::InvalidRequest,
            format!("{} is not a regular file", resolved.display()),
        ));
    }
    resolved
        .into_os_string()
        .into_string()
        .map_err(|_| rejected(ErrorCode::InvalidRequest, "The path must be UTF-8"))
}

/// The folder `--repo` names, resolved here for the app.
fn local_folder(path: &Path) -> crate::Result<String> {
    let resolved = path.canonicalize().map_err(|error| {
        rejected(
            ErrorCode::NotFound,
            format!("Cannot open {}: {error}", path.display()),
        )
    })?;
    if !resolved.is_dir() {
        return Err(rejected(
            ErrorCode::InvalidRequest,
            format!("{} is not a folder", resolved.display()),
        ));
    }
    resolved
        .into_os_string()
        .into_string()
        .map_err(|_| rejected(ErrorCode::InvalidRequest, "The path must be UTF-8"))
}

/// What `Opened` says, for a person.
fn opened(what: &str, response: Response) -> crate::Result<Output> {
    match response {
        Response::Tab { reply } => match &reply {
            Reply::Opened { id, workspace } => Output::data(
                format!("Opened {what} in tab {id} of workspace {workspace}"),
                &reply,
            ),
            _ => Err(unexpected(Response::Tab { reply })),
        },
        Response::Done { message } => Ok(Output::message(message)),
        response => Err(unexpected(response)),
    }
}

pub(super) fn code(command: CodeCommand, context: &Context) -> crate::Result<Output> {
    match command {
        CodeCommand::Open(FileAt { path, line }) => {
            let path = local_file(&path)?;
            let response = context.call(
                Request::Tab,
                TabOp::Code {
                    path: path.clone(),
                    line,
                },
            )?;
            opened(&path, response)
        }
        CodeCommand::Edit(FileAt { path, line }) => {
            let path = local_file(&path)?;
            context.act(Request::Tab, TabOp::Edit { path, line })
        }
    }
}

pub(super) fn devices(context: &Context) -> crate::Result<Output> {
    let response = context.call(Request::Tab, TabOp::Devices)?;
    opened("the Devices overview", response)
}

pub(super) fn machine(command: MachineCommand, context: &Context) -> crate::Result<Output> {
    let (host, command) = match command {
        MachineCommand::On { host, command } => (Some(host), *command),
        command => (None, command),
    };
    let on = Machines { context, host };
    match command {
        // Parsing never nests one.
        MachineCommand::On { .. } => {
            Err(rejected(ErrorCode::InvalidRequest, "--host is given once"))
        }
        MachineCommand::Lend => lend::serve(context),
        MachineCommand::Start { name } => on.act(TabOp::MachineStart { name }),
        MachineCommand::Claim { name, wait } => machine_agent::claim(name, wait, &on),
        MachineCommand::Release { name } => on.act(TabOp::MachineRelease { name }),
        MachineCommand::Open { name } => opened("the machine", on.call(TabOp::Machine { name })?),
        MachineCommand::Setup { name } => {
            let response = on.call(TabOp::MachineSetup { name })?;
            opened("the machine and its setup guide", response)
        }
        MachineCommand::List => machines(on.call(TabOp::MachineList)?),
        MachineCommand::Set {
            name,
            cpus,
            memory_gib,
            display,
        } => on.act(TabOp::MachineSet {
            name,
            cpus,
            memory_gib,
            display,
        }),
        MachineCommand::Suspend { name } => on.act(TabOp::MachineSuspend { name }),
        MachineCommand::Delete { name } => on.act(TabOp::MachineDelete { name }),
        MachineCommand::New { name, image } => on.act(TabOp::MachineNew { name, image }),
        MachineCommand::ImageList => machine_images(on.call(TabOp::MachineImageList)?),
        MachineCommand::ImageSave { machine, image } => {
            on.act(TabOp::MachineImageSave { machine, image })
        }
        MachineCommand::ImageDelete { name } => on.act(TabOp::MachineImageDelete { name }),
        MachineCommand::Agent { name } => machine_agent::agent(name, &on),
        MachineCommand::Exec(command) => machine_agent::exec(command, &on),
        MachineCommand::Screenshot { name, path } => machine_agent::screenshot(name, &path, &on),
        MachineCommand::Click {
            name,
            x,
            y,
            button,
            count,
        } => on.act(TabOp::MachineClick {
            name,
            x,
            y,
            button,
            count,
        }),
        MachineCommand::Type { name, text } => on.act(TabOp::MachineType { name, text }),
        MachineCommand::Key {
            name,
            key,
            modifiers,
        } => on.act(TabOp::MachineKey {
            name,
            key,
            modifiers,
        }),
    }
}

/// Machine requests for this computer, or with `--host` for the Sheprd on
/// another one, which this app forwards them to.
pub(super) struct Machines<'a> {
    context: &'a Context,
    host: Option<String>,
}

impl Machines<'_> {
    fn op(&self, op: TabOp) -> TabOp {
        match &self.host {
            Some(host) => TabOp::MachineOn {
                host: host.clone(),
                request: Box::new(op),
            },
            None => op,
        }
    }

    pub(super) fn call(&self, op: TabOp) -> crate::Result<Response> {
        self.context.call(Request::Tab, self.op(op))
    }

    pub(super) fn act(&self, op: TabOp) -> crate::Result<Output> {
        self.context.act(Request::Tab, self.op(op))
    }
}

fn machines(response: Response) -> crate::Result<Output> {
    let Response::Tab {
        reply:
            Reply::Machines {
                machines,
                capacity,
                lending,
            },
    } = response
    else {
        return Err(unexpected(response));
    };
    let json =
        serde_json::json!({ "machines": machines, "capacity": capacity, "lending": lending });
    let mut lines = Vec::new();
    if let Some(capacity) = capacity {
        lines.push(format!(
            "VM slots: {} of {} in use, {} available{}",
            capacity.in_use,
            capacity.limit,
            capacity.available,
            if capacity.available == 0 {
                ". No VM slots available; wait or reuse an unreserved running VM."
            } else {
                ""
            }
        ));
        if capacity.others > 0 {
            lines.push(format!(
                "Of those, {} run by other programs such as Tart",
                capacity.others
            )); // i18n: data
        }
    }
    if let Some(reason) = lending.and_then(|lending| lending.reason()) {
        lines.push(format!("Does not lend its virtual Macs: {reason}")); // i18n: data
    }
    if machines.is_empty() {
        lines.push("No virtual Macs".into());
        return Ok(Output::data(lines.join("\n"), &json)?.nothing());
    }
    lines.extend(machines.iter().map(machine_line));
    Output::data(lines.join("\n"), &json)
}

fn machine_images(response: Response) -> crate::Result<Output> {
    let Response::Tab {
        reply: Reply::MachineImages { images },
    } = response
    else {
        return Err(unexpected(response));
    };
    let json = serde_json::json!({ "images": images });
    if images.is_empty() {
        return Ok(Output::data("No images", &json)?.nothing());
    }
    let lines: Vec<String> = images.iter().map(image_line).collect();
    Output::data(lines.join("\n"), &json)
}

fn image_line(image: &MachineImageInfo) -> String {
    format!("{}\t{:.1} GB", image.name, image.disk_bytes as f64 / 1e9) // i18n: data
}

fn machine_line(machine: &MachineInfo) -> String {
    format!(
        "{}\t{}\t{} CPUs\t{} GB\t{}\t{:.1} GB on disk\t{}",
        machine.name,
        machine.state.name(),
        machine.cpus,
        machine.memory_gib,
        machine.display,
        machine.disk_bytes as f64 / 1e9,
        machine.reservation.as_deref().unwrap_or("unreserved"),
    )
}

pub(super) fn px0(context: &Context) -> crate::Result<Output> {
    opened("px0", context.call(Request::Tab, TabOp::Px0)?)
}

pub(super) fn orchestrator(
    command: OrchestratorCommand,
    context: &Context,
) -> crate::Result<Output> {
    match command {
        OrchestratorCommand::Open { repo } => {
            let repo = repo.as_deref().map(local_folder).transpose()?;
            let response =
                context.call(Request::Tab, TabOp::Orchestrator { repo, action: None })?;
            opened("the orchestrator", response)
        }
        OrchestratorCommand::Items { repo, items } => items::list(repo.as_deref(), items),
        OrchestratorCommand::Restart { repo, run } => {
            let repo = repo.as_deref().map(local_folder).transpose()?;
            let response = context.call(
                Request::Tab,
                TabOp::Orchestrator {
                    repo,
                    action: Some(sheprd_control_protocol::OrchestratorRun::Restart { run }),
                },
            )?;
            opened("the restart confirmation", response)
        }
        OrchestratorCommand::Adopt { repo, run } => {
            let repo = repo.as_deref().map(local_folder).transpose()?;
            let response = context.call(
                Request::Tab,
                TabOp::Orchestrator {
                    repo,
                    action: Some(sheprd_control_protocol::OrchestratorRun::Adopt { run }),
                },
            )?;
            opened("the adoption confirmation", response)
        }
    }
}

pub(super) fn review(context: &Context) -> crate::Result<Output> {
    let response = context.call(Request::Tab, TabOp::Review)?;
    opened("the review", response)
}

#[cfg(test)]
mod tests;
