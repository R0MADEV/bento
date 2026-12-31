//! What a new worktree needs from the main checkout that git does not carry:
//! the files the project keeps out of git on purpose (a local config, an
//! `.env`) and its installed dependencies (`node_modules`, `vendor`…). A
//! worktree without them is a checkout whose stack does not start. Small
//! files are copied; dependency folders are cloned, which on APFS, btrfs/XFS
//! and ReFS costs no disk until either side changes, and is a plain copy
//! elsewhere. Nothing already in the worktree is ever overwritten.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Folders that hold what a project installed, worth having in a worktree.
/// Any other ignored folder (builds, caches, logs) is the worktree's to make,
/// and so is a Python virtualenv: it runs main's interpreter path and its
/// editable installs point at main's code.
const DEPENDENCY_DIRS: [&str; 3] = ["node_modules", "vendor", "bower_components"];
/// A file over this is data, not a config.
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Files that are the machine's or the editor's, never the project's.
const SKIPPED_NAMES: [&str; 2] = [".DS_Store", "Thumbs.db"];
/// Logs, runtime files and what a build compiles are each checkout's own.
const SKIPPED_EXTENSIONS: [&str; 9] = ["log", "pid", "swp", "tmp", "mo", "pyc", "pyo", "class", "o"];
/// A cache, whatever the tool (`.phpcs-cache`, `.mypy_cache/`,
/// `__pycache__/`, `.eslintcache`), is rebuilt by each checkout.
const CACHE_MARK: &str = "cache";
/// What Bento writes in a checkout is each worktree's own: its folders
/// (`.bento/`, `.bento-review/`), its compose override (`*.bento.yml`), an env
/// file holding its ports.
use crate::{BENTO_FOLDER, HOST_PORT_PREFIX as BENTO_ENV_KEY};
const BENTO_INFIX: &str = ".bento.";
/// How Docker's compose files start: each worktree's are planned by its
/// environment, never copied from main with main's ports and names.
const COMPOSE_PREFIXES: [&str; 2] = ["docker-compose", "compose."];

/// One entry git lists as ignored, from the checkout's root: folders end in `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ignored {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Files copied as they are.
    pub copy: Vec<String>,
    /// Dependency folders cloned whole.
    pub clone: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Brought {
    pub copied: Vec<String>,
    pub cloned: Vec<String>,
    pub errors: Vec<String>,
}

