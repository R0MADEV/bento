//! Docker Compose: bringing a project up and down, and reading from the file what
//! is needed to talk about it.

use std::path::Path;
use std::process::Command;

use crate::docker_bin;

/// Starts a task's stack: `no-compose` when it has no compose file (the
/// app then offers a devcontainer), the containers it no longer defines gone.
pub fn up_task(worktree: &str) -> Result<(), String> {
    bento_core::local_files::bring(worktree);
    let Some(compose) = crate::isolate::task_compose(worktree) else {
        return Err(crate::errors::DockerError::NoCompose.into());
    };
    if Path::new(worktree).join(".git").is_file() {
        crate::isolate_resolved::seed_worktree_images(worktree, compose);
    }
    run(worktree, &["compose", "up", "-d", "--remove-orphans"]).map(|_| ())
}

fn run(dir: &str, args: &[&str]) -> Result<String, String> {
    // Bento's plan beside a project's own override is loaded too.
    let out = Command::new(docker_bin().ok_or("docker no encontrado")?)
        .current_dir(dir)
        .envs(crate::isolate::stack_env(dir))
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Stops a task's stack: a task without a docker-compose.yml, or a machine
/// without docker, has nothing to stop; "no configuration file" means
/// nothing was running. Its data stays.
pub fn down_task(worktree: &str) -> Result<(), String> {
    take_down(worktree, false)
}

/// Takes a task's stack away before its worktree goes: its containers, its
/// data (the volumes of its own compose project) and the images built or
/// tagged as its own. Main's, and images it shares, stay.
pub fn remove_task_stack(worktree: &str) -> Result<(), String> {
    let downed = take_down(worktree, true);
    if docker_bin().is_none() {
        return downed;
    }
    remove_own_volumes(worktree);
    let listed = crate::docker_output(&["image", "ls", "--format", IMAGE_FORMAT]).unwrap_or_default();
    let mut images = Vec::new();
    for line in listed.lines() {
        images.push(line.trim().to_string());
    }
    for image in own_images(worktree, &images) {
        let _ = crate::docker_output(&["image", "rm", &image]);
    }
    downed
}

const IMAGE_FORMAT: &str = "{{.Repository}}:{{.Tag}}";
const PROJECT_LABEL: &str = "label=com.docker.compose.project=";

fn take_down(worktree: &str, with_data: bool) -> Result<(), String> {
    if docker_bin().is_none() {
        return Ok(());
    }
    let has_compose = crate::isolate::task_compose(worktree).is_some();
    let mut downed = Ok(String::new());
    if has_compose {
        let mut args = vec!["compose", "down", "--remove-orphans"];
        if with_data {
            args.push(VOLUMES);
        }
        downed = run(worktree, &args);
        crate::gateway_docker::close_gateway(worktree);
    }
    // What is left of its project (a devcontainer's stack, which no compose
    // file of the task names) goes too: it would hold the task's folder.
    if let Some(args) = leftover_down(worktree, &crate::list(), with_data) {
        let mut refs = Vec::with_capacity(args.len());
        for arg in &args {
            refs.push(arg.as_str());
        }
        let _ = crate::docker_output(&refs);
    }
    match downed {
        Err(error) if !error.contains("no configuration file") => Err(error),
        _ => Ok(()),
    }
}

const VOLUMES: &str = "--volumes";

// The volumes of the task's own compose project still there (its stack
// gone already, say): the label names whose they are.
fn remove_own_volumes(worktree: &str) {
    let project = bento_core::worktree_names::compose_project(worktree);
    let filter = format!("{PROJECT_LABEL}{project}");
    let listed = crate::docker_output(&["volume", "ls", "-q", "--filter", &filter]).unwrap_or_default();
    for volume in listed.lines() {
        let volume = volume.trim();
        if volume.is_empty() {
            continue;
        }
        let _ = crate::docker_output(&["volume", "rm", volume]);
    }
}

/// `docker compose -p <project> down` for the task's own compose project,
/// when some container of it is still there (with its volumes when
/// `with_data`); none otherwise.
pub fn leftover_down(worktree: &str, containers: &[crate::Container], with_data: bool) -> Option<Vec<String>> {
    let project = bento_core::worktree_names::compose_project(worktree);
    let mut left = false;
    for container in containers {
        if container.project == project {
            left = true;
            break;
        }
    }
    if !left {
        return None;
    }
    let mut args = vec!["compose".to_string(), "-p".into(), project, "down".into(), "--remove-orphans".into()];
    if with_data {
        args.push(VOLUMES.into());
    }
    Some(args)
}

/// The images of `images` that are the task's own: named after its compose
/// project (`<project>-<service>`), as it builds or tags them. A tag of
/// main's image going leaves main's as it is.
pub fn own_images(worktree: &str, images: &[String]) -> Vec<String> {
    let prefix = format!("{}-", bento_core::worktree_names::compose_project(worktree));
    let mut own = Vec::new();
    for image in images {
        if image.starts_with(&prefix) {
            own.push(image.clone());
        }
    }
    own
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_task_without_compose_says_so_instead_of_starting_anything() {
        let dir = std::env::temp_dir().join(format!("bento-up-task-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(super::up_task(&dir.to_string_lossy()), Err("no-compose".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// PayloadAgents: a deleted task's devcontainer kept running (only a
    /// compose task's stack was stopped) and held its folder.
    #[test]
    fn a_task_s_containers_left_running_are_taken_down_by_its_project() {
        let project = bento_core::worktree_names::compose_project("/r/pa.worktrees/feat-x");
        let running = crate::Container { project: project.clone(), state: "running".into(), ..Default::default() };
        let other = crate::Container { project: "main".into(), state: "running".into(), ..Default::default() };
        assert_eq!(super::leftover_down("/r/pa.worktrees/feat-x", &[other.clone(), running.clone()], false), Some(vec!["compose".to_string(), "-p".into(), project.clone(), "down".into(), "--remove-orphans".into()]));
        let with_data = super::leftover_down("/r/pa.worktrees/feat-x", &[running], true).unwrap();
        assert_eq!(with_data.last().map(String::as_str), Some("--volumes"), "deleting it takes its data too");
        assert_eq!(super::leftover_down("/r/pa.worktrees/feat-x", &[other], false), None);
    }

    /// Deleting a task left its images on disk: the worktree's own go (its
    /// project's name first), never one it shares with main or pulled.
    #[test]
    fn a_deleted_task_s_own_images_go_and_shared_ones_stay() {
        let project = bento_core::worktree_names::compose_project("/r/zp.worktrees/feat-x");
        let images = [
            format!("{project}-keycloak:latest"),
            format!("{project}-app:latest"),
            "zp-keycloak:latest".to_string(),
            "postgres:17-alpine".to_string(),
            format!("{project}x-other:latest"),
        ];
        assert_eq!(super::own_images("/r/zp.worktrees/feat-x", &images), [images[0].clone(), images[1].clone()]);
    }

    #[test]
    fn a_task_without_compose_has_nothing_to_stop() {
        let dir = std::env::temp_dir().join(format!("bento-down-task-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(super::down_task(&dir.to_string_lossy()), Ok(()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
