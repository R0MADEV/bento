//! Which lines of a container's log are errors or warnings, tuned on real
//! logs, for every client that shows them.
//!
//! 1. A line that declares its level (logfmt `level=debug`, JSON
//!    `"level":"info"`, a bracketed `[DEBUG]`) is trusted: a debug line that
//!    merely mentions "error" is not one (a real traefik case).
//! 2. Otherwise it is matched on whole words, so "terror" is not an error and
//!    `ERROR:` or `[ERROR]` still are.
//!
//! The content decides, not the stream: many apps (MCP servers) log
//! everything to stderr.

const ERROR_LEVELS: [&str; 12] = ["error", "err", "fatal", "panic", "critical", "crit", "severe", "warn", "warning", "alert", "emerg", "emergency"];
const INFO_LEVELS: [&str; 11] = ["debug", "dbug", "info", "information", "trace", "notice", "verbose", "fine", "finer", "finest", "log"];
const ERROR_WORDS: [&str; 33] = [
    "error", "errors", "err", "exception", "exceptions", "fatal", "panic", "panicked", "critical", "severe",
    "warn", "warning", "warnings", "alert", "emergency",
    "fail", "failed", "failure", "fails", "failing",
    "traceback", "stacktrace", "segfault", "unhandled", "crash", "crashed",
    "denied", "refused", "rejected", "timeout", "unable", "cannot", "unreachable",
];
/// The keys a structured log names its level with, longest first.
const LEVEL_KEYS: [&str; 4] = ["loglevel", "severity", "level", "lvl"];
const CONTINUATION_HEADERS: [&str; 6] = ["require stack", "caused by", "traceback", "stack trace", "stacktrace", "..."];

pub fn is_error_line(line: &str) -> bool {
    match explicit_level(line) {
        Some(is_error) => is_error,
        None => has_error_word(line),
    }
}

/// The error lines of `text`, each with the block that follows it (stack
/// frames, `Require stack:` bullets), so an error keeps its context.
pub fn error_lines(text: &str) -> Vec<String> {
    let mut kept = Vec::new();
    let mut trail = ErrorTrail::default();
    for line in text.split('\n') {
        if trail.keeps(line) {
            kept.push(line.to_string());
        }
    }
    kept
}

/// The same, line by line as they come: whether the last one was an error's.
#[derive(Default)]
pub struct ErrorTrail {
    in_error: bool,
}

impl ErrorTrail {
    /// Whether `line`, the next of the log, is an error's.
    pub fn keeps(&mut self, line: &str) -> bool {
        self.in_error = is_error_line(line) || (self.in_error && is_continuation(line));
        self.in_error
    }
}

/// Whether a level is an error (true) or not (false), when it is one we know.
fn level_kind(level: &str) -> Option<bool> {
    let level = level.to_lowercase();
    if ERROR_LEVELS.contains(&level.as_str()) {
        return Some(true);
    }
    if INFO_LEVELS.contains(&level.as_str()) {
        return Some(false);
    }
    None
}

/// The level the line declares, as error or not; none when it declares none.
fn explicit_level(line: &str) -> Option<bool> {
    let lower = line.to_lowercase();
    if let Some(kind) = key_value_level(&lower).and_then(|level| level_kind(&level)) {
        return Some(kind);
    }
    bracketed_level(&lower).and_then(|level| level_kind(&level))
}

/// `level=warn`, `"level":"info"`, `severity: error`: the first such pair.
fn key_value_level(lower: &str) -> Option<String> {
    let bytes = lower.as_bytes();
    for start in 0..bytes.len() {
        let follows_a_separator = start == 0 || matches!(bytes[start - 1], b' ' | b'\t' | b',' | b'{');
        if !follows_a_separator {
            continue;
        }
        if let Some(level) = level_at(&lower[start..]) {
            return Some(level);
        }
    }
    None
}

/// The level of a key/value pair starting right at `rest`.
fn level_at(rest: &str) -> Option<String> {
    let rest = skip_quote(rest);
    let key = LEVEL_KEYS.iter().find(|key| rest.starts_with(*key))?;
    let rest = skip_quote(&rest[key.len()..]).trim_start();
    let rest = rest.strip_prefix(':').or_else(|| rest.strip_prefix('='))?;
    let rest = skip_quote(rest.trim_start());
    let level: String = rest.chars().take_while(char::is_ascii_lowercase).collect();
    (!level.is_empty()).then_some(level)
}

fn skip_quote(text: &str) -> &str {
    text.strip_prefix('"').or_else(|| text.strip_prefix('\'')).unwrap_or(text)
}

