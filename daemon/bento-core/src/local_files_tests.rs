use super::*;
use std::fs;

fn entry(path: &str, bytes: u64) -> Ignored {
    Ignored { path: path.to_string(), bytes }
}

#[test]
fn a_small_ignored_file_is_copied() {
    let picked = plan(&[entry("mbaas/configs/config.localdev.yml", 900), entry(".env", 120)]);
    assert_eq!(picked.copy, ["mbaas/configs/config.localdev.yml", ".env"]);
    assert!(picked.clone.is_empty());
}

#[test]
fn a_dependency_folder_is_cloned_wherever_it_is() {
    let picked = plan(&[entry("uac/webphone/node_modules/", 0), entry("vendor/", 0), entry("web/bower_components/", 0)]);
    assert_eq!(picked.clone, ["uac/webphone/node_modules/", "vendor/", "web/bower_components/"]);
    assert!(picked.copy.is_empty());
}

/// A virtualenv runs main's interpreter path and its editable installs point
/// at main's code: a copy would run main, not the branch.
#[test]
fn a_python_virtualenv_is_the_worktree_s_to_make() {
    assert_eq!(plan(&[entry(".venv/", 0), entry("api/venv/", 0)]), Plan::default());
}

#[test]
fn builds_caches_and_other_folders_are_the_worktree_s_to_make() {
    let picked = plan(&[entry("dist/", 0), entry("target/", 0), entry(".cache/", 0)]);
    assert_eq!(picked, Plan::default());
}

#[test]
fn big_files_logs_and_the_machine_s_files_are_left() {
    let picked = plan(&[entry("dump.sql", MAX_FILE_BYTES + 1), entry("app.log", 10), entry(".DS_Store", 10), entry("a/.swp.swp", 1)]);
    assert_eq!(picked, Plan::default());
}

#[test]
fn what_bento_writes_in_a_checkout_is_each_worktree_s_own() {
    let picked = plan(&[entry("docker-compose.bento.yml", 10), entry(".bento/", 0), entry(".bento-review/", 0)]);
    assert_eq!(picked, Plan::default());
}

fn run(dir: &Path, args: &[&str]) {
    let status = Command::new("git").arg("-C").arg(dir).args(args).status().unwrap();
    assert!(status.success(), "git {args:?}");
}

struct Checkouts { main: PathBuf, worktree: PathBuf }

impl Drop for Checkouts {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.worktree);
        let _ = fs::remove_dir_all(&self.main);
    }
}

fn checkouts(name: &str) -> Checkouts {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let main = std::env::temp_dir().join(format!("bento-local-{name}-{}-{stamp}", std::process::id()));
    let worktree = main.with_file_name(format!("{}-task", main.file_name().unwrap().to_string_lossy()));
    fs::create_dir_all(main.join("configs")).unwrap();
    run(&main, &["init", "-q"]);
    run(&main, &["config", "user.email", "bento-tests@example.com"]);
    run(&main, &["config", "user.name", "Bento Tests"]);
    fs::write(main.join(".gitignore"), "configs/local.yml\nnode_modules/\n.env\n").unwrap();
    fs::write(main.join("configs/base.yml"), "base\n").unwrap();
    run(&main, &["add", "-A"]);
    run(&main, &["commit", "-qm", "base"]);
    fs::write(main.join("configs/local.yml"), "secret: 1\n").unwrap();
    fs::create_dir_all(main.join("node_modules/pkg")).unwrap();
    fs::write(main.join("node_modules/pkg/index.js"), "module.exports = 1\n").unwrap();
    run(&main, &["worktree", "add", "-q", "-b", "task", worktree.to_str().unwrap()]);
    Checkouts { main, worktree }
}

#[test]
fn a_new_worktree_gets_the_main_checkout_s_local_files_and_dependencies() {
    let repo = checkouts("bring");

    let brought = bring(repo.worktree.to_str().unwrap());

    assert!(brought.errors.is_empty(), "{:?}", brought.errors);
    assert_eq!(fs::read_to_string(repo.worktree.join("configs/local.yml")).unwrap(), "secret: 1\n");
    assert_eq!(fs::read_to_string(repo.worktree.join("node_modules/pkg/index.js")).unwrap(), "module.exports = 1\n");
}

#[test]
fn what_the_worktree_already_has_is_never_overwritten() {
    let repo = checkouts("keep");
    fs::write(repo.worktree.join("configs/local.yml"), "mine\n").unwrap();

    bring(repo.worktree.to_str().unwrap());

    assert_eq!(fs::read_to_string(repo.worktree.join("configs/local.yml")).unwrap(), "mine\n");
}

#[test]
fn an_env_file_holding_bento_s_ports_stays_where_it_is() {
    let repo = checkouts("ports");
    fs::write(repo.main.join(".env"), "BENTO_HOST_8080=18080\n").unwrap();

    bring(repo.worktree.to_str().unwrap());

    assert!(!repo.worktree.join(".env").exists());
}

#[test]
fn the_main_checkout_brings_nothing_to_itself() {
    let repo = checkouts("main");

    let brought = bring(repo.main.to_str().unwrap());

    assert!(brought.copied.is_empty() && brought.cloned.is_empty());
}

/// A compose file is the worktree's environment to plan, never main's copy:
/// main's override would carry main's ports and names into the worktree.
#[test]
fn compose_files_are_the_environment_s_to_plan() {
    let picked = plan(&[
        entry("docker-compose.override.yml", 10),
        entry("compose.override.yaml", 10),
        entry(".devcontainer/docker-compose.yml", 10),
        entry("docker-compose.local.yml", 10),
    ]);
    assert_eq!(picked, Plan::default());
}

/// Caches and compiled files are each checkout's to make: hundreds of
/// them were copied into every new worktree.
#[test]
fn caches_and_compiled_files_are_the_worktree_s_to_make() {
    let picked = plan(&[
        entry("app/.phpcs-cache", 10),
        entry("app/.phpunit.result.cache", 10),
        entry("backend/.mypy_cache/3.12/x.json", 10),
        entry("api/__pycache__/m.pyc", 10),
        entry("doc/locale/es/LC_MESSAGES/a.mo", 10),
        entry("web/.eslintcache", 10),
        entry("app/config/jwt/private.pem", 10),
    ]);
    assert_eq!(picked.copy, ["app/config/jwt/private.pem"]);
}
