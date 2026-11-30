//! `herdr-acp`: runs an ACP agent in a terminal pane, draws the conversation
//! there, and lets Sheprd attach to it.

mod agents;
mod app;
mod attach;
mod briefs;
mod claude;
mod cli;
mod codex;
mod context;
mod error;
mod files;
mod harness;
mod herdr;
mod history;
mod known;
mod mcp;
mod mirror;
#[cfg(feature = "integration-test")]
mod mockup;
mod multiplex;
mod observe;
mod pi;
mod pictures;
mod process;
mod project;
mod pull_requests;
mod relay;
mod restore;
mod resume;
mod rpc;
mod session;
mod session_helpers;
mod t3;
mod thread_mcp;
mod traces;
mod tui;

use std::process::ExitCode;

pub(crate) use error::{Error, Result};

fn main() -> ExitCode {
    match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Parsed::Help) => {
            print!("{}", cli::HELP);
            #[cfg(feature = "integration-test")]
            println!(
                "\nTest chats:\n  sheprd-acp mockup FILE    Stream scripted replies from a JSON fixture (mockup --headless FILE for attach clients)"
            );
            ExitCode::SUCCESS
        }
        Ok(cli::Parsed::Version) => {
            println!("sheprd-acp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(cli::Parsed::Agents) => {
            let path = agents::search_path(
                std::env::var_os("PATH").as_deref(),
                std::env::home_dir().as_deref(),
            );
            for agent in agents::installed(Some(&path)) {
                println!("{agent}");
            }
            ExitCode::SUCCESS
        }
        Ok(cli::Parsed::Connect(id)) => match relay::run(&id) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Multiplex) => match multiplex::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Restore(id)) => match restore::core::run(id) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Session(command)) => {
            let discover = matches!(command, session_helpers::Command::Discover { .. });
            match session_helpers::run(command) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("sheprd-acp: {error:#}");
                    ExitCode::from(session_helpers::exit_code(discover, &error))
                }
            }
        }
        Ok(cli::Parsed::Traces(command)) => match traces::run(command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::ThreadMcp(id)) => match thread_mcp::run(id) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Mirror(options)) => match mirror::run(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::T3(options)) => match t3::run(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Observe(options)) => match observe::run(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        #[cfg(feature = "integration-test")]
        Ok(cli::Parsed::Mockup { file, headless }) => {
            mockup_result(mockup::launch(&file, headless))
        }
        #[cfg(feature = "integration-test")]
        Ok(cli::Parsed::MockupServe(path)) => mockup_result(mockup::serve(&path)),
        Ok(cli::Parsed::Run(options)) => match app::run(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("sheprd-acp: {error}\n\nRun `sheprd-acp --help` for usage.");
            ExitCode::from(2)
        }
    }
}

#[cfg(feature = "integration-test")]
fn mockup_result(result: anyhow::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sheprd-acp mockup: {error:#}");
            ExitCode::FAILURE
        }
    }
}
