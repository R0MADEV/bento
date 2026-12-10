//! The agents Bento knows how to launch, in the order every client offers
//! them, and the one a request that names none gets.

/// An agent Bento knows how to launch: its identifier and what it's called in
/// the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Agent {
    pub id: &'static str,
    pub label: &'static str,
}

/// The supported agents, in the order they're offered. It's the only list:
/// the panel, the TUI and the phone take it from here, and `invocation` has to
/// know how to launch all of them (a test checks it).
pub const AGENTS: [Agent; 3] = [
    Agent { id: "claude", label: "Claude" },
    Agent { id: "codex", label: "Codex" },
    Agent { id: "opencode", label: "OpenCode" },
];

/// The identifiers, for whoever only needs to pick one.
pub fn ids() -> Vec<&'static str> {
    AGENTS.iter().map(|agent| agent.id).collect()
}

/// Whether it's an agent from the list. Anything that isn't can still be
/// launched as a custom executable, but it isn't offered.
pub fn is_known(id: &str) -> bool {
    AGENTS.iter().any(|agent| agent.id == id)
}

/// What it's called in the UI. Anything unknown keeps its own id, which
/// says more than a made-up name.
pub fn label(id: &str) -> &str {
    AGENTS
        .iter()
        .find(|agent| agent.id == id)
        .map(|agent| agent.label)
        .unwrap_or(id)
}

/// The agent a client that names none, or one Bento does not know, gets.
pub fn or_default(requested: Option<&str>) -> &'static str {
    for agent in AGENTS {
        if Some(agent.id) == requested {
            return agent.id;
        }
    }
    AGENTS[0].id
}

/// The next one in the list, for cycling with a key.
pub fn next_id(current: &str) -> &'static str {
    let index = AGENTS.iter().position(|agent| agent.id == current).unwrap_or(0);
    AGENTS[(index + 1) % AGENTS.len()].id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_without_a_known_agent_gets_the_first_of_the_list() {
        assert_eq!(or_default(Some("codex")), "codex");
        assert_eq!(or_default(Some("opencode")), "opencode");
        assert_eq!(or_default(None), AGENTS[0].id);
        assert_eq!(or_default(Some("rm -rf")), AGENTS[0].id);
    }
}
