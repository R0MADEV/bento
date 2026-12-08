//! Jira's wiki markup as markdown, for the clients that draw markdown (the
//! terminal, a phone): headings, lists, bold and italics, inline code, code
//! blocks, links and attached images.

/// The markup as markdown, line for line.
pub fn to_markdown(wiki: &str) -> String {
    let mut in_code = false;
    let mut out = Vec::new();
    for line in wiki.lines() {
        let is_fence = line.starts_with("{code") || line.starts_with("{noformat}");
        if is_fence {
            out.push(fence(line, in_code));
            in_code = !in_code;
            continue;
        }
        // Inside a block the text is code, markup and all.
        if in_code {
            out.push(line.to_string());
            continue;
        }
        out.push(block(line));
    }
    out.join("\n")
}

/// A code block's fence: its language when it opens with one.
fn fence(line: &str, closing: bool) -> String {
    if closing {
        return "```".into();
    }
    let language = line.strip_prefix("{code:").and_then(|rest| rest.split(['}', '|']).next()).unwrap_or("");
    format!("```{language}")
}

/// A heading, a list item or plain text.
fn block(line: &str) -> String {
    if let Some((level, rest)) = heading(line) {
        return format!("{} {}", "#".repeat(level), inline(rest));
    }
    let markers = line.chars().take_while(|c| *c == '*' || *c == '#').count();
    let is_item = markers > 0 && line[markers..].starts_with(' ');
    if !is_item {
        return inline(line);
    }
    let numbered = line[..markers].ends_with('#');
    let (bullet, indent) = if numbered { ("1.", "   ") } else { ("-", "  ") };
    format!("{}{bullet} {}", indent.repeat(markers - 1), inline(line[markers..].trim_start()))
}

/// "h2. Text" → (2, "Text").
fn heading(line: &str) -> Option<(usize, &str)> {
    let rest = line.strip_prefix('h')?;
    let level = rest.chars().next()?.to_digit(10)? as usize;
    let text = rest[1..].strip_prefix(". ")?;
    (1..=6).contains(&level).then_some((level, text))
}

/// Bold, italics, inline code, links and images inside a line.
fn inline(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len() {
        match span_at(&chars, at) {
            Some((written, next)) => {
                out.push_str(&written);
                at = next;
            }
            None => {
                out.push(chars[at]);
                at += 1;
            }
        }
    }
    out
}

/// The markup span starting at `at`, as markdown, and where it ends.
fn span_at(chars: &[char], at: usize) -> Option<(String, usize)> {
    let rest: String = chars[at..].iter().collect();
    if let Some(code) = rest.strip_prefix("{{") {
        let end = code.find("}}")?;
        return Some((format!("`{}`", &code[..end]), at + 2 + code[..end].chars().count() + 2));
    }
    match chars[at] {
        '[' => link(&rest).map(|(written, used)| (written, at + used)),
        '!' => image(&rest).map(|(written, used)| (written, at + used)),
        '*' => emphasis(chars, at, '*', "**"),
        '_' => emphasis(chars, at, '_', "*"),
        _ => None,
    }
}

/// "[text|url]" or "[url]".
fn link(rest: &str) -> Option<(String, usize)> {
    let end = rest.find(']')?;
    let inside = &rest[1..end];
    let used = rest[..=end].chars().count();
    match inside.split_once('|') {
        Some((label, url)) => Some((format!("[{label}]({url})"), used)),
        None if inside.contains("://") => Some((format!("<{inside}>"), used)),
        None => None,
    }
}

/// "!file.png|opts!": an attached image, named.
fn image(rest: &str) -> Option<(String, usize)> {
    let end = rest[1..].find('!')? + 1;
    let inside = &rest[1..end];
    let has_space = inside.is_empty() || inside.contains(char::is_whitespace);
    if has_space {
        return None;
    }
    let name = inside.split('|').next().unwrap_or(inside);
    Some((format!("🖼 {name}"), rest[..=end].chars().count()))
}

/// "*bold*" or "_italics_", only at a word's edges: `a*b` and snake_case
/// stay as they are.
fn emphasis(chars: &[char], at: usize, mark: char, written: &str) -> Option<(String, usize)> {
    let starts_word = at == 0 || !chars[at - 1].is_alphanumeric();
    let opens_text = chars.get(at + 1).is_some_and(|c| !c.is_whitespace() && *c != mark);
    if !(starts_word && opens_text) {
        return None;
    }
    let close = (at + 2..chars.len()).find(|&i| {
        let ends_word = chars.get(i + 1).is_none_or(|c| !c.is_alphanumeric());
        chars[i] == mark && !chars[i - 1].is_whitespace() && ends_word
    })?;
    let inner: String = chars[at + 1..close].iter().collect();
    Some((format!("{written}{}{written}", inline(&inner)), close + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_and_lists() {
        assert_eq!(to_markdown("h1. Title\nh3. Sub"), "# Title\n### Sub");
        assert_eq!(to_markdown("* one\n** nested\n# first\n## inner"), "- one\n  - nested\n1. first\n   1. inner");
    }

    #[test]
    fn inline_bold_italics_code_and_links() {
        assert_eq!(to_markdown("*Retener:* re-INVITE en {{Sip.ts:488}}"), "**Retener:** re-INVITE en `Sip.ts:488`");
        assert_eq!(to_markdown("es _muy_ claro"), "es *muy* claro");
        assert_eq!(to_markdown("Plan: [pasos|https://x/wiki] y [https://y]"), "Plan: [pasos](https://x/wiki) y <https://y>");
        assert_eq!(to_markdown("a*b and snake_case_name stay"), "a*b and snake_case_name stay", "not markup mid-word");
    }

    #[test]
    fn code_blocks_keep_their_text_untouched() {
        let wiki = "{code:rust}\nlet *x* = {{y}};\n{code}\n{noformat}\nh1. raw\n{noformat}";
        assert_eq!(to_markdown(wiki), "```rust\nlet *x* = {{y}};\n```\n```\nh1. raw\n```");
    }

    #[test]
    fn attached_images_are_named() {
        assert_eq!(to_markdown("!image-1.png|width=300!"), "🖼 image-1.png");
    }
}
