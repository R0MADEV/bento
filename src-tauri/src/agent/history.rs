//! Agent scrollback commands. The logic lives in
//! `bento_sessions`, shared with the daemon and the CLI.

#[tauri::command]
pub fn agent_history_load(scope: String) -> Result<String, String> {
    bento_sessions::history_load(&scope)
}

#[tauri::command]
pub fn agent_history_save(scope: String, content: String) -> Result<(), String> {
    bento_sessions::history_save(&scope, &content)
}

#[tauri::command]
pub fn agent_history_clear(scope: String) -> Result<(), String> {
    bento_sessions::history_clear(&scope)
}
