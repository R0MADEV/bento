//! The devcontainer tool VS Code's "Dev Containers" extension carries
//! (`devContainersSpecCLI.js`), run with VS Code itself as its runtime
//! (`ELECTRON_RUN_AS_NODE`): nothing to install for whoever already opens
//! devcontainers in VS Code. It starts a devcontainer exactly as "Reopen in
//! Container" does (features, lifecycle commands, user), from a
//! `devcontainer.json` Bento keeps outside the worktree.

use std::path::{Path, PathBuf};

/// The folder name of the extension, before its version.
const EXTENSION_PREFIX: &str = "ms-vscode-remote.remote-containers-";
/// Where the tool is inside the extension.
const CLI_SCRIPT: &str = "dist/spec-node/devContainersSpecCLI.js";
/// Where VS Code (and its Insiders build) keep extensions, from the home.
const EXTENSION_FOLDERS: [&str; 2] = [".vscode/extensions", ".vscode-insiders/extensions"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    /// What runs the script: VS Code's own binary, or a `node` on the PATH.
    pub runtime: PathBuf,
    /// Whether the runtime is VS Code's (it needs `ELECTRON_RUN_AS_NODE`).
    pub electron: bool,
    pub script: PathBuf,
}

/// The newest extension folder among `names`, by its version numbers.
pub fn newest_extension(names: &[String]) -> Option<String> {
    let mut newest: Option<(Vec<u64>, &String)> = None;
    for name in names {
        let Some(version) = name.strip_prefix(EXTENSION_PREFIX) else { continue };
        let numbers = version_numbers(version);
        let is_newer = newest.as_ref().is_none_or(|(best, _)| &numbers > best);
        if is_newer {
            newest = Some((numbers, name));
        }
    }
    newest.map(|(_, name)| name.clone())
}

// `0.491.0` → [0, 491, 0]; a part that is no number counts as 0.
fn version_numbers(version: &str) -> Vec<u64> {
    let mut numbers = Vec::new();
    for part in version.split('.') {
        numbers.push(part.parse().unwrap_or(0));
    }
    numbers
}

/// Where VS Code's binary is on each system, from the home folder `home`.
pub fn runtime_candidates(home: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for app in ["Visual Studio Code.app", "Visual Studio Code - Insiders.app"] {
        let binary = if app.contains("Insiders") { "Code - Insiders" } else { "Code" };
        candidates.push(Path::new("/Applications").join(app).join("Contents/MacOS").join(binary));
        candidates.push(home.join("Applications").join(app).join("Contents/MacOS").join(binary));
    }
    for linux in ["/usr/share/code/code", "/usr/lib/code/code", "/opt/visual-studio-code/code", "/snap/code/current/usr/share/code/code"] {
        candidates.push(PathBuf::from(linux));
    }
    candidates.push(home.join("AppData/Local/Programs/Microsoft VS Code/Code.exe"));
    candidates.push(PathBuf::from("C:/Program Files/Microsoft VS Code/Code.exe"));
    candidates
}

/// The tool, when this machine has VS Code's extension and a runtime for it.
pub fn find() -> Option<Cli> {
    let home = bento_core::home_dir()?;
    let script = newest_script(&home)?;
    for candidate in runtime_candidates(&home) {
        if candidate.is_file() {
            return Some(Cli { runtime: candidate, electron: true, script });
        }
    }
    let node = which("node")?;
    Some(Cli { runtime: node, electron: false, script })
}

fn newest_script(home: &Path) -> Option<PathBuf> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for folder in EXTENSION_FOLDERS {
        let Ok(entries) = std::fs::read_dir(home.join(folder)) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let script = entry.path().join(CLI_SCRIPT);
            if script.is_file() {
                found.push((name, script));
            }
        }
    }
    let mut names = Vec::new();
    for (name, _) in &found {
        names.push(name.clone());
    }
    let newest = newest_extension(&names)?;
    for (name, script) in found {
        if name == newest {
            return Some(script);
        }
    }
    None
}

fn which(program: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for folder in std::env::split_paths(&paths) {
        for name in [program.to_string(), format!("{program}.exe")] {
            let candidate = folder.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// `json` (a `devcontainer.json`, comments and all) with its
/// `dockerComposeFile` set to `files`: the copy Bento keeps outside the
/// worktree, its compose files absolute so it holds from anywhere.
pub fn with_compose_files(json: &str, files: &[String]) -> Result<String, String> {
    let start = json.find(COMPOSE_KEY).ok_or("dockerComposeFile not found")?;
    let after_key = start + COMPOSE_KEY.len();
    let colon = after_key + json[after_key..].find(':').ok_or("malformed dockerComposeFile")?;
    let value_start = colon + 1 + (json[colon + 1..].len() - json[colon + 1..].trim_start().len());
    let value_end = value_start + value_length(&json[value_start..]).ok_or("malformed dockerComposeFile")?;
    let mut quoted = Vec::new();
    for file in files {
        quoted.push(serde_json::to_string(file).map_err(|e| e.to_string())?);
    }
    Ok(format!("{}[{}]{}", &json[..value_start], quoted.join(", "), &json[value_end..]))
}

const COMPOSE_KEY: &str = "\"dockerComposeFile\"";

// How long the JSON string or list at the start of `value` is.
fn value_length(value: &str) -> Option<usize> {
    if value.starts_with('[') {
        let end = value.find(']')?;
        return Some(end + 1);
    }
    let rest = value.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(end + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_version_of_the_extension_is_the_one_used() {
        let names = vec![
            "ms-vscode-remote.remote-containers-0.491.0".to_string(),
            "ms-vscode-remote.remote-containers-0.1000.2".to_string(),
            "ms-python.python-2025.1.0".to_string(),
            "ms-vscode-remote.remote-containers-0.99.9".to_string(),
        ];
        assert_eq!(newest_extension(&names).as_deref(), Some("ms-vscode-remote.remote-containers-0.1000.2"));
        assert_eq!(newest_extension(&["other".to_string()]), None);
    }

    #[test]
    fn vs_code_is_looked_for_where_each_system_installs_it() {
        let candidates = runtime_candidates(Path::new("/home/me"));
        assert!(!candidates.is_empty());
        let mut texts = Vec::new();
        for candidate in &candidates {
            texts.push(candidate.to_string_lossy().to_string());
        }
        assert!(texts.iter().any(|text| text.contains("Visual Studio Code.app") || text.contains("code") || text.contains("Code.exe")), "{texts:?}");
    }

    #[test]
    fn the_compose_files_are_replaced_as_absolute_ones_keeping_the_rest() {
        let json = "{\n  // the stack\n  \"name\": \"app\",\n  \"dockerComposeFile\": [\"../docker-compose.yml\", \"extra.yml\"],\n  \"service\": \"web\",\n}";
        let files = vec!["/w/docker-compose.yml".to_string(), "/w/.devcontainer/extra.yml".to_string(), "/h/stacks/w.yml".to_string()];
        let out = with_compose_files(json, &files).unwrap();
        assert_eq!(out, "{\n  // the stack\n  \"name\": \"app\",\n  \"dockerComposeFile\": [\"/w/docker-compose.yml\", \"/w/.devcontainer/extra.yml\", \"/h/stacks/w.yml\"],\n  \"service\": \"web\",\n}");
        let single = with_compose_files("{\"dockerComposeFile\": \"docker-compose.yml\"}", &files[..1]).unwrap();
        assert_eq!(single, "{\"dockerComposeFile\": [\"/w/docker-compose.yml\"]}");
        assert!(with_compose_files("{\"image\": \"x\"}", &files).is_err());
    }
}
