//! The application's shell: menu, settings, window, system metrics and the
//! embedded web panel. None of this is a product domain; it is what makes the
//! app an app.

#[cfg(target_os = "macos")]
pub mod global_hotkey;
pub mod menu;
pub mod settings;
pub mod system_metrics;
pub mod traffic_lights;
pub mod local_tls;
pub mod web_panel;
pub mod web_inspector;
pub mod web_media;
#[cfg(target_os = "macos")]
pub mod webkit_mac;
pub mod web_floating;
pub mod web_sessions;
pub mod frame_trace;
pub mod window_fit;
pub mod window_prefs;
pub mod workspace_io;

// The E2E runner checks this before touching UI state. This prevents an
// accidentally supplied production binary from sharing the user's WebView data.
#[tauri::command]
pub fn app_identifier(app: tauri::AppHandle) -> String {
    app.config().identifier.clone()
}
