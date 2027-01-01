//! Starts a worktree's devcontainer as "Reopen in Container" would, with the
//! tool VS Code's extension carries (`vscode_cli`) and the configuration Bento
//! keeps outside the worktree (`prepare`): isolated from main, no file of the
//! project touched. VS Code then attaches to it.

use std::process::Command;

use serde::Serialize;

/// The devcontainer started: the container VS Code attaches to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub container_id: String,
    pub remote_folder: String,
}

/// The tool's answer: its last line is a JSON outcome; a failure brings the
/// reason its `log` gave, which the outcome leaves out.
pub fn parse_outcome(output: &str, log: &[String]) -> Result<Started, String> {
    let mut outcome: Option<serde_json::Value> = None;
    for line in output.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line.trim()) else { continue };
        if value.get("outcome").is_some() {
            outcome = Some(value);
        }
    }
    let outcome = outcome.ok_or("the devcontainer tool said nothing")?;
    let text = |key: &str| text_of(&outcome, key);
    if text("outcome") != SUCCESS {
        let Some(reason) = failure_reason(log) else { return Err(text("message")) };
        return Err(format!("{}\n{reason}", text("message")));
    }
    Ok(Started { container_id: text("containerId"), remote_folder: text("remoteWorkspaceFolder") })
}

// What the last failed command said on the tool's log before its exit code
// (`env file … not found`, a build step's error). The tool logs an exit code
// for the commands it expects to fail as well, so the last one counts.
fn failure_reason(log: &[String]) -> Option<String> {
    let mut said_last = None;
    let mut reason = None;
    for line in log {
        let said = without_stamp(line).trim();
        let failed = said.starts_with(EXIT_CODE);
        if failed && said_last.is_some() {
            reason = said_last.take();
        }
        if failed {
            continue;
        }
        if said.starts_with(START) {
            said_last = None;
            continue;
        }
        if said.is_empty() {
            continue;
        }
        said_last = Some(said.to_string());
    }
    reason
}

const EXIT_CODE: &str = "Exit code";
const START: &str = "Start:";

// A log line without the tool's `[2026-12-31T18:55:26.347Z] ` stamp.
fn without_stamp(line: &str) -> &str {
    let Some(rest) = line.strip_prefix('[') else { return line };
    let Some((_, said)) = rest.split_once("] ") else { return line };
    said
}

// A text field of the tool's outcome; empty when it has none.
fn text_of(outcome: &serde_json::Value, key: &str) -> String {
    let Some(value) = outcome.get(key) else { return String::new() };
    value.as_str().unwrap_or_default().to_string()
}

const SUCCESS: &str = "success";
/// A build writes its progress all along: this long without a word, the
/// tool is stuck, not slow.
const STALL: std::time::Duration = std::time::Duration::from_secs(10 * 60);
const PROJECT_KEY: &str = crate::environment::PROJECT_NAME_VAR;
const HOST_PREFIX: &str = crate::environment::HOST_PORT_PREFIX;

/// What the tool's compose runs with: the worktree's own project name (the
/// tool would name it after the folder, the same in two repos) and each
/// planned port as `BENTO_HOST_<container>`, for composes that use them.
pub fn up_env(worktree: &str, pairs: &[(u16, u16)]) -> Vec<(String, String)> {
    let mut env = vec![(PROJECT_KEY.to_string(), bento_core::worktree_names::compose_project(worktree))];
    for (container, host) in pairs {
        env.push((format!("{HOST_PREFIX}{container}"), host.to_string()));
    }
    env
}

/// What the tool is told: start the worktree with Bento's configuration,
/// and, when some service does not run the plan (`applied`), make its
/// container anew. The tool then brings the stack up again, and compose
/// makes anew only the services whose configuration changed.
pub fn up_args(worktree: &str, config: &str, pending: &[String]) -> Vec<String> {
    let mut args = vec!["up".to_string(), "--workspace-folder".into(), worktree.into(), "--override-config".into(), config.into()];
    if !pending.is_empty() {
        args.push(REMOVE_EXISTING.into());
    }
    args
}

const REMOVE_EXISTING: &str = "--remove-existing-container";

/// Starts the devcontainer of the worktree at `worktree`, prepared already,
/// running the plan Bento has for it now.
pub fn up(worktree: &str) -> Result<Started, String> {
    if !crate::isolate::is_linked_worktree(worktree) {
        return Err(crate::errors::DockerError::MainCheckout.into());
    }
    let cli = super::vscode_cli::find().ok_or(crate::errors::DockerError::NoDevcontainerCli.as_str())?;
    let config = crate::stack_files::devcontainer_config(worktree).filter(|file| file.is_file()).ok_or("devcontainer-not-prepared")?;
    let plan = crate::stack_files::devcontainer_plan_text(worktree).unwrap_or_default();
    let mut command = Command::new(&cli.runtime);
    if cli.electron {
        command.env("ELECTRON_RUN_AS_NODE", "1");
    }
    let pending = super::applied::pending(worktree);
    command.arg(&cli.script).args(up_args(worktree, &config.to_string_lossy(), &pending));
    command.envs(up_env(worktree, &super::prepare::plan_pairs(&plan)));
    let watched = super::watched::run_watched(command, STALL)?;
    let started = parse_outcome(&watched.output, &watched.log);
    let Err(error) = started else { return started };
    let why = start_errors(&inspected_states(worktree));
    if why.is_empty() {
        return Err(error);
    }
    Err(format!("{error}\n{}", why.join("\n")))
}

