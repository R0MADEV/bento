//! Which compose a devcontainer runs, as its `devcontainer.json` says
//! (`dockerComposeFile`, a file or a list, relative to its folder, often
//! `../docker-compose.yml` at the repo's root), and whether it runs one at
//! all: a devcontainer of an image or a Dockerfile is one container VS Code
//! starts and forwards ports for itself, with no stack to keep apart.

/// The files of `dockerComposeFile`, in order, without Bento's own.
pub fn compose_files_of(json: &str, own: &str) -> Vec<String> {
    let Some(start) = json.find(COMPOSE_KEY) else { return Vec::new() };
    let rest = &json[start + COMPOSE_KEY.len()..];
    let Some(colon) = rest.find(':') else { return Vec::new() };
    let value = rest[colon + 1..].trim_start();
    let listed = match value.strip_prefix('[') {
        Some(list) => strings_in(&list[..list.find(']').unwrap_or(list.len())]),
        None => strings_in(first_string(value)),
    };
    let mut files = Vec::new();
    for file in listed {
        let name = file.rsplit('/').next().unwrap_or(&file);
        if name == own {
            continue;
        }
        files.push(file);
    }
    files
}

const COMPOSE_KEY: &str = "\"dockerComposeFile\"";

// The text of the first JSON string at the start of `value`, quotes included.
fn first_string(value: &str) -> &str {
    let Some(rest) = value.strip_prefix('"') else { return "" };
    match rest.find('"') {
        Some(end) => &value[..end + 2],
        None => "",
    }
}

// Every quoted string in `text`.
fn strings_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut parts = text.split('"');
    let _ = parts.next();
    while let Some(inside) = parts.next() {
        found.push(inside.to_string());
        let _ = parts.next();
    }
    found
}

/// `file` (relative to the devcontainer's folder `dir`) from the worktree's
/// root, `..` resolved; none when it leaves the worktree.
pub fn from_root(dir: &str, file: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in dir.split('/').chain(file.split('/')) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            parts.pop()?;
            continue;
        }
        parts.push(part);
    }
    Some(parts.join("/"))
}

/// The compose the devcontainer at `dir` runs, from the worktree's root: the
/// first file its `dockerComposeFile` lists (`listed`), else one under
/// Docker's names in its folder; none for an image's or a Dockerfile's.
pub fn devcontainer_compose(worktree: &str, dir: &str, listed: &[String]) -> Option<String> {
    let root = std::path::Path::new(worktree);
    if let Some(first) = listed.first() {
        return from_root(dir, first).filter(|relative| root.join(relative).is_file());
    }
    let folder = root.join(dir);
    let name = crate::environment::project_compose(|name| folder.join(name).is_file())?;
    Some(format!("{dir}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devcontainer::isolate::{isolate_devcontainer, BENTO_OVERRIDE};
    use crate::test_support::*;

    #[test]
    fn the_compose_files_are_read_as_a_file_or_a_list() {
        assert_eq!(compose_files_of("{\"dockerComposeFile\": \"../docker-compose.yml\"}", BENTO_OVERRIDE), ["../docker-compose.yml"]);
        let listed = "{\n  // the stack\n  \"dockerComposeFile\": [\"../compose.yaml\", \"extra.yml\", \"docker-compose.bento.yml\"],\n}";
        assert_eq!(compose_files_of(listed, BENTO_OVERRIDE), ["../compose.yaml", "extra.yml"]);
        assert!(compose_files_of("{\"image\": \"mcr.microsoft.com/devcontainers/base\"}", BENTO_OVERRIDE).is_empty());
    }

    #[test]
    fn a_file_up_from_the_devcontainer_is_read_from_the_root() {
        assert_eq!(from_root(".devcontainer", "../docker-compose.yml").as_deref(), Some("docker-compose.yml"));
        assert_eq!(from_root("tools/.devcontainer", "./compose.yaml").as_deref(), Some("tools/.devcontainer/compose.yaml"));
        assert_eq!(from_root(".devcontainer", "../../outside.yml"), None);
    }

    #[test]
    fn a_devcontainer_running_the_repo_s_root_compose_is_isolated() {
        let worktree = temporary_directory("dc-root-compose");
        init_linked_worktree(&worktree);
        std::fs::create_dir_all(worktree.join(".devcontainer")).unwrap();
        std::fs::write(worktree.join(".devcontainer/devcontainer.json"), "{\n  \"dockerComposeFile\": \"../docker-compose.yml\",\n  \"service\": \"web\"\n}").unwrap();
        std::fs::write(worktree.join("docker-compose.yml"), SAMPLE_NO_SUBNET).unwrap();

        let result = isolate_devcontainer(worktree.to_str().unwrap(), None, "project", None, false).unwrap();

        assert_eq!(result.urls.len(), 1, "{:?}", result.urls);
        assert!(crate::stack_files::devcontainer_plan(worktree.to_str().unwrap()).unwrap().is_file());
        assert!(!worktree.join(".devcontainer").join(BENTO_OVERRIDE).exists(), "nothing written into the project");
        crate::stack_files::forget(worktree.to_str().unwrap());
        let _ = std::fs::remove_dir_all(worktree);
    }

    #[test]
    fn a_devcontainer_of_an_image_has_no_stack_to_keep_apart() {
        let worktree = temporary_directory("dc-image");
        init_linked_worktree(&worktree);
        std::fs::create_dir_all(worktree.join(".devcontainer")).unwrap();
        std::fs::write(worktree.join(".devcontainer/devcontainer.json"), "{\"image\": \"mcr.microsoft.com/devcontainers/base\", \"forwardPorts\": [3000]}").unwrap();

        let result = isolate_devcontainer(worktree.to_str().unwrap(), None, "project", None, false).unwrap();

        assert!(result.urls.is_empty());
        assert!(!worktree.join(".devcontainer").join(BENTO_OVERRIDE).exists());
        let _ = std::fs::remove_dir_all(worktree);
    }
}
