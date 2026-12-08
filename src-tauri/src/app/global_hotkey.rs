//! System-wide hotkey that shows/hides Bento from any app.
//!
//! Registered straight through Carbon because `tauri-plugin-global-shortcut`
//! (global-hotkey 0.8) has no mapping for `kVK_ISO_Section`, the key under Esc
//! on ISO keyboards (º on Spanish layouts).

use std::ffi::c_void;
use std::sync::OnceLock;
use tauri::{AppHandle, Manager};

type OSStatus = i32;
type EventTargetRef = *mut c_void;
type EventHandlerRef = *mut c_void;
type EventHotKeyRef = *mut c_void;
type EventHandler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> OSStatus;

#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
struct EventHotKeyID {
    signature: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        target: EventTargetRef,
        handler: EventHandler,
        num_types: u32,
        types: *const EventTypeSpec,
        user_data: *mut c_void,
        out_ref: *mut EventHandlerRef,
    ) -> OSStatus;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyID,
        target: EventTargetRef,
        options: u32,
        out_ref: *mut EventHotKeyRef,
    ) -> OSStatus;
}

const K_VK_ISO_SECTION: u32 = 0x0a;
const NO_MODIFIERS: u32 = 0;
const K_EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const K_EVENT_HOT_KEY_PRESSED: u32 = 5;
const HOTKEY_SIGNATURE: u32 = u32::from_be_bytes(*b"bnto");

static APP: OnceLock<AppHandle> = OnceLock::new();

/// Must run on the main thread (Tauri's `setup` does).
pub fn register(app: &AppHandle) -> Result<(), String> {
    if APP.set(app.clone()).is_err() {
        return Ok(());
    }
    let pressed = EventTypeSpec {
        event_class: K_EVENT_CLASS_KEYBOARD,
        event_kind: K_EVENT_HOT_KEY_PRESSED,
    };
    let id = EventHotKeyID {
        signature: HOTKEY_SIGNATURE,
        id: 1,
    };
    let mut handler_ref: EventHandlerRef = std::ptr::null_mut();
    let mut hotkey_ref: EventHotKeyRef = std::ptr::null_mut();
    // SAFETY: plain Carbon calls with valid pointers; the handler and hotkey
    // live for the whole process, so their refs are never released.
    unsafe {
        let target = GetApplicationEventTarget();
        let status = InstallEventHandler(target, on_hotkey, 1, &pressed, std::ptr::null_mut(), &mut handler_ref);
        if status != 0 {
            return Err(format!("InstallEventHandler failed ({status})"));
        }
        let status = RegisterEventHotKey(K_VK_ISO_SECTION, NO_MODIFIERS, id, target, 0, &mut hotkey_ref);
        if status != 0 {
            return Err(format!("RegisterEventHotKey failed ({status}); another app may own the key"));
        }
    }
    Ok(())
}

extern "C" fn on_hotkey(_call: *mut c_void, _event: *mut c_void, _data: *mut c_void) -> OSStatus {
    if let Some(app) = APP.get() {
        toggle(app);
    }
    0
}

/// Homebrew's link to the CLI; apps launched from Finder have no shell PATH.
const OMNIWMCTL: &str = "/opt/homebrew/bin/omniwmctl";
const OMNIWM_SCRATCHPAD: &str = "1";
const BUNDLE_ID: &str = "com.romadev.bento";

fn toggle(app: &AppHandle) {
    let app = app.clone();
    // omniwmctl round-trips through a socket; keep it off the main thread.
    std::thread::spawn(move || {
        let handled_by_omniwm = toggle_with_omniwm(run_omniwmctl, || {
            let _ = app.show();
        });
        if !handled_by_omniwm {
            toggle_natively(&app);
        }
    });
}

