//! The browser data stores of worktrees on this platform: their records
//! and removal (`bento_core::web_sessions` decides whose they are).

use bento_core::web_sessions::{orphans, parse_records, records_text, store_bytes, with_record, SessionRecord};


// Where the records live: the app's own data folder.
fn records_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    use tauri::Manager;
    Some(app.path().app_local_data_dir().ok()?.join("web-sessions.json"))
}

fn read_records(app: &tauri::AppHandle) -> Vec<SessionRecord> {
    let Some(path) = records_path(app) else { return Vec::new() };
    parse_records(&std::fs::read_to_string(path).unwrap_or_default())
}

fn write_records(app: &tauri::AppHandle, records: &[SessionRecord]) {
    let Some(path) = records_path(app) else { return };
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(path, records_text(records));
}

/// Records that `path`'s tabs keep their data in `store`.
pub fn remember(app: &tauri::AppHandle, store: &[u8; 16], path: &str) {
    let records = read_records(app);
    let Some(updated) = with_record(&records, &crate::app::web_panel::store_folder(store), path) else { return };
    write_records(app, &updated);
}

/// Removes the browser data of every worktree no longer on disk (a task
/// deleted here, in the CLI or from the phone): its tabs are closed first,
/// then its store goes. How many were removed.
#[tauri::command]
pub fn web_sessions_prune(app: tauri::AppHandle, state: tauri::State<'_, crate::app::web_panel::WebPanelState>) -> usize {
    let records = read_records(&app);
    let (kept, gone) = orphans(&records, |path| std::path::Path::new(path).exists());
    if gone.is_empty() {
        return 0;
    }
    let mut paths = Vec::with_capacity(gone.len());
    for record in &gone {
        paths.push(record.path.clone());
    }
    state.close_sessions(&paths);
    for record in &gone {
        let Some(store) = store_bytes(&record.store) else { continue };
        remove_store(&app, store, &record.store);
    }
    write_records(&app, &kept);
    gone.len()
}

// WKWebView keeps a store by identifier (macOS 14+): WebKit removes it.
#[cfg(target_os = "macos")]
fn remove_store(app: &tauri::AppHandle, store: [u8; 16], _folder: &str) {
    let _ = app.run_on_main_thread(move || mac::remove_store(store));
}

// WebView2 and WebKitGTK keep a store in a folder of its own.
#[cfg(not(target_os = "macos"))]
fn remove_store(app: &tauri::AppHandle, _store: [u8; 16], folder: &str) {
    use tauri::Manager;
    let Ok(base) = app.path().app_local_data_dir() else { return };
    let _ = std::fs::remove_dir_all(base.join(bento_core::web_sessions::SESSIONS_FOLDER).join(folder));
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;

    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};

    pub fn remove_store(store: [u8; 16]) {
        unsafe {
            let data_store = class!(WKWebsiteDataStore);
            let can_remove: bool = msg_send![data_store, respondsToSelector: sel!(removeDataStoreForIdentifier:completionHandler:)];
            if !can_remove {
                return;
            }
            let uuid: *mut Object = msg_send![class!(NSUUID), alloc];
            let uuid: *mut Object = msg_send![uuid, initWithUUIDBytes: store.as_ptr()];
            if uuid.is_null() {
                return;
            }
            // WebKit calls it back with an error when the store is still in
            // use; there is nothing to do then but try on the next prune.
            let done = block2::RcBlock::new(|_error: *mut c_void| {});
            let handler = &*done as *const block2::Block<dyn Fn(*mut c_void)> as *const c_void;
            let _: () = msg_send![data_store, removeDataStoreForIdentifier: uuid completionHandler: handler];
            let _: () = msg_send![uuid, release];
        }
    }
}