// `<name> <error>` of each of the worktree's containers, as `docker inspect`
// says it.
fn inspected_states(worktree: &str) -> String {
    let mut args = vec!["inspect".to_string(), "-f".into(), STATE_FORMAT.into()];
    for container in crate::task_containers(worktree, &crate::list()) {
        args.push(container.id);
    }
    if args.len() == 3 {
        return String::new();
    }
    let mut refs = Vec::with_capacity(args.len());
    for arg in &args {
        refs.push(arg.as_str());
    }
    crate::docker_output(&refs).unwrap_or_default()
}

const STATE_FORMAT: &str = "{{.Name}} {{.State.Error}}";

/// What Docker says kept each container from starting (`name: error`), from
/// `docker inspect` lines of `/name error`: compose's own error is not on
/// the tool's log, the container keeps it.
pub fn start_errors(inspected: &str) -> Vec<String> {
    let mut errors = Vec::new();
    for line in inspected.lines() {
        let Some((name, error)) = line.split_once(' ') else { continue };
        let error = error.trim();
        if error.is_empty() {
            continue;
        }
        errors.push(format!("{}: {error}", name.trim_start_matches('/')));
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_started_devcontainer_answers_its_container() {
        let output = "[1 ms] Start: Run\nsome log\n{\"outcome\":\"success\",\"containerId\":\"abc123\",\"remoteUser\":\"node\",\"remoteWorkspaceFolder\":\"/workspaces/app\"}\n";
        assert_eq!(parse_outcome(output, &[]), Ok(Started { container_id: "abc123".into(), remote_folder: "/workspaces/app".into() }));
    }

    #[test]
    fn a_devcontainer_behind_its_plan_is_made_anew_and_one_running_it_is_reused() {
        let plain = up_args("/w", "/b/c.json", &[]);
        assert_eq!(plain, ["up", "--workspace-folder", "/w", "--override-config", "/b/c.json"]);
        let behind = up_args("/w", "/b/c.json", &["app".to_string()]);
        assert_eq!(behind[..5], plain[..]);
        assert_eq!(behind[5], REMOVE_EXISTING);
    }

    #[test]
    fn a_failed_start_says_why() {
        let output = "{\"outcome\":\"error\",\"message\":\"Command failed: docker compose up\",\"description\":\"An error occurred\"}\n";
        assert_eq!(parse_outcome(output, &[]), Err("Command failed: docker compose up".into()));
        assert!(parse_outcome("", &[]).is_err());
    }

    /// Huygens: compose refused a missing `env_file`, and the tool's outcome
    /// only named the command; the reason was on its log.
    #[test]
    fn a_failed_start_brings_the_reason_from_the_tool_s_log() {
        let output = "{\"outcome\":\"error\",\"message\":\"Command failed: docker compose config\"}\n";
        let log: Vec<String> = [
            "[2026-12-31T18:55:26.269Z] Start: Run: docker compose config",
            "[2026-12-31T18:55:26.347Z] ",
            "[2026-12-31T18:55:26.347Z] env file /w/apps/mcp/.env not found: stat /w/apps/mcp/.env: no such file or directory",
            "",
            "[2026-12-31T18:55:26.347Z] Exit code 1",
            "Error: Command failed: docker compose config",
            "    at aa (/x/devContainersSpecCLI.js:485:889)",
        ]
        .map(String::from)
        .to_vec();
        let error = parse_outcome(output, &log).unwrap_err();
        assert_eq!(error, "Command failed: docker compose config\nenv file /w/apps/mcp/.env not found: stat /w/apps/mcp/.env: no such file or directory");
    }

    /// nexus: the tool logs an exit code for the commands it expects to fail
    /// too (an inspect of a container not made yet); the reason is the last.
    #[test]
    fn the_reason_is_the_one_of_the_last_failed_command() {
        let output = "{\"outcome\":\"error\",\"message\":\"Command failed: docker compose up\"}\n";
        let log: Vec<String> = [
            "[t] Start: Run: docker inspect --type container nexus-app",
            "[t] Error: No such object: nexus-app",
            "[t] Exit code 1",
            "[t] Start: Run: docker compose up -d",
            "[t] Error response from daemon: driver failed programming external connectivity: port is already allocated",
            "[t] Exit code 1",
        ]
        .map(String::from)
        .to_vec();
        let error = parse_outcome(output, &log).unwrap_err();
        assert!(error.ends_with("port is already allocated"), "{error}");
    }

    /// ZetesisPortal: compose's own error is not on the tool's log; the
    /// container that could not start keeps it.
    #[test]
    fn a_container_that_could_not_start_says_why() {
        let inspected = "/wt-db \n/wt-traefik error mounting \"/a\" to rootfs at \"/b\": read-only file system\n";
        assert_eq!(start_errors(inspected), ["wt-traefik: error mounting \"/a\" to rootfs at \"/b\": read-only file system"]);
    }

    #[test]
    fn the_tool_s_compose_runs_as_the_worktree_s_own_project_with_its_ports() {
        let env = up_env("/x/aps.worktrees/feat-login", &[(8080, 20105)]);
        assert!(env.contains(&("COMPOSE_PROJECT_NAME".to_string(), "aps-feat-login".to_string())), "{env:?}");
        assert!(env.contains(&("BENTO_HOST_8080".to_string(), "20105".to_string())), "{env:?}");
    }
}
