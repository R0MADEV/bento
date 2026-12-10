//! Highlighting of the code inside the diff.
//!
//! What each chunk is (keyword, string, comment…) is decided by the core
//! (`bento_syntax`), the same one that chunks the code the daemon sends to
//! the phone; here we only pick the color for each class, the desktop's.

use std::cell::RefCell;
use std::collections::HashMap;

use bento_syntax::TokenKind;
use ratatui::style::Color;

/// The code split into chunks with their color. A language the core doesn't
/// know comes out as one piece without color, which beats painting it wrong.
pub(in crate::tui) fn tokens(code: &str, path: &str) -> Vec<(Option<Color>, String)> {
    let key = (extension_of(path).to_string(), code.to_string());
    if let Some(known) = TOKENS.with(|memo| memo.borrow().get(&key).cloned()) {
        return known;
    }
    let tokens: Vec<_> = bento_syntax::tokens(code, path).into_iter().map(|token| (colour_of(token.kind), token.text)).collect();
    TOKENS.with(|memo| {
        let mut memo = memo.borrow_mut();
        if memo.len() >= MEMO_LINES {
            memo.clear();
        }
        memo.insert(key, tokens.clone());
    });
    tokens
}

/// Lines already highlighted, by extension and text. A diff is painted again
/// on every frame that shows it, and highlighting a line costs milliseconds.
type Memo = HashMap<(String, String), Vec<(Option<Color>, String)>>;
const MEMO_LINES: usize = 50_000;

thread_local! {
    static TOKENS: RefCell<Memo> = RefCell::new(HashMap::new());
}

fn extension_of(path: &str) -> &str {
    path.rsplit_once('.').map(|(_, extension)| extension).unwrap_or("")
}

/// The desktop's colour for each kind (`.hljs-*` in its styles), but strings:
/// the desktop's string green is the CLI's added-line `+`, and only the sign
/// goes that green here. Plain text keeps the terminal's.
fn colour_of(kind: TokenKind) -> Option<Color> {
    match kind {
        TokenKind::Keyword => Some(Color::Rgb(0xbb, 0x9a, 0xf7)),
        TokenKind::String => Some(Color::Rgb(0xa3, 0xbe, 0x8c)),
        TokenKind::Comment => Some(Color::Rgb(0x56, 0x5f, 0x89)),
        TokenKind::Number => Some(Color::Rgb(0xff, 0x9e, 0x64)),
        TokenKind::Title => Some(Color::Rgb(0x7a, 0xa2, 0xf7)),
        TokenKind::Plain => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_keyword_and_a_string_get_different_colours() {
        let out = super::tokens(r#"let s = "hola";"#, "a.rs");
        let colours: std::collections::HashSet<_> = out.iter().map(|(c, _)| *c).collect();

        assert!(colours.len() > 2, "keyword, texto y cadena no pueden ser el mismo color: {out:?}");
        assert_eq!(out.iter().map(|(_, t)| t.as_str()).collect::<String>(), r#"let s = "hola";"#);
    }

    #[test]
    fn a_language_the_old_table_did_not_have_is_highlighted_too() {
        // A JSON, a CSS or a YAML used to come out plain with the hand-written
        // four-language table.
        let out = super::tokens(r#"{"clave": 1}"#, "paquete.json");

        assert!(out.len() > 1, "{out:?}");
    }

    #[test]
    fn typescript_and_its_jsx_are_highlighted() {
        for path in ["a.ts", "A.tsx", "a.mts", "A.jsx"] {
            let out = super::tokens("const isOpen: boolean = 'yes';", path);
            let colours: std::collections::HashSet<_> = out.iter().map(|(c, _)| *c).collect();
            assert!(colours.len() > 2, "{path}: {out:?}");
        }
    }

    #[test]
    fn an_unknown_extension_comes_back_whole_and_plain() {
        assert_eq!(super::tokens("cualquier cosa", "notas.xyz"), vec![(None, "cualquier cosa".to_string())]);
    }

    #[test]
    fn the_text_survives_the_highlighting() {
        // Losing a character while coloring is worse than not coloring.
        let code = "  const x = obj?.[k] ?? `a${b}`; // fin";
        let out: String = super::tokens(code, "a.ts").iter().map(|(_, t)| t.as_str()).collect();

        assert_eq!(out, code);
    }
}
