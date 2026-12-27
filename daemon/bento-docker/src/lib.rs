//! What the Docker panel does without any interface: find the binary,
//! list containers, start them, stop them and read their logs.
//!
//! Shared by the desktop app, the daemon (phone) and the CLI: until
//! now it lived only inside the app.

pub use std::collections::HashMap;
pub use std::io::{BufRead, BufReader, Read};
pub use std::path::{Component, Path, PathBuf};
pub use std::process::{Child, Command, Stdio};

use serde::Serialize;

pub mod bin_cache;
pub mod compose;
pub mod compose_yaml;
pub mod devcontainer;
pub mod isolate;
pub mod log_filter;
pub mod log_follow;
pub mod port_probe;
pub mod subnet;
#[cfg(test)]
pub mod test_support;

/// A container as `docker ps` reports it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub ports: String,
    pub project: String,
}

impl Container {
    pub fn is_running(&self) -> bool {
        self.state == "running"
    }
}

/// A Docker Compose project and its containers.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct ProjectGroup {
    /// Empty for the containers of no project.
    pub project: String,
    pub containers: Vec<Container>,
}

/// The containers by their compose project, projects A→Z, the ones of no
/// project last: how every client lists them.
pub fn group_by_project(containers: &[Container]) -> Vec<ProjectGroup> {
    let mut groups: Vec<ProjectGroup> = Vec::new();
    for container in containers {
        match groups.iter_mut().find(|group| group.project == container.project) {
            Some(group) => group.containers.push(container.clone()),
            None => groups.push(ProjectGroup { project: container.project.clone(), containers: vec![container.clone()] }),
        }
    }
    groups.sort_by(|a, b| (a.project.is_empty(), a.project.to_lowercase()).cmp(&(b.project.is_empty(), b.project.to_lowercase())));
    groups
}

/// Whether the task at `path` has its stack up: a running container named
/// after its folder, as compose names them (`<folder>-<service>-1`). The
/// rule as the app always had it, prefix quirk included: `deitu` also
/// matches the containers of a `deitu-1646` folder.
pub fn task_is_running(path: &str, containers: &[Container]) -> bool {
    task_containers(path, containers).iter().any(Container::is_running)
}

/// The containers of the task at `path`: named after its folder.
pub fn task_containers(path: &str, containers: &[Container]) -> Vec<Container> {
    let folder = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    let prefix = format!("{folder}-");
    let is_its = |container: &&Container| !folder.is_empty() && container.name.starts_with(&prefix);
    containers.iter().filter(is_its).cloned().collect()
}

#[cfg(test)]
mod running_tests {
    use super::*;

    fn container(name: &str, state: &str) -> Container {
        Container { name: name.into(), state: state.into(), ..Container::default() }
    }

    #[test]
    fn containers_go_by_project_a_to_z_with_the_loose_ones_last() {
        let c = |name: &str, project: &str| Container { name: name.into(), project: project.into(), ..Container::default() };
        let groups = group_by_project(&[c("a", "zeta"), c("b", ""), c("d", "alpha"), c("e", "zeta")]);
        let read: Vec<(&str, Vec<&str>)> = groups.iter().map(|g| (g.project.as_str(), g.containers.iter().map(|c| c.name.as_str()).collect())).collect();
        assert_eq!(read, [("alpha", vec!["d"]), ("zeta", vec!["a", "e"]), ("", vec!["b"])]);
    }

    #[test]
    fn a_task_runs_while_a_container_named_after_its_folder_does() {
        let containers = [container("deitu-1646-app-1", "running"), container("deitu-996-app-1", "exited")];
        assert!(task_is_running("/r/deitu-1646/", &containers), "the trailing slash does not matter");
        assert!(!task_is_running("/r/deitu-996", &containers), "stopped");
        assert!(!task_is_running("/r/otra", &containers));
        assert!(task_is_running("/r/deitu", &containers), "the app's prefix quirk, kept");
        assert_eq!(task_containers("/r/deitu-996/", &containers), [container("deitu-996-app-1", "exited")], "stopped ones too");
    }
}

/// The format we ask the list in: one field per column, separated by
/// `|`, so we don't have to parse the table docker draws.
const PS_FORMAT: &str = "{{.ID}}|{{.Names}}|{{.Image}}|{{.State}}|{{.Status}}|{{.Ports}}|{{.Label \"com.docker.compose.project\"}}";

/// macOS doesn't pass the shell PATH to GUI apps, so a Homebrew docker
/// is invisible to the app even if it's installed. Resolved once
/// per process.
/// Runs something in a login shell, which is the only way to see the real
/// PATH from a GUI app on macOS.
pub fn login_shell_output(cmd: &str) -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let out = Command::new(shell).arg("-lc").arg(cmd).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Where docker is, looked for once (`bin_cache`).
pub fn docker_bin() -> Option<String> {
    static BIN: std::sync::OnceLock<bin_cache::BinCache> = std::sync::OnceLock::new();
    BIN.get_or_init(bin_cache::BinCache::default).get(std::time::Instant::now(), find_docker)
}

fn find_docker() -> Option<String> {
    let on_path = Command::new("docker")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if on_path {
        return Some("docker".into());
    }
    let path = login_shell_output("command -v docker")?.trim().to_string();
    if path.is_empty() { None } else { Some(path) }
}

