// The scripts in the folders the user points at, found by the core
// (`bento_core::scripts`) with the line that runs each.

#[tauri::command]
pub fn list_scripts(dirs: Vec<String>) -> Vec<bento_core::scripts::ScriptFile> {
    bento_core::scripts::list(&dirs)
}
