//! A worktree's devcontainer prepared without touching the project: the
//! `devcontainer.json` Bento starts it from is a copy in Bento's folder
//! (`stack_files::devcontainer_config`), the project's compose files absolute
//! in it and Bento's plan last. What an earlier Bento changed in the project
//! (its file wired into `devcontainer.json`, hidden with skip-worktree) is
//! given back as it was.

use std::path::Path;
use std::process::Command;

use super::isolate::BENTO_OVERRIDE;
use super::json_patch::{with_compose_last, without_entry};
use super::vscode_cli::with_compose_files;

const CONFIG_NAME: &str = "devcontainer.json";

/// Gives back the worktree's `devcontainer.json` as the project has it, when
/// an earlier Bento wired its own file into it.
pub fn give_back_config(worktree: &str, dir: &str) {
    let relative = format!("{dir}/{CONFIG_NAME}");
    let path = Path::new(worktree).join(&relative);
    let Ok(current) = std::fs::read_to_string(&path) else { return };
    if !current.contains(BENTO_OVERRIDE) {
        return;
    }
    let _ = Command::new("git").args(["update-index", "--no-skip-worktree", &relative]).current_dir(worktree).output();
    let committed = crate::isolate::committed(worktree, &relative);
    let restored = match committed {
        Some(original) if with_compose_last(&original, BENTO_OVERRIDE).as_deref() == Ok(current.as_str()) => original,
        _ => without_entry(&current, BENTO_OVERRIDE),
    };
    let _ = std::fs::write(&path, restored);
}

/// Writes the `devcontainer.json` Bento starts the devcontainer at `dir`
/// from: the project's, loading `files` (from the worktree's root) and then
/// `plan`.
pub fn write_config(worktree: &str, dir: &str, files: &[String], plan: &Path) -> Result<(), String> {
    let root = Path::new(worktree);
    let json = std::fs::read_to_string(root.join(dir).join(CONFIG_NAME)).map_err(|e| e.to_string())?;
    let mut absolute = Vec::new();
    for file in files {
        let path = root.join(file);
        let resolved = std::fs::canonicalize(&path).unwrap_or(path);
        absolute.push(resolved.to_string_lossy().into_owned());
    }
    absolute.push(plan.to_string_lossy().into_owned());
    let config = with_compose_files(&json, &absolute)?;
    let target = crate::stack_files::devcontainer_config(worktree).ok_or("no home folder for Bento's plans")?;
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    std::fs::write(target, config).map_err(|e| e.to_string())
}

/// `(container, host)` of every page a plan publishes.
pub fn plan_pairs(plan: &str) -> Vec<(u16, u16)> {
    let mut pairs = Vec::new();
    for (_, ports) in crate::isolate_ports::host_ports_by_service(plan) {
        for (host, container) in ports {
            pairs.push((container, host));
        }
    }
    pairs
}
