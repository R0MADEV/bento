//! The application's shell: menu, settings, window, system metrics and the
//! embedded web panel. None of this is a product domain; it is what makes the
//! app an app.

#[cfg(target_os = "macos")]
pub mod global_hotkey;
pub mod menu;
pub mod settings;
pub mod system_metrics;
pub mod traffic_lights;
pub mod web_panel;
pub mod frame_trace;
pub mod window_fit;
pub mod window_prefs;
pub mod workspace_io;
