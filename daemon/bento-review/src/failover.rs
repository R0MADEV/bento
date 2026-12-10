//! When an agent cannot go on — out of tokens, rate-limited, overloaded, the
//! conversation too long for it — the answer is asked of another agent rather
//! than of the same one again. Which errors mean that, and in what order the
//! others are tried, is decided here for every client: the desktop's chat
//! did it alone, and the phone's follow-up questions just failed.

/// The agents to try, in order, after `agent` failed with `error`: the other
/// known agents when it ran out of capacity, none when it failed otherwise
/// (trying another would fail the same way).
pub fn failover_agents(agent: &str, error: &str) -> Vec<&'static str> {
    if !is_out_of_capacity(error) {
        return Vec::new();
    }
    let mut others = Vec::new();
    for known in crate::agents::AGENTS {
        if known.id == agent {
            continue;
        }
        others.push(known.id);
    }
    others
}

/// What the agent CLIs say when a limit stops them, not a fault of the work.
const OUT_OF_CAPACITY: [&str; 14] = [
    "rate limit", "rate-limit", "ratelimit", "rate_limit", "too many requests", "overloaded", "usage limit",
    "quota", "out of tokens", "token limit", "context length", "context window", "maximum context", "too long",
];

/// The HTTP statuses for the same, as whole numbers in the message.
const OUT_OF_CAPACITY_STATUSES: [&str; 2] = ["429", "529"];

fn is_out_of_capacity(error: &str) -> bool {
    let lower = error.to_lowercase();
    let says_so = OUT_OF_CAPACITY.iter().any(|words| lower.contains(words));
    says_so || OUT_OF_CAPACITY_STATUSES.iter().any(|status| has_number(&lower, status))
}

/// `number` stands alone in `text`: not part of a longer number.
fn has_number(text: &str, number: &str) -> bool {
    for (at, _) in text.match_indices(number) {
        let before = text[..at].chars().next_back();
        let after = text[at + number.len()..].chars().next();
        let is_digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        if !is_digit(before) && !is_digit(after) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_of_capacity_moves_on_to_the_other_agents_in_order() {
        for error in ["rate limit exceeded", "usage limit reached", "429 Too Many Requests", "model overloaded", "quota exceeded", "prompt is too long", "maximum context length exceeded"] {
            assert_eq!(failover_agents("claude", error), ["codex", "opencode"], "{error}");
        }
        assert_eq!(failover_agents("codex", "Rate-Limit hit"), ["claude", "opencode"]);
    }

    #[test]
    fn a_status_counts_only_as_a_number_of_its_own() {
        assert_eq!(failover_agents("claude", "HTTP 529"), ["codex", "opencode"]);
        assert!(failover_agents("claude", "exit code 14290").is_empty());
    }

    #[test]
    fn any_other_failure_tries_no_one_else() {
        for error in ["agent timeout", "executable not found", "No conversation found", ""] {
            assert!(failover_agents("claude", error).is_empty(), "{error}");
        }
    }
}
