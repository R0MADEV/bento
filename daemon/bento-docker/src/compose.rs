//! Docker Compose: bringing a project up and down, and reading from the file what
//! is needed to talk about it.

use std::process::Command;

use crate::docker_bin;

/// Starts a task's stack: `no-compose` when it has no docker-compose.yml (the
/// app then offers a devcontainer), the containers it no longer defines gone.
pub fn up_task(worktree: &str) -> Result<(), String> {
    let has_compose = std::path::Path::new(worktree).join("docker-compose.yml").exists();
    if !has_compose {
        return Err("no-compose".into());
    }
    run(worktree, &["compose", "up", "-d", "--remove-orphans"]).map(|_| ())
}

fn run(dir: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(docker_bin().ok_or("docker no encontrado")?)
        .current_dir(dir)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Stops a task's stack before its worktree goes, as the app does: a task
/// without a docker-compose.yml, or a machine without docker, has nothing
/// to stop; "no configuration file" means nothing was running.
pub fn down_task(worktree: &str) -> Result<(), String> {
    let has_compose = std::path::Path::new(worktree).join("docker-compose.yml").exists();
    if !has_compose || docker_bin().is_none() {
        return Ok(());
    }
    match run(worktree, &["compose", "down", "--remove-orphans"]) {
        Err(error) if !error.contains("no configuration file") => Err(error),
        _ => Ok(()),
    }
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

    #[test]
    fn a_task_without_compose_has_nothing_to_stop() {
        let dir = std::env::temp_dir().join(format!("bento-down-task-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(super::down_task(&dir.to_string_lossy()), Ok(()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
