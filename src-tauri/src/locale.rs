//! The app's language, kept by `bento_core::locale` so the CLI shares it.

use bento_core::locale::{self, Locale};

/// The language saved, or None while nobody has chosen one.
#[tauri::command]
pub fn locale_get() -> Option<&'static str> {
    locale::saved().map(Locale::code)
}

#[tauri::command]
pub fn locale_set(locale: String) -> Result<(), String> {
    let chosen = Locale::parse(&locale).ok_or_else(|| format!("unknown language: {locale}"))?;
    locale::save(chosen)
}
