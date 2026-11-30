//! Non-view-gated launch-line delivery for background Herdr 1 panes.
//!
//! Herdr's client-shell `ClientShellPaneInput` drops all non-release events
//! whenever the client is not currently viewing the target pane (or a popup is
//! open on the tab). Background launches (`sheprd chat new`, unfocused chat
//! conversions, and background chat restores) deliver their launch line off the
//! UI thread through Herdr's public API (`pane.send_input` / `herdr pane run`),
//! fenced to the original daemon boot and pane identity so a restarted daemon
//! never receives an old boot's line.

use crate::SheprdWindow;
use gpui::{App, Task};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

/// How long a remote `herdr pane get` / `herdr pane run` may wait without progress.
const BACKGROUND_LINE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

impl SheprdWindow {
    /// Whether this client is currently viewing `pane` with no popup blocking
    /// shell input, matching Herdr's `ClientShellPaneInput` gate.
    pub(crate) fn pane_viewed(&self, pane: &str) -> bool {
        if self
            .live
            .surface
            .as_ref()
            .is_some_and(|surface| surface.popup.is_some())
        {
            return false;
        }
        let Some(snapshot) = self.live.snapshot.as_deref() else {
            return false;
        };
        if snapshot.focused_pane_id.as_deref() == Some(pane) {
            return true;
        }
        let Some(focused_tab) = snapshot.focused_tab_id.as_deref() else {
            return false;
        };
        let zoomed = snapshot
            .tabs
            .iter()
            .find(|tab| tab.tab_id == focused_tab)
            .is_some_and(|tab| tab.zoomed);
        !zoomed
            && snapshot
                .panes
                .iter()
                .any(|known| known.pane_id == pane && known.tab_id == focused_tab)
    }

    /// Deliver `line` followed by Enter to a pane that may not be viewed by
    /// this client, off the UI thread, through Herdr's public API
    /// (`pane.send_input` over the API socket / WSL bridge, or `herdr pane run`
    /// on SSH/cloud hosts). Never steals focus or changes the viewed tab.
    ///
    /// Fenced to `boot` (plus the connected local daemon's peer PID on
    /// macOS/Linux, and `pane.get`'s `terminal_id` on remote or non-PID-verified
    /// targets) so a restart between queueing and delivery never sends the
    /// launch line to a replacement daemon's restored pane.
    pub(crate) fn send_background_script_line(
        &self,
        boot: &str,
        pane: &str,
        expected_terminal_id: Option<&str>,
        line: &str,
        cx: &App,
    ) -> Task<crate::Result<()>> {
        let connection = &self.endpoints[self.selected_endpoint].connection;
        let Some(handle) = connection.handle.clone() else {
            return Task::ready(Err(crate::Error::NotConnected));
        };
        let fence = BootFence {
            boot: boot.to_owned(),
            handle,
            inbox: connection.inbox.clone(),
            local_daemon_pid: connection.local_daemon_pid.clone(),
        };
        let target = connection.target.clone();
        #[cfg(test)]
        let api_stream = connection.api_stream.clone();
        let pane = pane.to_owned();
        let expected_terminal_id = expected_terminal_id.map(str::to_owned);
        let line = line.to_owned();
        cx.background_executor().spawn(async move {
            send_background_line_to(
                &target,
                &pane,
                expected_terminal_id.as_deref(),
                &line,
                &fence,
                #[cfg(test)]
                api_stream.as_ref(),
            )
        })
    }
}

/// Verifies that the client-shell connection is still attached to the expected
/// daemon `boot` (and, on local Unix sockets, the exact same daemon PID) before
/// a background public-API call writes to a pane.
struct BootFence {
    boot: String,
    handle: sheprd_client::ClientHandle,
    inbox: Arc<Mutex<crate::state::LiveState>>,
    local_daemon_pid: Arc<AtomicU32>,
}

impl BootFence {
    fn local_daemon_pid(&self) -> u32 {
        self.local_daemon_pid.load(Ordering::Acquire)
    }

    fn verify(&self) -> crate::Result<()> {
        if self.handle.is_disconnected() {
            return Err(crate::Error::StaleConnection);
        }
        let matches = self.inbox.lock().ok().is_some_and(|live| {
            live.status.is_connected()
                && live
                    .snapshot
                    .as_deref()
                    .is_some_and(|snapshot| snapshot.boot_id == self.boot)
        });
        if !matches {
            return Err(crate::Error::StaleConnection);
        }
        Ok(())
    }

