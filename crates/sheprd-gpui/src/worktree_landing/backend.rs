//! Open the first terminals of a checkout on the provider chosen at submission.
use super::{Landing, Remembered};
use crate::{
    SheprdWindow, browser,
    chat::StartError,
    config::TerminalBackend,
    core_terminals::{Host, Purpose},
    i18n::{Localize, fl},
    menu::worktree_backend::Backend,
};
use gpui::{Context, Window};
use sheprd_backend::Spawn;
use sheprd_chat_protocol::{EndpointId, TOKEN};
use std::path::PathBuf;

impl SheprdWindow {
    pub(crate) fn land_worktree_backend(
        &mut self,
        backend: Backend,
        chosen: Option<Landing>,
        label: Option<String>,
        checkout: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if chosen.is_none()
            && let Some(workspace) = self.kept_workspace_at(&checkout)
        {
            return self.focus_kept_workspace(&workspace, cx);
        }
        // The existing Herdr 2 agent path starts the agent inside a shell
        // and can recover a terminal whose launch acknowledgement was lost.
        if backend == Backend::CORE && matches!(chosen, Some(Landing::Agent(_))) {
            self.land_kept(chosen, label, checkout, window, cx);
            return true;
        }
        let scope = browser::scope(&self.endpoints[self.selected_endpoint]);
        let host = Host::of(&scope);
        let provider = match backend {
            Backend::Terminal(backend) => backend,
            Backend::T3 if self.config.terminal_backend == TerminalBackend::Tmux => {
                TerminalBackend::Tmux
            }
            Backend::T3 => TerminalBackend::Core,
        };
        let Some(workspace) = self.keep_workspace_in(&scope, label.as_deref(), Some(&checkout), cx)
        else {
            return false;
        };
        self.focus_kept_workspace(&workspace, cx);
        let purpose = || Purpose::Tab {
            focus: true,
            group: None,
            scope: scope.clone(),
            workspace: workspace.clone(),
        };
        if let Some(chosen) = chosen.filter(|_| backend != Backend::T3) {
            Remembered::record(chosen, cx);
        }
        let launch = if backend == Backend::T3 {
            self.t3_worktree_spawn(&host)
        } else {
            match chosen.unwrap_or_default() {
                Landing::Terminal => Ok(Spawn::default()),
                Landing::Agent(agent) => Ok(Spawn {
                    argv: agent.start_argv(None),
                    ..Spawn::default()
                }),
                Landing::Chat(agent) => self.prepare_core_chat(agent, &host, None),
            }
        };
        let shell = Spawn {
            cwd: Some(checkout.clone()),
            ..Spawn::default()
        };
        let keep_shell =
            backend == Backend::T3 || matches!(chosen, Some(Landing::Chat(_) | Landing::Agent(_)));
        let shell_started =
            keep_shell && self.start_on_provider(purpose(), shell, None, Some(provider), cx);
        let started = match launch {
            Ok(mut spawn) => {
                spawn.cwd = Some(checkout);
                self.start_on_provider(purpose(), spawn, None, Some(provider), cx)
            }
            Err(error) => {
                self.local_error = Some(error.localize());
                false
            }
        };
        if !started && !shell_started {
            self.close_kept_workspace_in(&scope, &workspace, window, cx);
            self.local_error
                .get_or_insert_with(|| fl!("core-terminals-workspaces-need-core"));
        }
        started
    }

    fn t3_worktree_spawn(&self, host: &Host) -> Result<Spawn, StartError> {
        if !self.config.features.acp_chats {
            return Err(StartError::Disabled);
        }
        let endpoint = EndpointId::random().to_string();
        let argv = match host {
            Host::Local => {
                let program = self.chats.program.found()?;
                let token = sheprd_client::local_path::home_dir()
                    .ok_or(StartError::NotLocal)?
                    .join(".sheprd-t3-token");
                vec![
                    program.to_string_lossy().into_owned(),
                    "t3".into(),
                    "--new".into(),
                    "--token-file".into(),
                    token.to_string_lossy().into_owned(),
                    "--endpoint".into(),
                    endpoint.clone(),
                ]
            }
            Host::Remote(_) => vec![
                "/bin/sh".into(),
                "-c".into(),
                crate::chat::remote_program_script(&format!(
                    r#"t3 --new --token-file "$HOME/.sheprd-t3-token" --endpoint {endpoint}"#
                )),
            ],
        };
        Ok(Spawn {
            argv,
            labels: [(TOKEN.to_owned(), endpoint)].into(),
            ..Spawn::default()
        })
    }
}
