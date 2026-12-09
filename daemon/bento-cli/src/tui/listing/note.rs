//! A note painted: the line under its title in the rail, and the pane with
//! its category and tags over its body drawn as markdown. What a note says
//! (its fields, its title) is `bento_notes::note`'s, as for every client.

use bento_notes::note::{self, Note};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use crate::i18n::{n_, t};

const CATEGORY: Style = Style::new().fg(Color::Indexed(4)).add_modifier(Modifier::BOLD);
const DIM: Style = Style::new().fg(Color::DarkGray);
/// How the notes with no category are called here.
pub(in crate::tui) const UNCATEGORIZED: &str = n_("Sin categoría");

/// A category as shown: its name, or the word for none.
pub(in crate::tui) fn category_label(category: &str) -> &str {
    Some(category.trim()).filter(|category| !category.is_empty()).unwrap_or(t(UNCATEGORIZED))
}

/// Its category and tags, the line under its title in the rail.
pub(in crate::tui) fn subtitle(note: &Note) -> String {
    let tags = note.tags.iter().map(|tag| format!("#{tag}"));
    std::iter::once(category_label(&note.category).to_string()).chain(tags).collect::<Vec<_>>().join(" · ")
}

/// The pane: its category and tags over the body, drawn as markdown.
pub(in crate::tui) fn lines(markdown: &str) -> Vec<Line<'static>> {
    let note = note::parse(markdown);
    let mut meta = vec![Span::styled(category_label(&note.category).to_string(), CATEGORY)];
    meta.extend(note.tags.iter().map(|tag| Span::styled(format!("  #{tag}"), DIM)));
    let mut lines = vec![Line::from(meta), Line::raw("")];
    lines.extend(crate::tui::drawer::markdown::lines(note.body.trim_start_matches('\n')));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const WITH_META: &str = "---\ntitle: varias cuentas\ncategory: Ia\ntags: claude, cuentas\n---\nQuiero **dos** cuentas.\n";

    #[test]
    fn the_rail_shows_its_category_and_tags_under_the_title() {
        assert_eq!(subtitle(&note::parse(WITH_META)), "Ia · #claude · #cuentas");
        assert_eq!(subtitle(&note::parse("x")), "Sin categoría");
    }

    #[test]
    fn the_pane_shows_its_meta_over_the_body_drawn_without_the_frontmatter() {
        let shown: Vec<String> = lines(WITH_META).iter().map(|line| line.to_string()).collect();
        assert_eq!(shown[0], "Ia  #claude  #cuentas");
        assert_eq!(shown[2], "Quiero dos cuentas.", "markdown drawn");
        assert!(!shown.iter().any(|line| line.contains("title:") || line == "---"), "{shown:?}");
    }
}
