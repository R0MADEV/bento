use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::webview::PageLoadEvent;
use tauri::{Emitter, LogicalPosition, LogicalSize, Manager, WebviewBuilder, WebviewUrl};

// Answers the custom properties WebKit leaves empty while a page's sheets are
// pending (see the script): injected before every page's own scripts.
const WEBKIT_CSS_VARS: &str = include_str!("../../../src/core/web/webkitCssVars.js");
// Gives a page the floating window Chromium would (see the script).
const PICTURE_IN_PICTURE: &str = include_str!("../../../src/core/web/pictureInPicture.js");

// The event the panel listens to so its URL bar, history and reload follow the
// page the user reached from inside the web.
pub const LOADED_EVENT: &str = "web-panel://loaded";
// The event for a page asking for a new window: the panel opens it as a tab.
pub const NEW_WINDOW_EVENT: &str = "web-panel://new-window";

// A webview's user-agent is fixed at creation, so we track it and recreate the
// webview when the requested UA changes (e.g. switching Chrome ↔ Safari per site).
// The same goes for its cookie store: a worktree's tab keeps its own.
struct Panel {
    webview: tauri::Webview,
    ua: Option<String>,
    session: Option<String>,
    // Whether Bento put its inspector away while the tab is off screen.
    inspector_put_away: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct WebPanelState {
    panels: Mutex<HashMap<String, Panel>>,
}

impl WebPanelState {
    /// Closes every tab whose data is a session in `paths` (its worktree
    /// gone), so its store can be removed.
    pub fn close_sessions(&self, paths: &[String]) {
        let mut panels = self.panels();
        let mut closing = Vec::new();
        for (id, panel) in panels.iter() {
            let is_gone = panel.session.as_ref().is_some_and(|session| paths.contains(session));
            if is_gone {
                closing.push(id.clone());
            }
        }
        for id in closing {
            if let Some(panel) = panels.remove(&id) {
                let _ = panel.webview.close();
            }
        }
    }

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

// The page a tab is created on, before Bento sets it up (see web_panel_navigate).
const BLANK: &str = "about:blank";

// Only a finished load says which page is shown; a started one may still redirect.
pub fn loaded_page(id: &str, event: PageLoadEvent, url: &tauri::Url) -> Option<LoadedPage> {
    if event != PageLoadEvent::Finished || url.as_str() == BLANK {
        return None;
    }
    Some(LoadedPage {
        id: id.to_string(),
        url: url.to_string(),
    })
}

pub use bento_core::web_sessions::{session_store, store_folder};


// WKWebView names a store by identifier (macOS 14+); WebView2 and WebKitGTK
// keep one per data folder.
fn with_session(
    builder: WebviewBuilder<tauri::Wry>,
    app: &tauri::AppHandle,
    session: Option<&str>,
) -> WebviewBuilder<tauri::Wry> {
    let Some(key) = session else {
        return builder;
    };
    let store = session_store(key);
    // Recorded, so its data goes with the worktree (`web_sessions_prune`).
    super::web_sessions::remember(app, &store, key);
    #[cfg(target_os = "macos")]
    {
        builder.data_store_identifier(store)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let Ok(base) = app.path().app_local_data_dir() else {
            return builder;
        };
        builder.data_directory(base.join(bento_core::web_sessions::SESSIONS_FOLDER).join(store_folder(&store)))
    }
}

/// What an address typed in the browser opens (`bento_core::web_url`).
#[tauri::command]
pub fn web_normalize_url(input: String) -> String {
    bento_core::web_url::normalize(&input)
}

/// The URL to act on: the loaded page, else the typed one (`bento_core::web_url`).
#[tauri::command]
pub fn web_target_url(loaded: String, typed: String) -> String {
    bento_core::web_url::target(&loaded, &typed)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct OpenedWindow {
    pub opener: String,
    pub url: String,
}

pub fn opened_window(opener: &str, url: &tauri::Url) -> OpenedWindow {
    OpenedWindow {
        opener: opener.to_string(),
        url: url.to_string(),
    }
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
    session: Option<String>,
    state: tauri::State<'_, WebPanelState>,
) -> Result<(), String> {
    let url_parsed = url.parse::<tauri::Url>().map_err(|e| e.to_string())?;
    let mut panels = state.panels();

    let same_engine = panels
        .get(&id)
        .is_some_and(|panel| panel.ua == user_agent && panel.session == session);
    if same_engine {
        let panel = &panels[&id];
        let _ = panel.webview.navigate(url_parsed);
        place(&panel.webview, rect_x, rect_y, width, height);
        let _ = panel.webview.show();
        return Ok(());
    }
    // UA or store changed — drop the old webview and recreate it.
    if let Some(old) = panels.remove(&id) {
        let _ = old.webview.close();
    }

    let window = app.get_window("main").ok_or("main window not found")?;
    let events = app.clone();
    let opener_events = app.clone();
    let opener = id.clone();
    // Created blank and set up (local certificates, the microphone) before its
    // first page, which then loads with all of it.
    let blank = BLANK.parse::<tauri::Url>().map_err(|e| e.to_string())?;
    let mut builder = WebviewBuilder::new(&id, WebviewUrl::External(blank)).on_page_load(
        move |webview, payload| {
            let Some(loaded) = loaded_page(webview.label(), payload.event(), payload.url()) else {
                return;
            };
            let _ = events.emit(LOADED_EVENT, loaded);
        },
    );
    // A page's new window (impersonation, target="_blank", window.open) is
    // never a native window: the panel opens it as a tab.
    builder = builder.on_new_window(move |url, features| {
        // Its floating window (Picture-in-Picture) is a window of its own.
        if super::web_floating::is_floating_request(&url) {
            let Some(window) = super::web_floating::open_floating(&opener_events, &opener, features) else {
                return tauri::webview::NewWindowResponse::Deny;
            };
            return tauri::webview::NewWindowResponse::Create { window };
        }
        let _ = opener_events.emit(NEW_WINDOW_EVENT, opened_window(&opener, &url));
        tauri::webview::NewWindowResponse::Deny
    });
    if let Some(ua) = &user_agent {
        builder = builder.user_agent(ua);
    }
    builder = builder.initialization_script(WEBKIT_CSS_VARS);
    builder = builder.initialization_script(PICTURE_IN_PICTURE);
    builder = with_session(builder, &app, session.as_deref());
    let webview = window
        .add_child(
            builder,
            LogicalPosition::new(rect_x, rect_y),
            LogicalSize::new(width, height),
        )
        .map_err(|e| e.to_string())?;
    super::local_tls::prepare_and_open(&webview, url_parsed);

    panels.insert(
        id,
        Panel {
            webview,
            ua: user_agent,
            session,
            inspector_put_away: Arc::new(AtomicBool::new(false)),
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

// Opens the inspector of the page a tab shows.
#[tauri::command]
pub fn web_panel_inspect(id: String, state: tauri::State<'_, WebPanelState>) -> Result<(), String> {
    let panels = state.panels();
    let Some(panel) = panels.get(&id) else {
        return Ok(());
    };
    super::web_inspector::open_inspector(&panel.webview);
    Ok(())
}

/// Tells a tab's page it is out of sight or seen again (`pictureInPicture.js`):
/// one in a call opens its floating window, and closes it on coming back. Run
/// as Bento's own script, it counts as the user's gesture for that window.
#[tauri::command]
pub fn web_panel_set_hidden(id: String, hidden: bool, state: tauri::State<'_, WebPanelState>) -> Result<(), String> {
    let panels = state.panels();
    let Some(panel) = panels.get(&id) else {
        return Ok(());
    };
    let _ = panel.webview.eval(format!("window.bentoPip && window.bentoPip.setHidden({hidden})"));
    Ok(())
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
    super::web_inspector::follow_inspector(&panel.webview, visible, panel.inspector_put_away.clone());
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
    fn the_blank_page_a_tab_starts_on_is_not_reported() {
        let url: tauri::Url = BLANK.parse().unwrap();
        assert_eq!(loaded_page("web-panel-1", PageLoadEvent::Finished, &url), None);
    }

    #[test]
    fn a_page_that_only_started_loading_is_not_reported() {
        let url: tauri::Url = "https://a.com/".parse().unwrap();
        assert_eq!(loaded_page("web-panel-1", PageLoadEvent::Started, &url), None);
    }
}

#[cfg(test)]
mod new_window_tests {
    use super::*;

    #[test]
    fn a_page_asking_for_a_new_window_is_reported_with_its_tab_and_url() {
        let url: tauri::Url = "http://localhost:33100/brand/?token=abc".parse().unwrap();
        assert_eq!(
            opened_window("web-panel-1-t1", &url),
            OpenedWindow { opener: "web-panel-1-t1".into(), url: "http://localhost:33100/brand/?token=abc".into() }
        );
    }
}

