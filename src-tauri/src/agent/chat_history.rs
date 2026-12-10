//! Chat history commands. The logic lives in `bento_sessions`,
//! shared with the daemon and the CLI.

#[tauri::command]
pub fn chat_history_load() -> Result<String, String> {
    bento_sessions::chat_load()
}

#[tauri::command]
pub fn chat_history_save(content: String) -> Result<(), String> {
    bento_sessions::chat_save(&content)
}
