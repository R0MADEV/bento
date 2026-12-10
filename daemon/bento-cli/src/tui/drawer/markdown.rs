//! The drawer's text is markdown (a PR's description and discussion, a
//! review's report): drawn raw, its `**`, fences and `<img …>` tags were all
//! a reader saw. This draws the part of it a terminal can show.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use crate::i18n::tf;

const HEADING: Style = Style::new().fg(Color::Indexed(4)).add_modifier(Modifier::BOLD);
const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
const CODE: Style = Style::new().fg(Color::Indexed(180));
const DIM: Style = Style::new().fg(Color::DarkGray);

/// Tags that only lay a page out: dropped, their text kept.
const LAYOUT_TAGS: [&str; 10] = ["details", "summary", "br", "p", "div", "sub", "sup", "b", "i", "em"];

/// `text` as styled lines, one per source line (code kept as it is).
pub(crate) fn lines(text: &str) -> Vec<Line<'static>> {
    let text = without_comments(text);
    let mut in_code = false;
    let mut lines = Vec::new();
    for line in text.lines() {
        let is_fence = line.trim_start().starts_with("```");
        if is_fence {
            in_code = !in_code;
            continue;
        }
        lines.push(match in_code {
            true => Line::from(Span::styled(line.to_string(), CODE)),
            false => block(line),
        });
    }
    lines
}

/// `<!-- … -->` hidden on GitHub, so hidden here, even across lines.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        rest = rest[start..].find("-->").map_or("", |end| &rest[start + end + 3..]);
    }
    out.push_str(rest);
    out
}

/// One line outside code: a heading, a list item, a quote or prose.
fn block(line: &str) -> Line<'static> {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    let is_heading = (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ');
    if is_heading {
        let spans = inline(trimmed[hashes..].trim_start()).into_iter().map(|span| span.patch_style(HEADING));
        return Line::from(spans.collect::<Vec<_>>());
    }
    let (mark, rest) = match trimmed {
        _ if trimmed.starts_with("- ") || trimmed.starts_with("* ") => (Some(Span::raw("• ")), &trimmed[2..]),
        _ if trimmed.starts_with("> ") => (Some(Span::styled("│ ", DIM)), &trimmed[2..]),
        _ => (None, trimmed),
    };
    let mut spans = Vec::new();
    if !indent.is_empty() {
        spans.push(Span::raw(indent.to_string()));
    }
    spans.extend(mark);
    spans.extend(inline(rest));
    Line::from(spans)
}

/// Prose: bold, code, links and images drawn, their marks gone.
fn inline(text: &str) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut plain = String::new();
    let mut bold = false;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let style = if bold { BOLD } else { Style::new() };
        let found = special(rest);
        let Some((used, span)) = found else {
            let c = rest.chars().next().unwrap_or(' ');
            plain.push(c);
            at += c.len_utf8();
            continue;
        };
        if !plain.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut plain), style));
        }
        match span {
            Some(span) => spans.extend(span),
            None => bold = !bold,
        }
        at += used;
    }
    if !plain.is_empty() {
        spans.push(Span::styled(plain, if bold { BOLD } else { Style::new() }));
    }
    spans
}

/// What starts `rest`, if it is markup: how much of it it takes, and what
/// to draw (`None` for `**`, which only switches bold).
fn special(rest: &str) -> Option<(usize, Option<Vec<Span<'static>>>)> {
    if rest.starts_with("**") {
        return Some((2, None));
    }
    if let Some(code) = rest.strip_prefix('`') {
        let end = code.find('`')?;
        return Some((end + 2, Some(vec![Span::styled(code[..end].to_string(), CODE)])));
    }
    if let Some(image) = rest.strip_prefix('!') {
        let (used, alt, _) = link(image)?;
        return Some((used + 1, Some(vec![image_mark(alt)])));
    }
    if rest.starts_with('[') {
        let (used, label, target) = link(rest)?;
        let spans = vec![Span::raw(label.to_string()), Span::styled(format!(" ({target})"), DIM)];
        return Some((used, Some(spans)));
    }
    if rest.starts_with('<') {
        return tag(rest);
    }
    None
}

