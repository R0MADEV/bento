//! Secrets kept out of what goes to an agent: an API key, a GitHub token or a
//! JWT pasted into a diff, a report or a question is masked before any agent
//! sees it, whichever client sent it.

const MASK: &str = "[REDACTED]";

/// `text` with every key, token and JWT in it masked.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let starts_a_word = !text[..at].chars().next_back().is_some_and(is_word_char);
        let secret = if starts_a_word { secret_len(&text[at..]) } else { 0 };
        if secret > 0 {
            out.push_str(MASK);
            at += secret;
            continue;
        }
        let Some(c) = text[at..].chars().next() else { break };
        out.push(c);
        at += c.len_utf8();
    }
    out
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// How long the secret starting `text` is; 0 when it starts none.
fn secret_len(text: &str) -> usize {
    let alnum = |s: &str| s.chars().take_while(char::is_ascii_alphanumeric).count();
    let token = |s: &str| s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').count();
    if let Some(rest) = text.strip_prefix("sk-") {
        let run = alnum(rest);
        if run >= 20 {
            return 3 + run;
        }
    }
    if let Some(rest) = text.strip_prefix("ghp_") {
        if alnum(rest) >= 36 {
            return 4 + 36;
        }
    }
    jwt_len(text, token)
}

/// A JWT's header and payload (`eyJ….eyJ…`); its signature is not a secret.
fn jwt_len(text: &str, token: impl Fn(&str) -> usize) -> usize {
    let Some(rest) = text.strip_prefix("eyJ") else { return 0 };
    let header = token(rest);
    if header < 10 {
        return 0;
    }
    let after_header = &rest[header..];
    let Some(payload) = after_header.strip_prefix(".eyJ") else { return 0 };
    let body = token(payload);
    if body < 10 {
        return 0;
    }
    3 + header + 4 + body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_tokens_and_jwts_are_masked() {
        assert_eq!(redact("key sk-12345678901234567890 here"), "key [REDACTED] here");
        assert_eq!(redact(&format!("ghp_{}", "a".repeat(36))), "[REDACTED]");
        assert_eq!(redact("Bearer eyJhbGciOiJIUzI1.eyJzdWIiOiIxMjM0NTY3ODkw.sig"), "Bearer [REDACTED].sig");
    }

    #[test]
    fn what_only_looks_like_one_is_left_alone() {
        assert_eq!(redact("sk-short"), "sk-short", "too short to be a key");
        assert_eq!(redact("task-12345678901234567890"), "task-12345678901234567890", "inside a word");
        assert_eq!(redact("plain text"), "plain text");
    }
}
