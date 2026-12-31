use super::*;

#[test]
fn bento_writes_the_override_compose_loads_on_its_own() {
    assert_eq!(own_file(false, "docker-compose.yml"), "docker-compose.override.yml");
    assert_eq!(own_file(false, "compose.yaml"), "compose.override.yaml");
    assert!(compose_env(&own_file(false, "compose.yaml"), "compose.yaml").is_empty());
}

#[test]
fn a_project_keeping_its_own_override_gets_bentos_file_beside_it() {
    assert_eq!(own_file(true, "compose.yaml"), BENTO_COMPOSE);
}

#[test]
fn compose_is_told_to_load_the_project_files_then_bentos_last() {
    assert_eq!(
        compose_env(BENTO_COMPOSE, "compose.yaml"),
        vec![
            ("COMPOSE_FILE".to_string(), "compose.yaml;compose.override.yaml;docker-compose.bento.yml".to_string()),
            ("COMPOSE_PATH_SEPARATOR".to_string(), ";".to_string()),
        ]
    );
}

#[test]
fn the_projects_compose_is_found_by_the_names_docker_looks_for_in_its_order() {
    assert_eq!(project_compose(|name| name == "docker-compose.yml"), Some("docker-compose.yml"));
    assert_eq!(project_compose(|name| name == "compose.yml" || name == "docker-compose.yml"), Some("compose.yml"));
    assert_eq!(project_compose(|_| true), Some("compose.yaml"));
    assert_eq!(project_compose(|_| false), None);
}

#[test]
fn each_compose_has_its_own_override_name() {
    assert_eq!(override_of("compose.yaml"), "compose.override.yaml");
    assert_eq!(override_of("compose.yml"), "compose.override.yml");
    assert_eq!(override_of("docker-compose.yaml"), "docker-compose.override.yaml");
    assert_eq!(override_of(".devcontainer/docker-compose.yml"), ".devcontainer/docker-compose.override.yml");
}

/// Bento's plan lives outside the worktree: compose loads the project's own
/// files and it last, from any folder of the worktree.
#[test]
fn a_plan_kept_outside_the_worktree_is_loaded_last() {
    let env = plan_env("/w/compose.yaml", Some("/w/compose.override.yaml"), "/h/stacks/w.yml");
    assert_eq!(env, vec![
        ("COMPOSE_FILE".to_string(), "/w/compose.yaml;/w/compose.override.yaml;/h/stacks/w.yml".to_string()),
        ("COMPOSE_PATH_SEPARATOR".to_string(), ";".to_string()),
    ]);
    assert_eq!(plan_env("/w/compose.yaml", None, "/h/p.yml")[0].1, "/w/compose.yaml;/h/p.yml");
}