/// The first `[word]` made of letters only, like `[DEBUG]`.
fn bracketed_level(lower: &str) -> Option<String> {
    for (open, _) in lower.match_indices('[') {
        let inside = &lower[open + 1..];
        let Some(close) = inside.find(']') else { continue };
        let word = &inside[..close];
        let is_word = !word.is_empty() && word.chars().all(|c| c.is_ascii_lowercase());
        if is_word {
            return Some(word.to_string());
        }
    }
    None
}

/// Whether one of the error words is in the line as a whole word.
fn has_error_word(line: &str) -> bool {
    let lower = line.to_lowercase();
    for word in lower.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if ERROR_WORDS.contains(&word) {
            return true;
        }
    }
    false
}

/// A line that belongs to the error above it: indented, a stack frame, a
/// require-stack bullet, or a block's header.
fn is_continuation(line: &str) -> bool {
    let is_indented = line.starts_with(char::is_whitespace);
    if is_indented {
        return true;
    }
    let lower = line.to_lowercase();
    let is_frame_or_bullet = lower.starts_with("at ") || lower.starts_with("at\t") || lower.starts_with("- ");
    is_frame_or_bullet || CONTINUATION_HEADERS.iter().any(|header| lower.starts_with(header))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_levels_and_structured_logs_are_errors() {
        assert!(is_error_line("[ERROR] db down"));
        assert!(is_error_line("Error: config file not found at /x"));
        assert!(is_error_line(r#"{"level":"error","msg":"x"}"#));
        assert!(is_error_line("time=2024 level=warn msg=retry"));
        assert!(is_error_line("[signal-mcp] fatal:"));
        assert!(is_error_line("panic: runtime error"));
    }

    #[test]
    fn error_verbs_count_without_the_word_error() {
        assert!(is_error_line("[signal-mcp] run abc rejected:"));
        assert!(is_error_line("connection refused"));
        assert!(is_error_line("unable to connect to signal"));
        assert!(is_error_line("request timeout after 30s"));
    }

    #[test]
    fn normal_lines_are_not_errors() {
        assert!(!is_error_line("[signal-mcp] project: myproj"));
        assert!(!is_error_line("signal-mcp is already registered in ~/.claude.json"));
        assert!(!is_error_line("Usage: signal-mcp install --config /path"));
        assert!(!is_error_line("GET /health 200"));
        assert!(!is_error_line("terror movie at the mirror"), "a word inside another is not one");
    }

    #[test]
    fn a_declared_level_wins_over_the_message() {
        assert!(!is_error_line(r#"time="..." level=debug msg="http: TLS handshake error from x""#));
        assert!(is_error_line(r#"time="..." level=error msg="boom""#));
        assert!(!is_error_line(r#"{"level":"info","msg":"connection error code"}"#));
        assert!(!is_error_line("[DEBUG] error while parsing (ignored)"));
        // No declared level: the words decide (postgres, keycloak).
        assert!(is_error_line(r#"2026-06-22 [1497] ERROR:  column "id" does not exist"#));
        assert!(is_error_line("2026 ERROR [org.keycloak.events] something"));
    }

    #[test]
    fn a_line_with_accents_and_emoji_is_read_too() {
        assert!(is_error_line("ñandú ✗ conexión rechazada: refused"));
        assert!(!is_error_line("café ☕ listo"));
    }

    #[test]
    fn only_the_error_lines_are_kept() {
        let log = "[signal-mcp] project: x\n[signal-mcp] run 1 rejected:\nGET / 200\n[ERROR] boom";
        assert_eq!(error_lines(log), ["[signal-mcp] run 1 rejected:", "[ERROR] boom"]);
        assert!(error_lines("all good\nfine").is_empty());
    }

    #[test]
    fn an_error_keeps_the_trace_that_follows_it() {
        let log = [
            "Node.js v25.9.0",
            "failed to load config from /opt/x/vite.config.ts",
            "error when starting dev server:",
            "Error: Cannot find module '../tokenizer/marker'",
            "Require stack:",
            "- /opt/x/split.js",
            "    at Module._resolveFilename (node:internal/modules/cjs/loader:1475:15)",
            "INFO server ready",
        ]
        .join("\n");
        assert_eq!(
            error_lines(&log),
            [
                "failed to load config from /opt/x/vite.config.ts",
                "error when starting dev server:",
                "Error: Cannot find module '../tokenizer/marker'",
                "Require stack:",
                "- /opt/x/split.js",
                "    at Module._resolveFilename (node:internal/modules/cjs/loader:1475:15)",
            ]
        );
    }
}
