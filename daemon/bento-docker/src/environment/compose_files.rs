//! Which compose files make a worktree's stack.
//!
//! A project names its compose any of the ways Docker looks for
//! (`compose.yaml`, …, `docker-compose.yml`), and Docker loads it with the
//! override of the same name (`compose.override.yaml`) on its own. Bento writes
//! its plan to that override, unless the project keeps an override of its own
//! (in git): then the project's stays as it is, Bento's goes beside it, and
//! compose is told to load the three, Bento's last.

/// Bento's own file, beside a project's own override.
pub const BENTO_COMPOSE: &str = "docker-compose.bento.yml";

/// The names Docker looks for a project's compose under, in its order.
pub const COMPOSE_NAMES: [&str; 4] = ["compose.yaml", "compose.yml", "docker-compose.yaml", "docker-compose.yml"];

// The same on every system (`:` would break Windows paths).
const SEPARATOR: &str = ";";

/// The project's compose: the first of Docker's names that `exists`.
pub fn project_compose(exists: impl Fn(&str) -> bool) -> Option<&'static str> {
    COMPOSE_NAMES.into_iter().find(|name| exists(name))
}

/// The override Docker loads with `compose` on its own
/// (`compose.yaml` → `compose.override.yaml`), in the same folder.
pub fn override_of(compose: &str) -> String {
    let Some((stem, extension)) = compose.rsplit_once('.') else { return format!("{compose}.override") };
    format!("{stem}.override.{extension}")
}

/// The file Bento writes the worktree's plan to.
pub fn own_file(project_keeps_override: bool, compose: &str) -> String {
    if project_keeps_override {
        return BENTO_COMPOSE.to_string();
    }
    override_of(compose)
}

/// What compose (Bento's runs, and the task's terminals) must be told to load
/// the worktree's stack: nothing when Bento's plan is in the override.
pub fn compose_env(own: &str, compose: &str) -> Vec<(String, String)> {
    if own != BENTO_COMPOSE {
        return Vec::new();
    }
    let files = [compose, &override_of(compose), BENTO_COMPOSE].join(SEPARATOR);
    vec![("COMPOSE_FILE".to_string(), files), ("COMPOSE_PATH_SEPARATOR".to_string(), SEPARATOR.to_string())]
}

/// What compose must load for a worktree whose plan Bento keeps at `plan`
/// (`stack_files`): the project's compose, its own override when it has
/// one, the plan last.
pub fn plan_env(compose: &str, project_override: Option<&str>, plan: &str) -> Vec<(String, String)> {
    let mut files = vec![compose];
    if let Some(project_override) = project_override {
        files.push(project_override);
    }
    files.push(plan);
    vec![("COMPOSE_FILE".to_string(), files.join(SEPARATOR)), ("COMPOSE_PATH_SEPARATOR".to_string(), SEPARATOR.to_string())]
}

#[cfg(test)]
#[path = "compose_files_tests.rs"]
mod tests;
