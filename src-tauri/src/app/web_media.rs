//! A page may ask for the microphone and the camera (a webphone, a video
//! call): WKWebView hides `navigator.mediaDevices` unless the private
//! `mediaDevicesEnabled` preference is on. Each site is then asked about,
//! as a browser does: wry answers yes to every site without a word, so its
//! answer is replaced by WebKit's own prompt.

#[cfg(target_os = "macos")]
pub use mac::allow_media;

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;

    use objc::runtime::{class_getInstanceMethod, method_setImplementation, Imp, Method, Object, Sel};
    use objc::{msg_send, sel, sel_impl};

    use crate::app::webkit_mac::set_private_pref;

    // NSInteger WKPermissionDecision: WebKit's own prompt, per site.
    const PROMPT: isize = 0;

    // The ABI of the block WebKit hands a media-capture request.
    #[repr(C)]
    struct DecisionBlock {
        isa: *const c_void,
        flags: i32,
        reserved: i32,
        invoke: unsafe extern "C" fn(*mut DecisionBlock, isize),
    }

    pub unsafe fn allow_media(webview: *mut Object) {
        set_private_pref(webview, c"mediaDevicesEnabled");
        let delegate: *mut Object = msg_send![webview, UIDelegate];
        if delegate.is_null() {
            return;
        }
        let selector = sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:);
        let method = class_getInstanceMethod((*delegate).class(), selector);
        if method.is_null() {
            return;
        }
        type Handler = extern "C" fn(&Object, Sel, *mut Object, *mut Object, *mut Object, isize, *mut DecisionBlock);
        let imp: Imp = std::mem::transmute::<Handler, Imp>(on_media_request as Handler);
        method_setImplementation(method as *mut Method, imp);
    }

    extern "C" fn on_media_request(
        _delegate: &Object,
        _selector: Sel,
        _webview: *mut Object,
        _origin: *mut Object,
        _frame: *mut Object,
        _kind: isize,
        decide: *mut DecisionBlock,
    ) {
        if decide.is_null() {
            return;
        }
        unsafe { ((*decide).invoke)(decide, PROMPT) }
    }
}
