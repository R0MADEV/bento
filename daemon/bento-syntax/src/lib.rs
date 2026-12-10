//! A line of code cut into pieces by what each piece is — a keyword, a
//! string, a comment… — so that every client colours code the same way and
//! only chooses the colour of each kind: the CLI's diffs and the phone's (the
//! daemon sends the pieces). `syntect` reads the language, with the
//! definitions Sublime uses; one it does not know is a single plain piece.

use std::sync::OnceLock;

use serde::Serialize;
use syntect::parsing::{ParseState, ScopeStack, SyntaxSet};

/// What a piece of code is. Each client gives every kind its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TokenKind {
    Keyword,
    String,
    Comment,
    Number,
    /// A function's, type's or tag's name.
    Title,
    Plain,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Token {
    pub kind: TokenKind,
    pub text: String,
}

/// Loaded once: it takes hundreds of milliseconds.
fn syntaxes() -> &'static SyntaxSet {
    static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
    SYNTAXES.get_or_init(SyntaxSet::load_defaults_newlines)
}

/// `code` (one line, without its newline) cut into pieces by kind, read as
/// the language `path` is written in. The pieces put back together are `code`.
pub fn tokens(code: &str, path: &str) -> Vec<Token> {
    let plain = || vec![Token { kind: TokenKind::Plain, text: code.to_string() }];
    let set = syntaxes();
    let extension = closest_known(path.rsplit_once('.').map(|(_, extension)| extension).unwrap_or(""));
    let Some(syntax) = set.find_syntax_by_extension(extension) else { return plain() };
    // The definitions read lines with their newline.
    let line = format!("{code}\n");
    let Ok(changes) = ParseState::new(syntax).parse_line(&line, set) else { return plain() };

    let mut pieces = Vec::new();
    let mut stack = ScopeStack::new();
    let mut from = 0;
    for (at, change) in changes {
        let at = at.min(code.len());
        if at > from {
            push(&mut pieces, kind_of(&stack), &code[from..at]);
            from = at;
        }
        if stack.apply(&change).is_err() {
            return plain();
        }
    }
    push(&mut pieces, kind_of(&stack), &code[from..]);
    pieces
}

/// Adds `text` as a piece, joined to the last one when it is of the same kind.
fn push(pieces: &mut Vec<Token>, kind: TokenKind, text: &str) {
    if text.is_empty() {
        return;
    }
    match pieces.last_mut() {
        Some(last) if last.kind == kind => last.text.push_str(text),
        _ => pieces.push(Token { kind, text: text.to_string() }),
    }
}

/// What the innermost scope that says anything makes a piece: `string.quoted`
/// is a string, `entity.name.function` a name, and so on.
fn kind_of(stack: &ScopeStack) -> TokenKind {
    for scope in stack.as_slice().iter().rev() {
        if let Some(kind) = kind_of_scope(&scope.build_string()) {
            return kind;
        }
    }
    TokenKind::Plain
}

fn kind_of_scope(scope: &str) -> Option<TokenKind> {
    let is = |prefix: &str| scope.starts_with(prefix);
    let is_name = is("entity.name") || is("support.function") || is("support.class") || is("variable.function");
    match () {
        _ if is("comment") => Some(TokenKind::Comment),
        _ if is("string") => Some(TokenKind::String),
        _ if is("constant.numeric") => Some(TokenKind::Number),
        _ if is("keyword") || is("storage") || is("constant.language") => Some(TokenKind::Keyword),
        _ if is_name => Some(TokenKind::Title),
        _ => None,
    }
}

/// The extension to read a file with: its own, or for a language `syntect`
/// does not ship, the closest one it does (as the CLI reads them).
fn closest_known(extension: &str) -> &str {
    match extension {
        "ts" | "tsx" | "mts" | "cts" | "jsx" | "mjs" | "cjs" => "js",
        "kts" => "kt",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(code: &str, path: &str) -> Vec<(TokenKind, String)> {
        tokens(code, path).into_iter().map(|token| (token.kind, token.text)).collect()
    }

    fn kind_of(code: &str, path: &str, piece: &str) -> Option<TokenKind> {
        kinds(code, path).into_iter().find(|(_, text)| text.contains(piece)).map(|(kind, _)| kind)
    }

    fn joined(code: &str, path: &str) -> String {
        tokens(code, path).into_iter().map(|token| token.text).collect()
    }

    #[test]
    fn keywords_strings_and_names_are_told_apart() {
        let line = "import { api } from './api';";

        assert_eq!(kind_of(line, "src/login.ts", "import"), Some(TokenKind::Keyword));
        assert_eq!(kind_of(line, "src/login.ts", "./api"), Some(TokenKind::String));
    }

    #[test]
    fn comments_and_numbers_too() {
        assert_eq!(kind_of("// retry it", "a.js", "retry"), Some(TokenKind::Comment));
        assert_eq!(kind_of("let retries = 3", "a.rs", "3"), Some(TokenKind::Number));
    }

    #[test]
    fn typescript_and_its_jsx_are_read_too() {
        for path in ["a.ts", "A.tsx", "a.mts", "A.jsx"] {
            assert_eq!(kind_of("const isOpen = 'yes';", path, "const"), Some(TokenKind::Keyword), "{path}");
        }
    }

    #[test]
    fn languages_beyond_code_are_read_too() {
        assert_eq!(kind_of(r#"{"clave": 1}"#, "paquete.json", "clave"), Some(TokenKind::String));
    }

    #[test]
    fn the_pieces_put_back_together_are_the_line() {
        // Losing a character to the colouring is worse than not colouring.
        for (code, path) in [("const hasInvited = await inviteToChannel(selectedUserIds);", "a.tsx"), ("  const x = obj?.[k] ?? `a${b}`; // fin", "a.ts")] {
            assert_eq!(joined(code, path), code);
        }
    }

    #[test]
    fn a_language_it_does_not_know_is_one_plain_piece() {
        assert_eq!(kinds("whatever = 1", "notes.unknownext"), vec![(TokenKind::Plain, "whatever = 1".to_string())]);
    }
}
