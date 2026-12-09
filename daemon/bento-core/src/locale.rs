//! The language every Bento client speaks: Spanish or English, one choice
//! for the desktop, the CLI and whatever comes next. Kept in
//! `~/.config/bento/locale`; with none kept, the system's (`LANG`), English
//! when it says so and Spanish otherwise, as the desktop has always chosen.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    Es,
    En,
}

impl Locale {
    pub fn code(self) -> &'static str {
        match self {
            Locale::Es => "es",
            Locale::En => "en",
        }
    }

    /// "es" or "en"; anything else is not a language Bento speaks.
    pub fn parse(code: &str) -> Option<Locale> {
        match code.trim() {
            "es" => Some(Locale::Es),
            "en" => Some(Locale::En),
            _ => None,
        }
    }
}

/// The system's language: English when `lang` starts so, else Spanish.
pub fn from_lang(lang: Option<&str>) -> Locale {
    let is_english = lang.is_some_and(|lang| lang.to_lowercase().starts_with("en"));
    if is_english { Locale::En } else { Locale::Es }
}

fn file() -> Option<PathBuf> {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).ok()?;
    Some(PathBuf::from(home).join(".config").join("bento").join("locale"))
}

/// The language kept in `path`, if one is.
pub fn saved_in(path: &Path) -> Option<Locale> {
    Locale::parse(&std::fs::read_to_string(path).ok()?)
}

/// Keeps `locale` in `path`.
pub fn save_in(path: &Path, locale: Locale) -> Result<(), String> {
    crate::atomic::write(path, locale.code())
}

/// The language kept for every client, if one is.
pub fn saved() -> Option<Locale> {
    saved_in(&file()?)
}

/// Keeps `locale` for every client.
pub fn save(locale: Locale) -> Result<(), String> {
    let path = file().ok_or("no home dir")?;
    save_in(&path, locale)
}

/// The language to speak: the one kept, or the system's.
pub fn current() -> Locale {
    saved().unwrap_or_else(|| from_lang(std::env::var("LANG").ok().as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_language_is_english_only_when_it_says_so() {
        assert_eq!(from_lang(Some("en_US.UTF-8")), Locale::En);
        assert_eq!(from_lang(Some("EN")), Locale::En);
        assert_eq!(from_lang(Some("es_ES.UTF-8")), Locale::Es);
        assert_eq!(from_lang(Some("fr_FR")), Locale::Es);
        assert_eq!(from_lang(None), Locale::Es);
    }

    #[test]
    fn only_es_and_en_are_languages() {
        assert_eq!(Locale::parse(" en\n"), Some(Locale::En));
        assert_eq!(Locale::parse("es"), Some(Locale::Es));
        assert_eq!(Locale::parse("fr"), None);
    }

    #[test]
    fn a_kept_language_reads_back_and_nothing_kept_is_none() {
        let dir = std::env::temp_dir().join(format!("bento-locale-{}", std::process::id()));
        let path = dir.join("config").join("locale");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(saved_in(&path), None);
        save_in(&path, Locale::En).expect("saved");
        assert_eq!(saved_in(&path), Some(Locale::En));
        std::fs::write(&path, "klingon").expect("garbage");
        assert_eq!(saved_in(&path), None, "garbage is not a language");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
