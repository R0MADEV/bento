//! The floating window a page of the web panel asks for (Document
//! Picture-in-Picture, `src/core/web/pictureInPicture.js`).

/// What the page's shim opens for its floating window.
pub const FLOATING_URL: &str = "about:blank#bento-pip";

use std::sync::atomic::{AtomicU32, Ordering};

use tauri::webview::NewWindowFeatures;
use tauri::{AppHandle, LogicalPosition, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

// Room left to the screen's right edge and above the Dock.
const MARGIN_RIGHT: f64 = 24.0;
const MARGIN_BOTTOM: f64 = 96.0;
const DEFAULT_SIZE: f64 = 300.0;

static OPENED: AtomicU32 = AtomicU32::new(0);

/// Whether a page's new window is its floating window, not a page to open
/// as a tab.
pub fn is_floating_request(url: &tauri::Url) -> bool {
    url.as_str() == FLOATING_URL || url.as_str() == FLOATING_URL_ENCODED
}

// How WebKit hands the request over: with its `#` percent-encoded.
const FLOATING_URL_ENCODED: &str = "about:blank%23bento-pip";

/// The floating window: on top of every other one, on every desktop, in the
/// screen's bottom right corner, without taking the focus. It shares the
/// page's webview configuration (`features`), which is what lets the page
/// draw in it.
pub fn open_floating<R: Runtime>(app: &AppHandle<R>, opener: &str, features: NewWindowFeatures) -> Option<WebviewWindow<R>> {
    let label = format!("{opener}-pip-{}", OPENED.fetch_add(1, Ordering::Relaxed));
    let blank = "about:blank".parse().ok()?;
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(blank))
        .window_features(features)
        .title("Bento")
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .focused(false)
        .build()
        .ok()?;
    // Placed once WebKit's request has returned: calls into the window from
    // inside it could wait on locks the request holds.
    let placed = window.clone();
    std::thread::spawn(move || to_corner(&placed));
    Some(window)
}

fn to_corner<R: Runtime>(window: &WebviewWindow<R>) {
    let Ok(Some(monitor)) = window.current_monitor() else { return };
    let scale = monitor.scale_factor();
    let screen = monitor.size().to_logical::<f64>(scale);
    let origin = monitor.position().to_logical::<f64>(scale);
    let size = window.outer_size().map(|size| size.to_logical::<f64>(scale));
    let (width, height) = size.map_or((DEFAULT_SIZE, DEFAULT_SIZE), |size| (size.width, size.height));
    let x = origin.x + screen.width - width - MARGIN_RIGHT;
    let y = origin.y + screen.height - height - MARGIN_BOTTOM;
    let _ = window.set_position(LogicalPosition::new(x, y));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shims_request_is_the_floating_window() {
        assert!(is_floating_request(&FLOATING_URL.parse().unwrap()));
    }

    #[test]
    fn the_shims_request_is_known_as_webkit_hands_it_over_encoded() {
        assert!(is_floating_request(&"about:blank%23bento-pip".parse().unwrap()));
    }

    #[test]
    fn any_other_new_window_is_not() {
        for url in ["about:blank", "https://deitu-test.irontec.com/#bento-pip", "http://localhost:33100/brand/"] {
            assert!(!is_floating_request(&url.parse().unwrap()), "{url}");
        }
    }
}
