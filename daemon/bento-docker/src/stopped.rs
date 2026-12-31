//! Why a container stopped, said where its stack is shown: the code it ended
//! with and the lines of its log that tell why (a missing config, an install
//! that failed), not a grey dot and a log to dig through. Any project, any
//! image: the lines are picked by what errors look like, falling back on the
//! last ones it wrote.

use serde::Serialize;

/// How far back the log is read.
const TAIL_LINES: u32 = 200;
/// How many lines tell why.
const REASON_LINES: usize = 6;
/// What an error line says, in the logs of any language or tool.
const ERROR_WORDS: [&str; 9] = ["error", "panic", "fatal", "exception", "not found", "incompatible", "denied", "refused", "cannot"];
/// Characters progress bars and key generation draw with.
const PROGRESS_CHARS: &str = ".+*-=_#~|/\\ ";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct Stopped {
    /// The code it ended with, when docker says it.
    pub exit_code: Option<i32>,
    /// The lines of its log that tell why, oldest first.
    pub lines: Vec<String>,
}

/// The code in docker's status (`Exited (1) 2 minutes ago`).
pub fn exit_code_of(status: &str) -> Option<i32> {
    let rest = status.strip_prefix("Exited (")?;
    let code = rest.split(')').next()?;
    code.trim().parse().ok()
}

/// The lines that tell why: the error lines of the log (each once, its last
/// time), or its last lines when none looks like one. Progress bars and blank
/// lines are never a reason.
pub fn reason_lines(log: &str, max: usize) -> Vec<String> {
    let mut errors: Vec<String> = Vec::new();
    let mut last: Vec<String> = Vec::new();
    for raw in log.lines() {
        let line = raw.trim_end();
        if is_noise(line) {
            continue;
        }
        last.push(line.to_string());
        if !is_error(line) {
            continue;
        }
        if let Some(index) = errors.iter().position(|seen| seen == line) {
            errors.remove(index);
        }
        errors.push(line.to_string());
    }
    let picked = match errors.is_empty() {
        true => last,
        false => errors,
    };
    let from = picked.len().saturating_sub(max);
    picked[from..].to_vec()
}

fn is_noise(line: &str) -> bool {
    for character in line.chars() {
        if !PROGRESS_CHARS.contains(character) {
            return false;
        }
    }
    true
}

fn is_error(line: &str) -> bool {
    let lower = line.to_lowercase();
    for word in ERROR_WORDS {
        if lower.contains(word) {
            return true;
        }
    }
    false
}

/// Why `container` stopped, its status as docker listed it.
pub fn why(container: &str, status: &str) -> Result<Stopped, String> {
    let log = crate::logs(container, TAIL_LINES)?;
    Ok(stopped_from(status, &log))
}

/// What a stop says, from its status and its log.
/// One that ended with 0 did what it was for (a migration, an import): no
/// reason to show.
pub fn stopped_from(status: &str, log: &str) -> Stopped {
    let exit_code = exit_code_of(status);
    if exit_code == Some(SUCCESS) {
        return Stopped { exit_code, lines: Vec::new() };
    }
    Stopped { exit_code, lines: reason_lines(log, REASON_LINES) }
}

const SUCCESS: i32 = 0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exit_code_is_read_from_docker_s_status() {
        assert_eq!(exit_code_of("Exited (1) 2 minutes ago"), Some(1));
        assert_eq!(exit_code_of("Exited (137) About an hour ago"), Some(137));
        assert_eq!(exit_code_of("Up 3 minutes"), None);
        assert_eq!(exit_code_of("Created"), None);
    }

    /// keycloak-realm imports its realm and ends: done, nothing went wrong.
    #[test]
    fn a_container_that_finished_its_work_has_no_reason() {
        let stopped = stopped_from("Exited (0) 30 seconds ago", "Importing file 'realm.json'\nkeycloak-config-cli ran in 00:01.795.\n");
        assert_eq!(stopped, Stopped { exit_code: Some(0), lines: Vec::new() });
        assert!(!stopped_from("Exited (1) now", "Error: no realm\n").lines.is_empty());
    }

    /// mbaas in a worktree without its ignored config.
    #[test]
    fn a_panic_is_the_reason_not_the_progress_before_it() {
        let log = "2026/12/31 08:35:35 create swagger.yaml at docs/swagger.yaml\n.+....+..+.....+++++*..+...\n-----\npanic: failed to initialize configuration: Config File \"config.localdev\" Not Found in \"[/root/.deitu]\"\n\ngoroutine 1 [running]:\nmain.main()\nexit status 2\n";
        let lines = reason_lines(log, REASON_LINES);
        assert_eq!(lines, ["panic: failed to initialize configuration: Config File \"config.localdev\" Not Found in \"[/root/.deitu]\""]);
    }

    /// A webphone whose install failed, restarted twice: each error once.
    #[test]
    fn repeated_errors_are_said_once_in_their_last_order() {
        let log = "yarn install v1.22.19\nerror entities@8.1.0: The engine \"node\" is incompatible with this module. Expected version \">=20.19.0\". Got \"18.18.0\"\nerror Found incompatible module.\ninfo Visit https://yarnpkg.com\n$ vite --port 3000 --host\n/bin/sh: 1: vite: not found\nerror Command failed with exit code 127.\nyarn install v1.22.19\nerror entities@8.1.0: The engine \"node\" is incompatible with this module. Expected version \">=20.19.0\". Got \"18.18.0\"\nerror Found incompatible module.\n/bin/sh: 1: vite: not found\nerror Command failed with exit code 127.\n";
        let lines = reason_lines(log, REASON_LINES);
        assert_eq!(lines, [
            "error entities@8.1.0: The engine \"node\" is incompatible with this module. Expected version \">=20.19.0\". Got \"18.18.0\"",
            "error Found incompatible module.",
            "/bin/sh: 1: vite: not found",
            "error Command failed with exit code 127.",
        ]);
    }

    #[test]
    fn without_an_error_line_the_last_lines_are_the_reason() {
        let log = "starting\nlistening on 3000\n....++++\nshutting down\n\n";
        assert_eq!(reason_lines(log, 2), ["listening on 3000", "shutting down"]);
    }

    #[test]
    fn only_the_most_recent_reasons_are_kept() {
        let log = "error a\nerror b\nerror c\n";
        assert_eq!(reason_lines(log, 2), ["error b", "error c"]);
    }
}
