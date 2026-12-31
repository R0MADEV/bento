// The web panel opens the environments of the user's worktrees, served on this
// machine with development certificates (self-signed, a team CA, or ones
// macOS rejects for lacking a subjectAltName). For local addresses only, the
// panel accepts them as a developer would click through; any other host keeps
// the system's checks.

use bento_core::local_host::is_local_host;

/// Teaches a web panel webview to accept a local server's certificate: its
/// navigation delegate learns to answer TLS challenges, then is set again so
/// WebKit, which reads a delegate's methods when it is set, sees the answer.
///
/// Then it opens `url`, so its first page loads with all of it (a page created
/// before `mediaDevicesEnabled` never gets the microphone). Called from the
/// main thread, `with_webview` runs at once; `navigate` must not be called
/// from inside it, where it waits on a lock that is held.
#[cfg(target_os = "macos")]
pub fn prepare_and_open(webview: &tauri::Webview, url: tauri::Url) {
    let _ = webview.with_webview(|platform| mac::teach(platform.inner()));
    let _ = webview.navigate(url);
}

#[cfg(not(target_os = "macos"))]
pub fn prepare_and_open(webview: &tauri::Webview, url: tauri::Url) {
    let _ = webview.navigate(url);
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    use crate::app::webkit_mac::text;

    use objc::runtime::{class_addMethod, Class, Imp, Object, Sel};
    use objc::{class, msg_send, sel, sel_impl};

    const SERVER_TRUST: &str = "NSURLAuthenticationMethodServerTrust";
    // NSURLSessionAuthChallengeDisposition
    const USE_CREDENTIAL: isize = 0;
    const DEFAULT_HANDLING: isize = 1;

    // The ABI of an Objective-C block: its function is called with the block.
    #[repr(C)]
    struct Block {
        isa: *const c_void,
        flags: i32,
        reserved: i32,
        invoke: unsafe extern "C" fn(*mut Block, isize, *mut Object),
    }

    extern "C" fn on_challenge(
        _this: &Object,
        _cmd: Sel,
        _webview: *mut Object,
        challenge: *mut Object,
        handler: *mut Block,
    ) {
        unsafe {
            let space: *mut Object = msg_send![challenge, protectionSpace];
            let method: *mut Object = msg_send![space, authenticationMethod];
            let host: *mut Object = msg_send![space, host];
            let is_local_trust = text(method) == SERVER_TRUST && super::is_local_host(&text(host));
            if !is_local_trust {
                ((*handler).invoke)(handler, DEFAULT_HANDLING, null_mut());
                return;
            }
            let trust: *mut c_void = msg_send![space, serverTrust];
            let credential: *mut Object = msg_send![class!(NSURLCredential), credentialForTrust: trust];
            ((*handler).invoke)(handler, USE_CREDENTIAL, credential);
        }
    }

    pub fn teach(webview: *mut c_void) {
        let webview = webview as *mut Object;
        if webview.is_null() {
            return;
        }
        unsafe {
            let delegate: *mut Object = msg_send![webview, navigationDelegate];
            if delegate.is_null() {
                return;
            }
            let class = (*delegate).class();
            let selector = sel!(webView:didReceiveAuthenticationChallenge:completionHandler:);
            let first = class.instance_method(selector).is_none();
            if first {
                type Handler = extern "C" fn(&Object, Sel, *mut Object, *mut Object, *mut Block);
                let imp: Imp = std::mem::transmute::<Handler, Imp>(on_challenge as Handler);
                class_addMethod(class as *const Class as *mut Class, selector, imp, c"v@:@@@?".as_ptr());
            }
            let _: () = msg_send![webview, setNavigationDelegate: delegate];
            crate::app::web_inspector::allow_inspection(webview);
            crate::app::web_media::allow_media(webview);
        }
    }
}