    fn verify_stream(&self, stream: &sheprd_client::Stream) -> sheprd_client::Result<()> {
        self.verify()
            .map_err(|_| sheprd_client::Error::CommandBoot)?;
        let expected_pid = self.local_daemon_pid();
        if expected_pid != 0 && crate::daemon::peer_pid(stream) != Some(expected_pid) {
            return Err(sheprd_client::Error::CommandBoot);
        }
        Ok(())
    }
}

/// Delivers `line` followed by Enter to `pane` on `target` through Herdr's
/// public API rather than `ClientShellPaneInput`.
///
/// Verifies `fence` before connecting and immediately before writing; on remote
/// targets (WSL, SSH, cloud) and non-PID-verified local targets (Windows), also
/// verifies `pane.get`'s `terminal_id` against `expected_terminal_id` so a
/// restarted daemon (which allocates fresh terminal IDs for restored panes)
/// never receives an old boot's launch line.
/// Blocking: run off the UI thread.
fn send_background_line_to(
    target: &sheprd_client::ConnectTarget,
    pane: &str,
    expected_terminal_id: Option<&str>,
    line: &str,
    fence: &BootFence,
    #[cfg(test)] api_stream: Option<&crate::connection::ApiStreamFactory>,
) -> crate::Result<()> {
    fence.verify()?;
    let verify_terminal = if target.is_remote() {
        Some(expected_terminal_id.ok_or(crate::Error::StaleConnection)?)
    } else if fence.local_daemon_pid() == 0 {
        expected_terminal_id
    } else {
        None
    };

    #[cfg(test)]
    if let Some(factory) = api_stream {
        if let Some(expected) = verify_terminal {
            let mut probe = factory().map_err(sheprd_client::Error::Io)?;
            fence
                .verify_stream(&probe)
                .map_err(|_| crate::Error::StaleConnection)?;
            let actual = sheprd_client::herdr::api::pane_terminal_id_on(&mut probe, pane)?;
            if actual.as_deref() != Some(expected) {
                return Err(crate::Error::StaleConnection);
            }
            fence.verify()?;
        }
        let mut stream = factory().map_err(sheprd_client::Error::Io)?;
        fence
            .verify_stream(&stream)
            .map_err(|_| crate::Error::StaleConnection)?;
        return Ok(sheprd_client::herdr::api::send_pane_line_on(
            &mut stream,
            pane,
            line,
        )?);
    }

    if let Some(expected) = verify_terminal {
        match sheprd_client::herdr::api::pane_terminal_id(target, pane) {
            Ok(actual) if actual.as_deref() == Some(expected) => {
                fence.verify()?;
            }
            Ok(_) => return Err(crate::Error::StaleConnection),
            Err(sheprd_client::Error::NoLocalSocket) if target.is_remote() => {
                return send_remote_cli_line(target, pane, expected, line, fence);
            }
            Err(error) => return Err(error.into()),
        }
    }

    match sheprd_client::herdr::api::send_pane_line_verified(target, pane, line, |stream| {
        fence.verify_stream(stream)
    }) {
        Ok(()) => Ok(()),
        Err(sheprd_client::Error::CommandBoot) => Err(crate::Error::StaleConnection),
        Err(sheprd_client::Error::NoLocalSocket) if target.is_remote() => {
            let expected = expected_terminal_id.ok_or(crate::Error::StaleConnection)?;
            send_remote_cli_line(target, pane, expected, line, fence)
        }
        Err(error) => Err(error.into()),
    }
}

/// Verifies `pane`'s `terminal_id` through `herdr pane get` (parsed as JSON so
/// untrusted terminal titles cannot spoof the check) before delivering `line`
/// through `herdr pane run` on an SSH or cloud host.
fn send_remote_cli_line(
    target: &sheprd_client::ConnectTarget,
    pane: &str,
    expected_terminal_id: &str,
    line: &str,
    fence: &BootFence,
) -> crate::Result<()> {
    fence.verify()?;
    let host = crate::teleport::host_for(target)?;
    let get_script = crate::teleport::Host::herdr_line(&["pane", "get", pane]);
    let output = host.capture_within(
        &get_script,
        BACKGROUND_LINE_TIMEOUT,
        &AtomicBool::new(false),
    )?;
    let text = std::str::from_utf8(&output).map_err(|_| crate::Error::StaleConnection)?;
    let actual = sheprd_client::herdr::api::parse_pane_terminal_id_envelope(text)?;
    if actual.as_deref() != Some(expected_terminal_id) {
        return Err(crate::Error::StaleConnection);
    }
    fence.verify()?;
    let run_script = format!(
        "{} >/dev/null\n",
        crate::teleport::Host::herdr_line(&["pane", "run", pane, line]).trim_end()
    );
    host.capture_within(
        &run_script,
        BACKGROUND_LINE_TIMEOUT,
        &AtomicBool::new(false),
    )?;
    Ok(())
}
