//! Tauri runs a plain `#[tauri::command] fn` on the main thread: while it
//! waits on a process, the network or a key derivation, the whole window is
//! frozen, typing in a terminal included. These commands do that, so they are
//! declared `#[tauri::command(async)]` (or `async fn`) and run off it.

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// Commands that wait on git, gh, docker, tailscale, a process scan or a
    /// key derivation.
    const WAITING: [&str; 37] = [
        "review_moved_on",
        "review_is_repo",
        "review_pr_threads",
        "review_pr_thread_resolve",
        "review_checkpoints_list",
        "review_checkpoint_delete",
        "tailscale_detect",
        "app_memory_usage",
        "vault_setup",
        "vault_unlock",
        "vault_verify_password",
        "db_columns",
        "db_docker_list_mongo",
        "db_docker_mongo_collections",
        "db_docker_mongo_docs",
        "db_docker_mongo_query",
        "db_docker_mongo_refs",
        "db_docker_list_mysql",
        "db_docker_mysql_tables",
        "db_docker_mysql_rows",
        "db_docker_mysql_query",
        "db_docker_mysql_fks",
        "db_docker_mysql_pk",
        "db_docker_pg_databases",
        "db_docker_pg_tables",
        "db_docker_pg_rows",
        "db_docker_pg_query",
        "db_docker_pg_fks",
        "db_docker_pg_pk",
        "db_docker_redis_dbs",
        "db_docker_redis_keys",
        "db_docker_redis_value",
        "db_docker_redis_set",
        "db_docker_redis_ttl",
        "db_docker_redis_command",
        "agent_resumable_session",
        "agent_resume_line",
    ];

    fn sources(dir: &Path, found: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                found.push(text);
            }
        }
    }

    /// Whether `name` is declared as a command the main thread would run;
    /// `None` when no command has that name.
    fn on_main_thread(texts: &[String], name: &str) -> Option<bool> {
        let declaration = format!("pub fn {name}(");
        for text in texts {
            let Some(at) = text.find(&declaration) else { continue };
            let before = &text[..at];
            let Some(attribute) = before.rfind("#[tauri::command") else { continue };
            return Some(before[attribute..].starts_with("#[tauri::command]"));
        }
        None
    }

    #[test]
    fn commands_that_wait_on_a_process_or_the_network_leave_the_main_thread() {
        let mut texts = Vec::new();
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut texts);
        let mut blocking = Vec::new();
        let mut missing = Vec::new();
        for name in WAITING {
            match on_main_thread(&texts, name) {
                Some(true) => blocking.push(name),
                Some(false) => {}
                None => missing.push(name),
            }
        }
        assert!(missing.is_empty(), "no such command: {missing:?}");
        assert!(blocking.is_empty(), "still on the main thread: {blocking:?}");
    }
}
