//! The CLI in the user's language. Its text is written in Spanish, the
//! language Bento is made in, and `i18n/en.json` says each text in English:
//! `t("Hecho")` is "Done" when the language is English. Texts kept in
//! constants are marked with `n_` and translated where they are drawn. The
//! language is Bento's own (`bento_core::locale`), shared with the desktop.

use std::collections::HashMap;
use std::sync::OnceLock;

use bento_core::locale::Locale;

const ENGLISH: &str = include_str!("../i18n/en.json");

/// The English catalog: each Spanish text with its English one.
fn english() -> &'static HashMap<String, String> {
    static CATALOG: OnceLock<HashMap<String, String>> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(ENGLISH).unwrap_or_default())
}

/// The language spoken, read once. Tests speak Spanish: what they assert is
/// what the code says, whatever the machine running them prefers.
fn locale() -> Locale {
    static LOCALE: OnceLock<Locale> = OnceLock::new();
    *LOCALE.get_or_init(|| if cfg!(test) { Locale::Es } else { bento_core::locale::current() })
}

/// Marks a text to translate where a constant keeps it; it is translated
/// where it is drawn, with `t`.
pub(crate) const fn n_(text: &'static str) -> &'static str {
    text
}

/// `text` in `locale`; the Spanish text when the catalog lacks it.
pub(crate) fn t_in(locale: Locale, text: &str) -> &str {
    if locale == Locale::Es {
        return text;
    }
    english().get(text).map_or(text, String::as_str)
}

/// `text` in the user's language.
pub(crate) fn t(text: &str) -> &str {
    t_in(locale(), text)
}

/// `text` in the user's language with its `{name}` holes filled in.
pub(crate) fn tf(text: &str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut filled = t(text).to_string();
    for (name, value) in values {
        filled = filled.replace(&format!("{{{name}}}"), &value.to_string());
    }
    filled
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn spanish_is_the_text_itself_and_english_comes_from_the_catalog() {
        assert_eq!(t("Hecho"), "Hecho");
        assert_eq!(t_in(Locale::En, "Hecho"), "Done");
        assert_eq!(t_in(Locale::En, "algo que nadie tradujo"), "algo que nadie tradujo", "no translation, the text");
    }

    #[test]
    fn the_holes_are_filled_in() {
        assert_eq!(tf("✓ Creada {key}", &[("key", &"BEN-2")]), "✓ Creada BEN-2");
    }

    /// The texts the source marks: the literal right after `t(`, `tf(` or `n_(`.
    fn marked() -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut stack = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                stack.extend(std::fs::read_dir(&path).expect("dir").map(|entry| entry.expect("entry").path()));
                continue;
            }
            let is_this_file = path.ends_with("i18n.rs");
            if is_this_file || path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("source");
            found.extend(literals_after_marks(&source));
        }
        found
    }

    fn literals_after_marks(source: &str) -> Vec<String> {
        let mut texts = Vec::new();
        for mark in ["t(\"", "tf(\"", "n_(\""] {
            let mut rest = source;
            while let Some(at) = rest.find(mark) {
                let before = rest[..at].chars().last();
                let is_word_start = before.is_none_or(|c| !c.is_alphanumeric() && c != '_');
                rest = &rest[at + mark.len()..];
                let Some(text) = string_body(rest) else { continue };
                if is_word_start {
                    texts.push(text);
                }
            }
        }
        texts
    }

    /// The literal at the start of `rest`, unescaped, up to its closing quote.
    fn string_body(rest: &str) -> Option<String> {
        let mut text = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(text),
                '\\' => match chars.next()? {
                    'n' => text.push('\n'),
                    't' => text.push('\t'),
                    other => text.push(other),
                },
                c => text.push(c),
            }
        }
        None
    }

    #[test]
    fn every_marked_text_has_its_english_one_and_none_is_left_over() {
        let marked = marked();
        let catalog: BTreeSet<String> = english().keys().cloned().collect();
        let missing: Vec<_> = marked.difference(&catalog).collect();
        assert!(missing.is_empty(), "with no English in i18n/en.json: {missing:#?}");
        let unused: Vec<_> = catalog.difference(&marked).collect();
        assert!(unused.is_empty(), "in i18n/en.json but marked nowhere: {unused:#?}");
    }

    #[test]
    fn a_translation_keeps_its_holes() {
        for (spanish, english) in english() {
            assert_eq!(holes(spanish), holes(english), "{spanish} → {english}");
        }
    }

    /// Every `{hole` in the text, up to (not including) its closing brace.
    fn holes(text: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for (at, _) in text.match_indices('{') {
            found.insert(text[at..].split('}').next().unwrap_or_default().to_string());
        }
        found
    }
}