/// Stdout of a successful omniwmctl call; None when it fails or is missing.
fn run_omniwmctl(args: &[&str]) -> Option<String> {
    let output = std::process::Command::new(OMNIWMCTL).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// Shows or hides Bento as an OmniWM scratchpad, so it appears on the active
/// workspace instead of switching to the one it was first opened on.
/// Returns false when OmniWM cannot do it (not running, IPC disabled).
fn toggle_with_omniwm(ctl: impl Fn(&[&str]) -> Option<String>, unhide: impl FnOnce()) -> bool {
    let toggle = ["command", "scratchpad", "toggle", OMNIWM_SCRATCHPAD];
    if ctl(&toggle).is_some() {
        return true;
    }
    // OmniWM forgets scratchpads on restart: assign Bento's window again.
    let query = ["query", "windows", "--bundle-id", BUNDLE_ID, "--fields", "id", "--format", "tsv"];
    let Some(listing) = ctl(&query) else {
        return false;
    };
    let Some(window_id) = first_window_id(&listing) else {
        return false;
    };
    if ctl(&["window", "assign-to-scratchpad", window_id, OMNIWM_SCRATCHPAD]).is_none() {
        return false;
    }
    // OmniWM cannot reveal a window whose app macOS has hidden.
    unhide();
    ctl(&toggle).is_some()
}

/// First data row's id in omniwmctl's TSV output (row 0 is the header).
fn first_window_id(listing: &str) -> Option<&str> {
    listing.lines().nth(1)?.split('\t').next().filter(|id| !id.is_empty())
}

fn toggle_natively(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let is_frontmost = window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false);
    if is_frontmost {
        let _ = app.hide();
        return;
    }
    let _ = app.show();
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const LISTING: &str = "ID\tPID\tAPP\nwin-1\t-\t-\n";

    /// Fake omniwmctl: answers each call from `respond` and records its arguments.
    fn fake_ctl<'a>(
        calls: &'a RefCell<Vec<String>>,
        respond: impl Fn(&str) -> Option<String> + 'a,
    ) -> impl Fn(&[&str]) -> Option<String> + 'a {
        move |args: &[&str]| {
            let joined = args.join(" ");
            calls.borrow_mut().push(joined.clone());
            respond(&joined)
        }
    }

    #[test]
    fn toggles_the_scratchpad_when_bento_is_already_in_it() {
        let calls = RefCell::new(Vec::new());
        let unhidden = Cell::new(false);
        let ctl = fake_ctl(&calls, |_| Some(String::new()));

        assert!(toggle_with_omniwm(ctl, || unhidden.set(true)));
        assert_eq!(*calls.borrow(), vec!["command scratchpad toggle 1"]);
        assert!(!unhidden.get());
    }

    #[test]
    fn reassigns_and_reveals_bento_when_omniwm_forgot_the_scratchpad() {
        let calls = RefCell::new(Vec::new());
        let unhidden = Cell::new(false);
        let toggles = Cell::new(0);
        let ctl = fake_ctl(&calls, |args| {
            if args.starts_with("query") {
                return Some(LISTING.to_string());
            }
            let is_toggle = args.starts_with("command scratchpad toggle");
            if !is_toggle {
                return Some(String::new());
            }
            toggles.set(toggles.get() + 1);
            (toggles.get() > 1).then(String::new)
        });

        assert!(toggle_with_omniwm(ctl, || unhidden.set(true)));
        assert!(calls.borrow().contains(&"window assign-to-scratchpad win-1 1".to_string()));
        assert_eq!(calls.borrow().last().unwrap(), "command scratchpad toggle 1");
        assert!(unhidden.get());
    }

    #[test]
    fn gives_up_when_omniwm_is_not_reachable() {
        let calls = RefCell::new(Vec::new());
        let unhidden = Cell::new(false);
        let ctl = fake_ctl(&calls, |_| None);

        assert!(!toggle_with_omniwm(ctl, || unhidden.set(true)));
        assert!(!unhidden.get());
    }

    #[test]
    fn gives_up_when_omniwm_does_not_see_a_bento_window() {
        let calls = RefCell::new(Vec::new());
        let ctl = fake_ctl(&calls, |args| args.starts_with("query").then(|| "ID\tPID\tAPP\n".to_string()));

        assert!(!toggle_with_omniwm(ctl, || {}));
        assert!(!calls.borrow().iter().any(|call| call.starts_with("window assign")));
    }
}
