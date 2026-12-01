#![allow(clippy::unwrap_used)]

use super::*;
use core::prelude::v1::test;

#[test]
fn every_agent_has_its_own_mark_and_none_is_generic() {
    for agent in Agent::ALL {
        assert_ne!(mark(Some(*agent)), AgentIcon::Generic, "{agent}");
    }
    assert_eq!(mark(None), AgentIcon::Generic);
}

fn choosing(current: Agent, available: &[Agent]) -> Transcript {
    let mut transcript = Transcript::new(current.display_name());
    transcript.harnesses = Some(sheprd_chat_protocol::Harnesses {
        available: available.to_vec(),
        current: Some(current),
    });
    transcript
}

#[test]
fn the_menu_offers_only_allowed_agents_and_the_one_running() {
    let installed = [Agent::Claude, Agent::Codex, Agent::Gemini, Agent::Pi];
    let transcript = choosing(Agent::Claude, &installed);
    let (agents, current) = offered(&transcript, &ChatAgents::default()).unwrap();
    assert_eq!(agents, installed);
    assert_eq!(current, Some(Agent::Claude));

    // Claude runs though the list leaves it out, so it stays to be seen.
    let allowed = ChatAgents::only(&[Agent::Pi, Agent::Codex]);
    let (agents, _) = offered(&transcript, &allowed).unwrap();
    assert_eq!(agents, [Agent::Claude, Agent::Codex, Agent::Pi]);

    // The running agent alone leaves nothing to switch to.
    let pi = choosing(Agent::Pi, &installed);
    assert!(offered(&pi, &ChatAgents::only(&[Agent::Pi])).is_none());
}
