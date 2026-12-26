//! Whether a terminal is working, waiting for the user or idle, and whether
//! it is calling for them: worked out from what it prints, for every client.
//! It used to live in the desktop alone (`agentStatusTracker.ts`), so the CLI
//! and the phone could not tell an agent waiting for an answer from one at work.

use std::time::{Duration, Instant};

use serde::Serialize;

/// Tools an agent runs can pause 20-30 s between chunks: not waiting before that.
pub const WAITING_AFTER: Duration = Duration::from_secs(30);
/// Still silent this long after starting to wait: most likely done.
pub const IDLE_AFTER: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Activity {
    Idle,
    Working,
    Waiting,
}

/// Why a terminal calls for the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Attention {
    /// It rang the bell: an agent's turn ended or it needs an answer.
    Bell,
    /// It went quiet in the middle of something.
    Waiting,
}

/// How loud an agent's chip is, by what most needs the user: calling them
/// first, then waiting on them, then at work, else quiet. Every client paints
/// it in its own colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Calling,
    Waiting,
    Working,
    Quiet,
}

pub fn tone(activity: Activity, attention: Option<Attention>) -> Tone {
    match (attention, activity) {
        (Some(Attention::Bell), _) => Tone::Calling,
        (Some(Attention::Waiting), _) => Tone::Waiting,
        (None, Activity::Working) => Tone::Working,
        (None, _) => Tone::Quiet,
    }
}

/// Where the reading of the output stands: escape sequences can be cut
/// between two chunks.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Scan {
    #[default]
    Text,
    Escape,
    /// Inside an OSC sequence (`ESC ]`), which ends with a bell or `ESC \`.
    Osc,
    OscEscape,
}

/// Longest OSC kept while reading it: the only ones read are short markers.
const MAX_OSC: usize = 64;

#[derive(Debug, Default)]
pub struct ActivityState {
    last_output: Option<Instant>,
    /// The shell said it is at its prompt (OSC 133 A, B or D) and no command
    /// started since (C): what it prints then is the user typing.
    at_prompt: bool,
    /// It rang the bell and nobody typed since.
    rang: bool,
    scan: Scan,
    osc: String,
}

impl ActivityState {
    /// What the terminal printed at `now`.
    pub fn output(&mut self, text: &str, now: Instant) {
        self.last_output = Some(now);
        for ch in text.chars() {
            self.read(ch);
        }
    }

    /// Someone typed into it or looked at it, in any client: attended to.
    pub fn attended(&mut self) {
        self.rang = false;
    }

    pub fn activity(&self, now: Instant) -> Activity {
        if self.at_prompt {
            return Activity::Idle;
        }
        let Some(last) = self.last_output else { return Activity::Idle };
        let quiet = now.saturating_duration_since(last);
        if quiet < WAITING_AFTER {
            return Activity::Working;
        }
        if quiet < WAITING_AFTER + IDLE_AFTER {
            return Activity::Waiting;
        }
        Activity::Idle
    }

    /// Why it calls for the user, if it does: its bell first, the surer sign.
    pub fn attention(&self, now: Instant) -> Option<Attention> {
        if self.rang {
            return Some(Attention::Bell);
        }
        let is_waiting = self.activity(now) == Activity::Waiting;
        is_waiting.then_some(Attention::Waiting)
    }

    fn read(&mut self, ch: char) {
        self.scan = match (self.scan, ch) {
            (Scan::Text, '\x1b') => Scan::Escape,
            (Scan::Text, '\x07') => {
                self.rang = true;
                Scan::Text
            }
            (Scan::Text, _) => Scan::Text,
            (Scan::Escape, ']') => {
                self.osc.clear();
                Scan::Osc
            }
            (Scan::Escape, '\x1b') => Scan::Escape,
            (Scan::Escape, _) => Scan::Text,
            (Scan::Osc, '\x07') => self.osc_ended(),
            (Scan::Osc, '\x1b') => Scan::OscEscape,
            (Scan::Osc, _) => {
                if self.osc.len() < MAX_OSC {
                    self.osc.push(ch);
                }
                Scan::Osc
            }
            (Scan::OscEscape, _) => self.osc_ended(),
        };
    }

    /// A whole OSC sequence read: a shell integration marker moves the prompt.
    fn osc_ended(&mut self) -> Scan {
        let marker = self.osc.strip_prefix("133;").and_then(|rest| rest.chars().next());
        match marker {
            Some('A' | 'B' | 'D') => self.at_prompt = true,
            Some('C') => self.at_prompt = false,
            _ => {}
        }
        Scan::Text
    }
}

/// A terminal's activity as last looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub id: String,
    pub activity: Activity,
    pub attention: Option<Attention>,
}

