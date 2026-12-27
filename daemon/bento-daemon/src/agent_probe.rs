//! What each terminal's agent is, asked every few seconds: for Codex that
//! runs `lsof` on its process. A process whose session is already known keeps
//! it for a while instead; not for good, since Codex (`/new`) and Claude
//! (`/clear`) start another session in the same process.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use bento_sessions::RunningAgent;

/// How long a known session is trusted before the process is asked again.
pub const TRUSTED_FOR: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct ProbeMemo {
    known: HashMap<u32, (RunningAgent, Instant)>,
}

impl ProbeMemo {
    /// The agent running as `pid`, from `probe` unless its session was learned
    /// less than `TRUSTED_FOR` ago.
    pub fn get(&mut self, pid: u32, now: Instant, probe: impl FnOnce() -> Option<RunningAgent>) -> Option<RunningAgent> {
        if let Some((agent, learned)) = self.known.get(&pid) {
            if now.saturating_duration_since(*learned) < TRUSTED_FOR {
                return Some(agent.clone());
            }
        }
        let found = probe();
        let knows_its_session = found.as_ref().is_some_and(|agent| agent.session_id.is_some());
        if knows_its_session {
            if let Some(agent) = &found {
                self.known.insert(pid, (agent.clone(), now));
            }
        } else {
            self.known.remove(&pid);
        }
        found
    }

    /// Forgets the processes that are no longer running anything watched.
    pub fn keep_only(&mut self, pids: &[u32]) {
        self.known.retain(|pid, _| pids.contains(pid));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn codex(session: Option<&str>) -> RunningAgent {
        RunningAgent { agent: "codex".into(), session_id: session.map(str::to_string), config_dir: None, cwd: Some("/w".into()) }
    }

    #[test]
    fn a_known_session_is_not_asked_again_for_a_while() {
        let mut memo = ProbeMemo::default();
        let asked = Cell::new(0);
        let start = Instant::now();
        for seconds in [0, 4, 8, 12] {
            let found = memo.get(7, start + Duration::from_secs(seconds), || {
                asked.set(asked.get() + 1);
                Some(codex(Some("s1")))
            });
            assert_eq!(found.and_then(|agent| agent.session_id).as_deref(), Some("s1"));
        }
        assert_eq!(asked.get(), 1);
        memo.get(7, start + TRUSTED_FOR + Duration::from_secs(1), || {
            asked.set(asked.get() + 1);
            Some(codex(Some("s2")))
        });
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn a_process_whose_session_is_not_known_yet_is_asked_every_time() {
        let mut memo = ProbeMemo::default();
        let asked = Cell::new(0);
        let start = Instant::now();
        for seconds in [0, 4] {
            memo.get(7, start + Duration::from_secs(seconds), || {
                asked.set(asked.get() + 1);
                Some(codex(None))
            });
        }
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn another_process_is_asked_and_a_gone_one_is_forgotten() {
        let mut memo = ProbeMemo::default();
        let asked = Cell::new(0);
        let now = Instant::now();
        let mut ask = |pid: u32| {
            memo.get(pid, now, || {
                asked.set(asked.get() + 1);
                Some(codex(Some("s")))
            });
        };
        ask(7);
        ask(8);
        assert_eq!(asked.get(), 2);
        memo.keep_only(&[8]);
        memo.get(7, now, || {
            asked.set(asked.get() + 1);
            Some(codex(Some("s")))
        });
        assert_eq!(asked.get(), 3);
    }
}