pub fn docker_output(args: &[&str]) -> Option<String> {
    let out = Command::new(docker_bin()?).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Docker names and ids are alphanumeric plus `_-.`; anything else
/// is rejected before it reaches a command.
///
/// The leading dash matters: docker doesn't let a name start with `-`, and
/// neither do we, because `docker stop --volumes` stops nothing — it reads it as
/// an option.
pub fn is_safe_container(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Turns `docker ps` output into containers. Pure: without this, each
/// client parses the same text its own way.
pub fn parse_containers(raw: &str) -> Vec<Container> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut parts = line.split('|').map(str::trim);
            let mut next = || parts.next().unwrap_or("").to_string();
            Container {
                id: next(),
                name: next(),
                image: next(),
                state: next(),
                status: next(),
                ports: next(),
                project: next(),
            }
        })
        .collect()
}

/// Every container, running or not.
pub fn list() -> Vec<Container> {
    parse_containers(&docker_output(&["ps", "-a", "--format", PS_FORMAT]).unwrap_or_default())
}

/// Starts, stops or restarts a container. They're slow (restarting is stopping and
/// starting), so the caller decides which thread.
pub fn action(action: &str, id: &str) -> Result<(), String> {
    if !matches!(action, "start" | "stop" | "restart") {
        return Err(format!("acción inválida: {action}"));
    }
    if !is_safe_container(id) {
        return Err("contenedor inválido".into());
    }
    let out = Command::new(docker_bin().ok_or("docker no encontrado")?)
        .args([action, id])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}

/// Starts or stops a group of containers, a project's as a client shows them:
/// only those, which may be fewer than the project has. One that fails does
/// not stop the rest; the error names each one that did.
pub fn group_action(act: &str, names: &[String]) -> Result<(), String> {
    if !matches!(act, "start" | "stop") {
        return Err(format!("acción inválida: {act}"));
    }
    each(&left_to(act, names, &list()), |name| action(act, name))
}

/// The ones of `names` not there yet, by how they are now.
fn left_to(act: &str, names: &[String], containers: &[Container]) -> Vec<String> {
    let is_start = act == "start";
    let mut left = Vec::new();
    for container in containers {
        let is_left = container.is_running() != is_start && names.contains(&container.name);
        if !is_left {
            continue;
        }
        left.push(container.name.clone());
    }
    left
}

fn each(names: &[String], act: impl Fn(&str) -> Result<(), String>) -> Result<(), String> {
    let mut failed = Vec::new();
    for name in names {
        if let Err(why) = act(name) {
            failed.push(format!("{name}: {why}"));
        }
    }
    if failed.is_empty() {
        return Ok(());
    }
    Err(failed.join("\n"))
}

/// The last `tail` log lines. Docker writes to stdout and stderr, and
/// both are the container's log.
pub fn logs(id: &str, tail: u32) -> Result<String, String> {
    if !is_safe_container(id) {
        return Err("contenedor inválido".into());
    }
    let out = Command::new(docker_bin().ok_or("docker no encontrado")?)
        .args(["logs", "--tail", &tail.to_string(), id])
        .output()
        .map_err(|e| e.to_string())?;
    let mut combined = String::from_utf8_lossy(&out.stdout).to_string();
    combined.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(combined)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PS: &str = "abc123|web|nginx:latest|running|Up 2 hours|0.0.0.0:8080->80/tcp|mi-proyecto\ndef456|db|postgres:16|exited|Exited (0) 1 hour ago||mi-proyecto\n";

    #[test]
    fn each_column_lands_in_its_field() {
        let containers = parse_containers(PS);
        assert_eq!(containers.len(), 2);
        assert_eq!(containers[0].name, "web");
        assert_eq!(containers[0].image, "nginx:latest");
        assert_eq!(containers[0].ports, "0.0.0.0:8080->80/tcp");
        assert_eq!(containers[0].project, "mi-proyecto");
    }

    #[test]
    fn only_running_containers_count_as_running() {
        let containers = parse_containers(PS);
        assert!(containers[0].is_running());
        assert!(!containers[1].is_running());
    }

    #[test]
    fn a_container_without_ports_or_project_still_parses() {
        let containers = parse_containers("abc|solo|img|running|Up||\n");
        assert_eq!(containers[0].ports, "");
        assert_eq!(containers[0].project, "");
    }

    #[test]
    fn empty_output_is_no_containers() {
        assert!(parse_containers("").is_empty());
        assert!(parse_containers("\n  \n").is_empty());
    }

    #[test]
    fn a_container_name_cannot_smuggle_anything() {
        assert!(is_safe_container("mi-app_1.2"));
        assert!(!is_safe_container("mi app"));
        assert!(!is_safe_container("app;rm -rf /"));
        assert!(!is_safe_container("--volumes"));
        assert!(!is_safe_container(""));
    }

    #[test]
    fn only_the_three_lifecycle_actions_are_allowed() {
        // `rm` would delete the container: it doesn't go through here.
        assert!(action("rm", "web").is_err());
        assert!(action("exec", "web").is_err());
    }

    #[test]
    fn a_group_starts_what_is_stopped_and_stops_what_runs_of_what_was_shown() {
        let containers = parse_containers("1|web|i|running|||shop\n2|db|i|exited|||shop\n3|hidden|i|running|||shop\n");
        let shown = ["web".to_string(), "db".into()];
        assert_eq!(left_to("start", &shown, &containers), ["db"]);
        assert_eq!(left_to("stop", &shown, &containers), ["web"], "one the client did not show is left alone");
    }

    #[test]
    fn one_that_fails_does_not_stop_the_rest_and_is_told() {
        let tried = std::cell::RefCell::new(Vec::new());
        let result = each(&["a".to_string(), "b".into(), "c".into()], |name| {
            tried.borrow_mut().push(name.to_string());
            if name == "b" { Err("port taken".into()) } else { Ok(()) }
        });
        assert_eq!(*tried.borrow(), ["a", "b", "c"]);
        assert_eq!(result, Err("b: port taken".to_string()));
    }
}
