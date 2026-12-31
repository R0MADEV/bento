//! What the web panel's macOS code asks WKWebView alike: a private
//! preference turned on, its inspector, an Objective-C string's text.

use std::ffi::{c_char, CStr};

use objc::runtime::Object;
use objc::{class, msg_send, sel, sel_impl};

/// Turns on the private preference `key` of this webview's page. Its
/// `configuration` is a copy, but it shares the live preferences object.
pub unsafe fn set_private_pref(webview: *mut Object, key: &CStr) {
    let configuration: *mut Object = msg_send![webview, configuration];
    if configuration.is_null() {
        return;
    }
    let preferences: *mut Object = msg_send![configuration, preferences];
    if preferences.is_null() {
        return;
    }
    let yes: *mut Object = msg_send![class!(NSNumber), numberWithBool: true];
    let name: *mut Object = msg_send![class!(NSString), stringWithUTF8String: key.as_ptr()];
    let _: () = msg_send![preferences, setValue: yes forKey: name];
}

/// The webview's inspector, when its WebKit has one.
pub unsafe fn inspector_of(webview: *mut Object) -> Option<*mut Object> {
    let has_inspector: bool = msg_send![webview, respondsToSelector: sel!(_inspector)];
    if !has_inspector {
        return None;
    }
    let inspector: *mut Object = msg_send![webview, _inspector];
    if inspector.is_null() {
        return None;
    }
    Some(inspector)
}

/// An `NSString`'s text; empty for none.
pub unsafe fn text(string: *mut Object) -> String {
    if string.is_null() {
        return String::new();
    }
    let utf8: *const c_char = msg_send![string, UTF8String];
    if utf8.is_null() {
        return String::new();
    }
    CStr::from_ptr(utf8).to_string_lossy().into_owned()
}
