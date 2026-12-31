// The web panel's inspector opens in a window of its own (docked, WebKit would
// put it inside the panel's native view, where it does not show). That window
// belongs to the tab: it goes when the tab leaves the screen (another tab,
// another panel) and comes back with it, so it never inspects a page not shown.

/// Opens WebKit's inspector on a web panel webview (the same one Safari has).
/// Only this webview: Bento's own interface stays closed to it.
#[cfg(target_os = "macos")]
pub fn open_inspector(webview: &tauri::Webview) {
    let _ = webview.with_webview(|platform| mac::show_inspector(platform.inner()));
}

#[cfg(not(target_os = "macos"))]
pub fn open_inspector(_webview: &tauri::Webview) {}

/// Puts the inspector of a tab away while the tab is off screen.
#[cfg(target_os = "macos")]
pub fn follow_inspector(webview: &tauri::Webview, shown: bool, put_away: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    let _ = webview.with_webview(move |platform| mac::follow_inspector(platform.inner(), shown, &put_away));
}

#[cfg(not(target_os = "macos"))]
pub fn follow_inspector(_webview: &tauri::Webview, _shown: bool, _put_away: std::sync::Arc<std::sync::atomic::AtomicBool>) {}

#[cfg(target_os = "macos")]
pub use mac::allow_inspection;

#[derive(Debug, PartialEq, Eq)]
pub enum InspectorStep {
    Hide,
    Show,
    Keep,
}

/// What to do with a tab's inspector when the tab is `shown` or not: `open`
/// says whether its window is up now, `put_away` whether Bento hid it.
pub fn inspector_step(shown: bool, open: bool, put_away: bool) -> InspectorStep {
    if !shown && open {
        return InspectorStep::Hide;
    }
    if shown && put_away && !open {
        return InspectorStep::Show;
    }
    InspectorStep::Keep
}

/// Whether Bento keeps the inspector put away after `step`.
pub fn put_away_after(step: &InspectorStep, put_away: bool, shown: bool) -> bool {
    match step {
        InspectorStep::Hide => true,
        InspectorStep::Show => false,
        // Closed by the user while shown: nothing to bring back later.
        InspectorStep::Keep => put_away && !shown,
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};

    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};

    use super::{inspector_step, put_away_after, InspectorStep};
    use crate::app::webkit_mac::{inspector_of, set_private_pref};

    /// A developer's browser: right click → Inspect Element (the private
    /// `developerExtrasEnabled` wry sets with its `devtools` feature), and
    /// Safari's Develop menu (setInspectable, macOS 13.3+).
    pub unsafe fn allow_inspection(webview: *mut Object) {
        set_private_pref(webview, c"developerExtrasEnabled");
        let can_inspect: bool = msg_send![webview, respondsToSelector: sel!(setInspectable:)];
        if can_inspect {
            let _: () = msg_send![webview, setInspectable: true];
        }
    }

    // Puts a tab's inspector away when the tab leaves the screen and brings
    // it back with it (`inspector_step` decides).
    pub fn follow_inspector(webview: *mut c_void, shown: bool, put_away: &AtomicBool) {
        let webview = webview as *mut Object;
        if webview.is_null() {
            return;
        }
        unsafe {
            let Some(inspector) = inspector_of(webview) else { return };
            let can_tell: bool = msg_send![inspector, respondsToSelector: sel!(isVisible)];
            if !can_tell {
                return;
            }
            let open: bool = msg_send![inspector, isVisible];
            let was_put_away = put_away.load(Ordering::Relaxed);
            let step = inspector_step(shown, open, was_put_away);
            match step {
                InspectorStep::Hide => hide(inspector),
                InspectorStep::Show => show_inspector(webview as *mut c_void),
                InspectorStep::Keep => {}
            }
            put_away.store(put_away_after(&step, was_put_away, shown), Ordering::Relaxed);
        }
    }

    // `hide` keeps it connected (its console and selection stay); older
    // WebKit has only `close`.
    unsafe fn hide(inspector: *mut Object) {
        let can_hide: bool = msg_send![inspector, respondsToSelector: sel!(hide)];
        if can_hide {
            let _: () = msg_send![inspector, hide];
            return;
        }
        let _: () = msg_send![inspector, close];
    }

    // Shows WebKit's inspector in a window of its own: docked, WebKit would
    // put it inside the panel's native view, where it does not show. WebKit
    // ignores `show` unless the page allows developer tools, so they are
    // allowed here, for this webview only, when first asked for.
    pub fn show_inspector(webview: *mut c_void) {
        let webview = webview as *mut Object;
        if webview.is_null() {
            return;
        }
        unsafe {
            allow_inspection(webview);
            let Some(inspector) = inspector_of(webview) else { return };
            let _: () = msg_send![inspector, show];
            let can_detach: bool = msg_send![inspector, respondsToSelector: sel!(detach)];
            if can_detach {
                let _: () = msg_send![inspector, detach];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_inspector_goes_with_its_tab() {
        assert_eq!(inspector_step(false, true, false), InspectorStep::Hide);
        assert!(put_away_after(&InspectorStep::Hide, false, false));
    }

    #[test]
    fn it_comes_back_with_its_tab() {
        assert_eq!(inspector_step(true, false, true), InspectorStep::Show);
        assert!(!put_away_after(&InspectorStep::Show, true, true));
    }

    #[test]
    fn a_tab_never_inspected_opens_nothing() {
        assert_eq!(inspector_step(true, false, false), InspectorStep::Keep);
        assert_eq!(inspector_step(false, false, false), InspectorStep::Keep);
    }

    #[test]
    fn an_inspector_already_up_is_left_alone() {
        assert_eq!(inspector_step(true, true, false), InspectorStep::Keep);
    }

    #[test]
    fn a_tab_hidden_twice_still_brings_it_back_once() {
        assert_eq!(inspector_step(false, false, true), InspectorStep::Keep);
        assert!(put_away_after(&InspectorStep::Keep, true, false));
    }
}