/// The terminals in `now` whose activity or attention is not what `before`
/// said (a new one included): what clients are told, so none has to ask
/// every few seconds whether anything changed.
pub fn changed(before: &[Seen], now: &[Seen]) -> Vec<Seen> {
    let mut told = Vec::new();
    for current in now {
        let was_the_same = before.iter().any(|earlier| earlier == current);
        if was_the_same {
            continue;
        }
        told.push(current.clone());
    }
    told
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_chip_says_what_most_needs_the_user() {
        assert_eq!(tone(Activity::Waiting, Some(Attention::Bell)), Tone::Calling);
        assert_eq!(tone(Activity::Working, Some(Attention::Waiting)), Tone::Waiting);
        assert_eq!(tone(Activity::Working, None), Tone::Working);
        assert_eq!(tone(Activity::Waiting, None), Tone::Quiet);
        assert_eq!(tone(Activity::Idle, None), Tone::Quiet);
    }

    use super::*;

    const PROMPT: &str = "\x1b]133;A\x07$ ";
    const COMMAND_STARTS: &str = "\x1b]133;C\x07";

    fn at(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn a_terminal_that_printed_nothing_is_idle() {
        assert_eq!(ActivityState::default().activity(Instant::now()), Activity::Idle);
    }

    #[test]
    fn output_is_working_then_waiting_then_idle_as_it_stays_quiet() {
        let start = Instant::now();
        let mut state = ActivityState::default();
        state.output("thinking…", start);

        assert_eq!(state.activity(at(start, 5)), Activity::Working);
        assert_eq!(state.activity(at(start, 31)), Activity::Waiting);
        assert_eq!(state.activity(at(start, 151)), Activity::Idle);
        state.output("more", at(start, 160));
        assert_eq!(state.activity(at(start, 161)), Activity::Working, "output wakes it again");
    }

    /// With shell integration (OSC 133) the shell says when it is at its prompt:
    /// typing there is no work, however long it waits.
    #[test]
    fn at_its_prompt_a_shell_is_idle_until_a_command_starts() {
        let start = Instant::now();
        let mut state = ActivityState::default();
        state.output(PROMPT, start);
        state.output("ls -l", at(start, 1));
        assert_eq!(state.activity(at(start, 2)), Activity::Idle);
        assert_eq!(state.activity(at(start, 60)), Activity::Idle, "a prompt is not waiting for an answer");

        state.output(COMMAND_STARTS, at(start, 61));
        assert_eq!(state.activity(at(start, 62)), Activity::Working);
        state.output("\x1b]133;D;0\x07", at(start, 63));
        assert_eq!(state.activity(at(start, 64)), Activity::Idle);
    }

    #[test]
    fn a_marker_split_across_two_chunks_still_counts() {
        let start = Instant::now();
        let mut state = ActivityState::default();
        state.output("done\x1b]13", start);
        state.output("3;A\x07$ ", start);
        assert_eq!(state.activity(at(start, 1)), Activity::Idle);
    }

    #[test]
    fn the_bell_calls_for_the_user_until_they_type() {
        let start = Instant::now();
        let mut state = ActivityState::default();
        state.output("your turn\x07", start);
        assert_eq!(state.attention(at(start, 1)), Some(Attention::Bell));

        state.attended();
        assert_eq!(state.attention(at(start, 2)), None);
    }

    /// The bell that ends an OSC sequence (a title, a prompt marker) is no bell.
    #[test]
    fn a_bell_closing_a_sequence_is_not_a_call() {
        let start = Instant::now();
        let mut state = ActivityState::default();
        state.output("\x1b]0;vim notes.md\x07", start);
        state.output(PROMPT, start);
        assert_eq!(state.attention(at(start, 1)), None);
    }

    #[test]
    fn going_quiet_mid_work_calls_for_the_user_and_output_takes_it_back() {
        let start = Instant::now();
        let mut state = ActivityState::default();
        state.output(COMMAND_STARTS, start);
        assert_eq!(state.attention(at(start, 31)), Some(Attention::Waiting));

        state.output("still here", at(start, 32));
        assert_eq!(state.attention(at(start, 33)), None);
    }

    fn seen(id: &str, activity: Activity, attention: Option<Attention>) -> Seen {
        Seen { id: id.into(), activity, attention }
    }

    #[test]
    fn only_terminals_whose_state_changed_are_told() {
        let before = vec![seen("a", Activity::Working, None), seen("b", Activity::Idle, None)];
        let now = vec![seen("a", Activity::Waiting, Some(Attention::Waiting)), seen("b", Activity::Idle, None)];
        assert_eq!(changed(&before, &now), vec![seen("a", Activity::Waiting, Some(Attention::Waiting))]);
    }

    #[test]
    fn a_new_terminal_is_told_and_a_gone_one_is_not() {
        let before = vec![seen("gone", Activity::Working, None)];
        let now = vec![seen("new", Activity::Idle, None)];
        assert_eq!(changed(&before, &now), vec![seen("new", Activity::Idle, None)]);
    }
}
