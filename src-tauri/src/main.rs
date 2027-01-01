#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
#![cfg_attr(test, allow(dead_code, unused_imports))]

mod agent;
mod app;
mod command_error;
mod commands;
mod db;
mod docker;
mod git;
mod jira;
mod locale;
mod http;
mod notes;
mod off_main_thread;
mod pty;
mod review;
mod scripts;
mod vault;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tauri::Manager;

#[cfg(not(test))]
fn main() {
    let context = tauri::generate_context!();
    #[cfg(all(feature = "e2e", target_os = "macos"))]
    let context = {
        let mut context = context;
        for window in &mut context.config_mut().app.windows {
            window.data_store_identifier = Some([
                183, 46, 91, 12, 231, 95, 74, 90, 166, 211, 22, 73, 194, 8, 117, 49,
            ]);
        }
        context
    };
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init());
    // The embedded WebDriver is test-only. Production bundles are built
    // without the `e2e` feature and expose no automation server.
    #[cfg(feature = "e2e")]
    let builder = builder.plugin(tauri_plugin_wdio_webdriver::init());
    builder
        .setup(|app| {
            // Terminals live in the bento-daemon; connect and forward its output.
            {
                let pty_manager = app.state::<Arc<pty::PtyManager>>().inner().clone();
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = pty_manager.connect(handle).await {
                        eprintln!("bento: bento-daemon not reachable ({error}); start it to use terminals");
                    }
                });
            }
            #[cfg(target_os = "macos")]
            app::menu::install_menu(app)?;
            #[cfg(target_os = "macos")]
            if let Err(error) = app::global_hotkey::register(app.handle()) {
                eprintln!("bento: global hotkey not registered ({error})");
            }
            if let Some(window) = app.get_webview_window("main") {
                let manager = app.state::<agent::AgentManager>().inner().clone();
                // The daemon is left running on close: the CLI and the phone
                // keep using its terminals, and the next launch reattaches.
                let closing = Arc::new(AtomicBool::new(false));
                let close_window = window.clone();
                let fit_window = window.clone();
                window.clone().on_window_event(move |event| {
                    // A display plugged in or removed can leave the window bigger
                    // than its screen; refit it when it changes screen or comes back.
                    let changed_screen_or_came_back = matches!(event, tauri::WindowEvent::ScaleFactorChanged { .. } | tauri::WindowEvent::Focused(true));
                    if changed_screen_or_came_back {
                        app::window_fit::keep_on_screen(&fit_window);
                    }
                    let tauri::WindowEvent::CloseRequested { api, .. } = event else { return };
                    if closing.swap(true, Ordering::SeqCst) {
                        return;
                    }
                    api.prevent_close();
                    let manager = manager.clone();
                    let window = close_window.clone();
                    tauri::async_runtime::spawn(async move {
                        agent::cancel_all(&manager).await;
                        let _ = window.close();
                    });
                });
            }
            Ok(())
        })
        .manage(Arc::new(pty::PtyManager::default()))
        .manage(agent::AgentManager::default())
        .manage(app::web_panel::WebPanelState::default())
        .manage(docker::LogStreams::default())
        .manage(app::system_metrics::SystemMetricsState::default())
        .manage(vault::VaultState(std::sync::Mutex::new(None)))
        .invoke_handler(commands::handler())
        .run(context)
        .expect("error while running tauri application");
}

// Unit tests exercise the command modules directly and do not need a desktop
// runtime or compiled frontend assets. Keeping this entry point asset-free
// makes `cargo test` work in a clean checkout before `npm run build`.
#[cfg(test)]
fn main() {}