/// `[label](target)` at the start of `rest`: its length, label and target.
fn link(rest: &str) -> Option<(usize, &str, &str)> {
    let body = rest.strip_prefix('[')?;
    let close = body.find("](")?;
    let target_start = close + 2;
    let target_len = body[target_start..].find(')')?;
    let target = &body[target_start..target_start + target_len];
    Some((1 + target_start + target_len + 1, &body[..close], target))
}

/// An HTML tag: an image becomes its mark, a layout tag goes; anything
/// else (`<cloud_user>` in prose) is text.
fn tag(rest: &str) -> Option<(usize, Option<Vec<Span<'static>>>)> {
    let end = rest.find('>')? + 1;
    let inside = rest[1..end - 1].trim_start_matches('/');
    let name: String = inside.chars().take_while(char::is_ascii_alphanumeric).collect();
    let name = name.to_ascii_lowercase();
    if name == "img" {
        let alt = attribute(inside, "alt").unwrap_or("");
        return Some((end, Some(vec![image_mark(alt)])));
    }
    let is_layout = LAYOUT_TAGS.contains(&name.as_str());
    is_layout.then_some((end, Some(Vec::new())))
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let len = tag[start..].find('"')?;
    Some(&tag[start..start + len])
}

fn image_mark(alt: &str) -> Span<'static> {
    Span::styled(tf("▣ imagen: {alt}", &[("alt", &alt)]), DIM)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Modifier;

    fn plain(text: &str) -> Vec<String> {
        lines(text).iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn headings_lose_their_hashes_and_stand_out() {
        let drawn = lines("## Checks");
        assert_eq!(drawn[0].to_string(), "Checks");
        assert!(drawn[0].spans.iter().all(|span| span.style.add_modifier.contains(Modifier::BOLD)));
    }

    #[test]
    fn bold_and_code_lose_their_marks() {
        let drawn = lines("**R0MANDEV** dice `portal/user` va");
        assert_eq!(drawn[0].to_string(), "R0MANDEV dice portal/user va");
        let bold = drawn[0].spans.iter().find(|span| span.content == "R0MANDEV").unwrap();
        assert!(bold.style.add_modifier.contains(Modifier::BOLD));
        let code = drawn[0].spans.iter().find(|span| span.content == "portal/user").unwrap();
        assert!(code.style.fg.is_some(), "code is coloured");
    }

    #[test]
    fn a_fenced_block_shows_its_code_as_is_without_the_fences() {
        let drawn = plain("antes\n  ```bash\n  yarn add **x**\n  ```\ndespués");
        assert_eq!(drawn, ["antes", "  yarn add **x**", "después"]);
    }

    #[test]
    fn lists_and_quotes_get_their_marks() {
        assert_eq!(plain("- uno\n* dos\n> citado"), ["• uno", "• dos", "│ citado"]);
    }

    #[test]
    fn images_become_a_short_mark_instead_of_their_markup() {
        let html = r#"<img width="1895" alt="Captura 12 29" src="https://x/y" />"#;
        assert_eq!(plain(html), ["▣ imagen: Captura 12 29"]);
        assert_eq!(plain("mira ![Uploading foto.png…]()"), ["mira ▣ imagen: Uploading foto.png…"]);
    }

    #[test]
    fn a_link_keeps_its_text_and_where_it_goes() {
        assert_eq!(plain("ver [el ticket](https://j/P-1)"), ["ver el ticket (https://j/P-1)"]);
    }

    #[test]
    fn layout_tags_and_comments_are_dropped_but_angle_text_stays() {
        assert_eq!(plain("<details><summary>Más</summary>\n<!-- oculto -->\n`<cloud_user>`"), ["Más", "", "<cloud_user>"]);
    }
}