/// Which of the ignored entries a worktree gets.
pub fn plan(ignored: &[Ignored]) -> Plan {
    let mut picked = Plan::default();
    for entry in ignored {
        if is_bentos(&entry.path) {
            continue;
        }
        if let Some(folder) = entry.path.strip_suffix('/') {
            let is_dependency = DEPENDENCY_DIRS.contains(&base_name(folder));
            if is_dependency {
                picked.clone.push(entry.path.clone());
            }
            continue;
        }
        if is_wanted_file(entry) {
            picked.copy.push(entry.path.clone());
        }
    }
    picked
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_bentos(path: &str) -> bool {
    for part in path.split('/') {
        if part.starts_with(BENTO_FOLDER) || part.contains(BENTO_INFIX) {
            return true;
        }
    }
    false
}

fn is_compose(name: &str) -> bool {
    for prefix in COMPOSE_PREFIXES {
        if name.starts_with(prefix) {
            return true;
        }
    }
    false
}

fn is_cache(path: &str) -> bool {
    path.to_lowercase().contains(CACHE_MARK)
}

fn is_wanted_file(entry: &Ignored) -> bool {
    if entry.bytes > MAX_FILE_BYTES || is_cache(&entry.path) {
        return false;
    }
    let name = base_name(&entry.path);
    if SKIPPED_NAMES.contains(&name) || is_compose(name) {
        return false;
    }
    let Some(extension) = Path::new(name).extension() else { return true };
    !SKIPPED_EXTENSIONS.contains(&extension.to_string_lossy().as_ref())
}

/// Brings what `plan` picks from the main checkout of `worktree` into it.
/// The main checkout itself, or a folder outside git, gets nothing.
pub fn bring(worktree: &str) -> Brought {
    let mut brought = Brought::default();
    let target = Path::new(worktree);
    let Some(main) = main_checkout(target) else { return brought };
    let picked = plan(&ignored_in(&main));
    for path in picked.copy {
        let from = main.join(&path);
        let to = target.join(&path);
        if to.exists() || holds_bento_ports(&from) {
            continue;
        }
        match copy_file(&from, &to) {
            Ok(()) => brought.copied.push(path),
            Err(error) => brought.errors.push(format!("{path}: {error}")),
        }
    }
    for path in picked.clone {
        let folder = path.trim_end_matches('/');
        let to = target.join(folder);
        if to.exists() {
            continue;
        }
        match clone_tree(&main.join(folder), &to) {
            Ok(()) => brought.cloned.push(path),
            Err(error) => brought.errors.push(format!("{path}: {error}")),
        }
    }
    brought
}

/// The checkout git lists first, when `worktree` is another one of its repo.
fn main_checkout(worktree: &Path) -> Option<PathBuf> {
    let listed = git(worktree, &["worktree", "list", "--porcelain"])?;
    let first = listed.lines().next()?.strip_prefix("worktree ")?;
    let main = PathBuf::from(first.trim());
    let same = std::fs::canonicalize(&main).ok()? == std::fs::canonicalize(worktree).ok()?;
    match same {
        true => None,
        false => Some(main),
    }
}

/// What git ignores in `checkout`, a wholly ignored folder as one entry.
fn ignored_in(checkout: &Path) -> Vec<Ignored> {
    let Some(listed) = git(checkout, &["ls-files", "--others", "--ignored", "--exclude-standard", "--directory", "-z"]) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for path in listed.split('\0') {
        if path.is_empty() {
            continue;
        }
        let Ok(meta) = std::fs::metadata(checkout.join(path)) else { continue };
        let bytes = meta.len();
        entries.push(Ignored { path: path.to_string(), bytes });
    }
    entries
}

fn holds_bento_ports(file: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(file) else { return false };
    text.contains(BENTO_ENV_KEY)
}

fn copy_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to).map(|_| ())
}

/// A whole folder cloned in one call where the system can (APFS); a copy
/// file by file elsewhere, which Linux's copy already clones on btrfs/XFS.
fn clone_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if clone_whole(from, to) {
        return Ok(());
    }
    copy_tree(from, to)
}

#[cfg(target_os = "macos")]
fn clone_whole(from: &Path, to: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let (Ok(source), Ok(target)) = (CString::new(from.as_os_str().as_bytes()), CString::new(to.as_os_str().as_bytes())) else {
        return false;
    };
    // SAFETY: both paths are valid NUL-terminated strings for the call.
    unsafe { libc::clonefile(source.as_ptr(), target.as_ptr(), 0) == 0 }
}

#[cfg(not(target_os = "macos"))]
fn clone_whole(_from: &Path, _to: &Path) -> bool {
    false
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            copy_link(&source, &target)?;
            continue;
        }
        if kind.is_dir() {
            copy_tree(&source, &target)?;
            continue;
        }
        std::fs::copy(&source, &target)?;
    }
    Ok(())
}

/// Links inside dependencies (`node_modules/.bin`) stay links.
#[cfg(unix)]
fn copy_link(source: &Path, target: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(std::fs::read_link(source)?, target)
}

#[cfg(not(unix))]
fn copy_link(source: &Path, target: &Path) -> std::io::Result<()> {
    match std::fs::metadata(source)?.is_dir() {
        true => copy_tree(source, target),
        false => std::fs::copy(source, target).map(|_| ()),
    }
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git").arg("-C").arg(dir).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).to_string())
}

#[cfg(test)]
#[path = "local_files_tests.rs"]
mod tests;
