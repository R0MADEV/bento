use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use tauri::webview::PageLoadEvent;
use tauri::{Emitter, LogicalPosition, LogicalSize, Manager, WebviewBuilder, WebviewUrl};

// The event the panel listens to so its URL bar, history and reload follow the
// page the user reached from inside the web.
pub const LOADED_EVENT: &str = "web-panel://loaded";

// A webview's user-agent is fixed at creation, so we track it and recreate the
// webview when the requested UA changes (e.g. switching Chrome ↔ Safari per site).
struct Panel {
    webview: tauri::Webview,
    ua: Option<String>,
}

#[derive(Default)]
pub struct WebPanelState {
    panels: Mutex<HashMap<String, Panel>>,
}

impl WebPanelState {
    // A panic while holding the lock leaves the map intact, so keep using it
    // instead of failing every later command.
    fn panels(&self) -> MutexGuard<'_, HashMap<String, Panel>> {
        self.panels.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct LoadedPage {
    pub id: String,
    pub url: String,
}

// Only a finished load says which page is shown; a started one may still redirect.
pub fn loaded_page(id: &str, event: PageLoadEvent, url: &tauri::Url) -> Option<LoadedPage> {
    if event != PageLoadEvent::Finished {
        return None;
    }
    Some(LoadedPage {
        id: id.to_string(),
        url: url.to_string(),
    })
}

fn place(webview: &tauri::Webview, rect_x: f64, rect_y: f64, width: f64, height: f64) {
    let _ = webview.set_position(LogicalPosition::new(rect_x, rect_y));
    let _ = webview.set_size(LogicalSize::new(width, height));
}

// add_child embeds the webview inside the main window, positioned with
// window-relative coordinates — exactly what getBoundingClientRect() returns,
// so no screen-coordinate conversion is needed.
#[tauri::command]
pub fn web_panel_navigate(
    app: tauri::AppHandle,
    id: String,
    url: String,
    rect_x: f64,
    rect_y: f64,
    width: f64,
    height: f64,
    user_agent: Option<String>,
    state: tauri::State<'_, WebPanelState>,
) -> Result<(), String> {
    let url_parsed = url.parse::<tauri::Url>().map_err(|e| e.to_string())?;
    let mut panels = state.panels();

    let same_engine = panels.get(&id).is_some_and(|panel| panel.ua == user_agent);
    if same_engine {
        let panel = &panels[&id];
        let _ = panel.webview.navigate(url_parsed);
        place(&panel.webview, rect_x, rect_y, width, height);
        let _ = panel.webview.show();
        return Ok(());
    }
    // UA changed — drop the old webview and recreate it.
    if let Some(old) = panels.remove(&id) {
        let _ = old.webview.close();
    }

    let window = app.get_window("main").ok_or("main window not found")?;
    let events = app.clone();
    let mut builder = WebviewBuilder::new(&id, WebviewUrl::External(url_parsed)).on_page_load(
        move |webview, payload| {
            let Some(loaded) = loaded_page(webview.label(), payload.event(), payload.url()) else {
                return;
            };
            let _ = events.emit(LOADED_EVENT, loaded);
        },
    );
    if let Some(ua) = &user_agent {
        builder = builder.user_agent(ua);
    }
    let webview = window
        .add_child(
            builder,
            LogicalPosition::new(rect_x, rect_y),
            LogicalSize::new(width, height),
        )
        .map_err(|e| e.to_string())?;

    panels.insert(
        id,
        Panel {
            webview,
            ua: user_agent,
        },
    );
    Ok(())
}

// Reloads the page the user is on, not the one first typed.
#[tauri::command]
pub fn web_panel_reload(id: String, state: tauri::State<'_, WebPanelState>) -> Result<(), String> {
    let panels = state.panels();
    let Some(panel) = panels.get(&id) else {
        return Ok(());
    };
    panel.webview.reload().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn web_panel_set_bounds(
    id: String,
    rect_x: f64,
    rect_y: f64,
    width: f64,
    height: f64,
    state: tauri::State<'_, WebPanelState>,
) -> Result<(), String> {
    let panels = state.panels();
    let Some(panel) = panels.get(&id) else {
        return Ok(());
    };
    place(&panel.webview, rect_x, rect_y, width, height);
    Ok(())
}

#[tauri::command]
pub fn web_panel_set_visible(
    id: String,
    visible: bool,
    state: tauri::State<'_, WebPanelState>,
) -> Result<(), String> {
    let panels = state.panels();
    let Some(panel) = panels.get(&id) else {
        return Ok(());
    };
    let _ = if visible { panel.webview.show() } else { panel.webview.hide() };
    Ok(())
}

#[tauri::command]
pub fn web_panel_close(id: String, state: tauri::State<'_, WebPanelState>) -> Result<(), String> {
    let mut panels = state.panels();
    if let Some(panel) = panels.remove(&id) {
        let _ = panel.webview.close();
    }
    Ok(())
}

// Webviews live in this (Rust-owned) state for the whole process, so they survive
// a frontend reload as orphans. The frontend calls this on startup to clean them up.
#[tauri::command]
pub fn web_panel_close_all(state: tauri::State<'_, WebPanelState>) -> Result<(), String> {
    let mut panels = state.panels();
    for (_, panel) in panels.drain() {
        let _ = panel.webview.close();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::webview::PageLoadEvent;

    #[test]
    fn a_page_that_finished_loading_is_reported_with_its_panel_and_url() {
        let url: tauri::Url = "https://a.com/docs".parse().unwrap();
        let loaded = loaded_page("web-panel-1", PageLoadEvent::Finished, &url);
        assert_eq!(
            loaded,
            Some(LoadedPage {
                id: "web-panel-1".into(),
                url: "https://a.com/docs".into(),
            })
        );
    }

    #[test]
    fn a_page_that_only_started_loading_is_not_reported() {
        let url: tauri::Url = "https://a.com/".parse().unwrap();
        assert_eq!(loaded_page("web-panel-1", PageLoadEvent::Started, &url), None);
    }
}
