//! Jira painted: an issue's row in the rail, the board's lanes as its
//! groups, the opened issue in the pane and the lists picked from (boards,
//! transitions, people, accounts). What each of those is and holds is
//! `bento_jira`'s; this only words and colours them.

use bento_jira::board::{BoardCategory, BoardLane};
use bento_jira::detail::{Comment, IssueDetail};
use bento_jira::issue::Issue;
use bento_jira::relations::{LinkedIssue, Relations};
use bento_jira::transition::Transition;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::i18n::{t, tf};


const TITLE: Style = Style::new().add_modifier(Modifier::BOLD);
const KEY: Style = Style::new().fg(Color::Indexed(4)).add_modifier(Modifier::BOLD);
const LABEL: Style = Style::new().fg(Color::DarkGray);
const SECTION: Style = Style::new().fg(Color::Indexed(4)).add_modifier(Modifier::BOLD);
const PICKED: Style = Style::new().fg(Color::Black).bg(Color::Indexed(4));

/// A status category's colour: grey to do, blue in progress, green done.
fn category_style(category: &str) -> Style {
    let colour = match category {
        "indeterminate" => Color::Indexed(4),
        "done" => Color::Green,
        _ => Color::DarkGray,
    };
    Style::new().fg(colour)
}

/// A category lane's name here.
fn category_label(category: BoardCategory) -> &'static str {
    match category {
        BoardCategory::Todo => t("Por hacer"),
        BoardCategory::InProgress => t("En progreso"),
        BoardCategory::Done => t("Hecho"),
    }
}

/// A lane's heading: the board's column name, or its category's.
pub(in crate::tui) fn lane_name(lane: &BoardLane) -> String {
    match lane.category {
        Some(category) => category_label(category).to_string(),
        None => lane.name.clone(),
    }
}

/// One "Etiqueta  valor" line, or none when there is no value.
fn field(label: &str, value: &str) -> Option<Line<'static>> {
    if value.is_empty() {
        return None;
    }
    Some(Line::from(vec![Span::styled(format!("{label:<11}"), LABEL), Span::raw(value.to_string())]))
}

fn section(title: &str) -> [Line<'static>; 2] {
    [Line::raw(""), Line::from(Span::styled(title.to_string(), SECTION))]
}

/// Jira's wiki markup drawn as the notes' markdown is.
fn markup(wiki: &str) -> Vec<Line<'static>> {
    crate::tui::drawer::markdown::lines(&bento_jira::wiki::to_markdown(wiki))
}

/// A related issue on one line: what it is to this one, its key, its
/// summary and its status.
fn related_line(relation: &str, issue: &LinkedIssue) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{relation:<11}"), LABEL),
        Span::styled(issue.key.clone(), KEY),
        Span::raw(format!("  {}  ", issue.summary)),
        Span::styled(format!("● {}", issue.status), category_style(&issue.status_category)),
    ])
}

/// The sub-tasks, the linked issues and an epic's issues, each a section
/// when it has any. `r` opens any of them.
fn relation_sections(relations: &Relations) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let runs: [(&str, Vec<(&str, &LinkedIssue)>); 3] = [
        (t("Subtareas"), relations.subtasks.iter().map(|issue| ("", issue)).collect()),
        (t("Enlazadas"), relations.links.iter().map(|link| (link.relation.as_str(), &link.issue)).collect()),
        (t("Issues de la épica"), relations.children.iter().map(|issue| ("", issue)).collect()),
    ];
    for (title, issues) in runs {
        if issues.is_empty() {
            continue;
        }
        lines.extend(section(&format!("{title} · {}  {}", issues.len(), t("(r abrir)"))));
        lines.extend(issues.into_iter().map(|(relation, issue)| related_line(relation, issue)));
    }
    lines
}

/// The issue's head: key, type and status, then its summary.
fn head(issue: &Issue) -> Vec<Line<'static>> {
    let status = Span::styled(format!("● {}", issue.status), category_style(&issue.status_category));
    vec![
        Line::from(vec![Span::styled(issue.key.clone(), KEY), Span::styled(format!("  {}  ", issue.kind), LABEL), status]),
        Line::from(Span::styled(issue.summary.clone(), TITLE)),
    ]
}

/// The opened issue: head, people and fields, description, pull requests,
/// attachments, comments and where it can be moved.
pub(in crate::tui) fn detail_lines(issue: &Issue, detail: &IssueDetail, comments: &[Comment], transitions: &[Transition]) -> Vec<Line<'static>> {
    let mut lines = head(issue);
    lines.push(Line::raw(""));
    let versions = detail.fix_versions.join(", ");
    let fields = [
        (t("Asignada"), detail.assignee.as_str()),
        (t("Informa"), detail.reporter.as_str()),
        (t("Prioridad"), detail.priority.as_str()),
        (t("Sprint"), detail.sprint.as_str()),
        (t("Estimación"), detail.estimate.as_str()),
        (t("Versiones"), versions.as_str()),
    ];
    lines.extend(fields.iter().filter_map(|(label, value)| field(label, value)));
    if let Some(parent) = &detail.relations.parent {
        lines.push(related_line(t("Pertenece"), parent));
    }
    // What it hangs from and what hangs from it, before a long description.
    lines.extend(relation_sections(&detail.relations));
    lines.extend(section(t("Descripción")));
    let description = detail.raw_description.trim();
    if description.is_empty() {
        lines.push(Line::from(Span::styled(t("Sin descripción (e para escribirla)"), LABEL)));
    }
    lines.extend(markup(description));
    if !detail.pull_requests.is_empty() {
        lines.extend(section(t("Pull requests")));
        lines.extend(detail.pull_requests.iter().map(|pr| Line::from(vec![Span::styled(format!("{:<8}", pr.status), LABEL), Span::raw(pr.title.clone())])));
    }
    if !detail.attachments.is_empty() {
        lines.extend(section(t("Adjuntos")));
        lines.extend(detail.attachments.iter().map(|a| Line::raw(format!("📎 {}", a.filename))));
    }
    lines.extend(section(&tf("Comentarios · {count}", &[("count", &comments.len())])));
    for comment in comments {
        let date = comment.created.get(..10).unwrap_or(&comment.created);
        lines.push(Line::from(vec![Span::styled(comment.author.clone(), TITLE), Span::styled(format!("  {date}"), LABEL)]));
        lines.extend(markup(&comment.body));
    }
    if !transitions.is_empty() {
        let targets: Vec<&str> = transitions.iter().map(|t| t.to_name.as_str()).collect();
        lines.extend(section(t("Mover a (m)")));
        lines.push(Line::raw(targets.join(" · ")));
    }
    lines
}

/// The issue while its detail is on its way, or could not be read.
pub(in crate::tui) fn waiting_lines(issue: &Issue, note: &str) -> Vec<Line<'static>> {
    let mut lines = head(issue);
    lines.extend([Line::raw(""), Line::from(Span::styled(note.to_string(), LABEL))]);
    lines
}

/// A list to pick from, filling the pane: its title, what is typed to narrow
/// it, and its rows with the picked one marked.
pub(in crate::tui) fn picker_lines(title: &str, filter: &str, rows: &[String], selected: usize) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(Span::styled(title.to_string(), SECTION)),
        Line::from(vec![Span::styled("⌕ ", LABEL), Span::raw(filter.to_string()), Span::raw("▏")]),
        Line::raw(""),
    ];
    if rows.is_empty() {
        lines.push(Line::from(Span::styled(t("Nada que elegir"), LABEL)));
    }
    for (index, row) in rows.iter().enumerate() {
        let style = if index == selected { PICKED } else { Style::new() };
        lines.push(Line::from(Span::styled(format!(" {row} "), style)));
    }
    lines.extend([Line::raw(""), Line::from(Span::styled(t("↑↓ elegir · ↵ aceptar · Esc volver"), LABEL))]);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_jira::detail::PullRequest;

    fn text(lines: &[Line]) -> String {
        let mut texts = Vec::new();
        for line in lines {
            let mut text = String::new();
            for span in &line.spans {
                text.push_str(&span.content);
            }
            texts.push(text);
        }
        texts.join("\n")
    }

    fn issue() -> Issue {
        Issue { key: "BEN-1".into(), summary: "Add panel".into(), status: "Doing".into(), status_category: "indeterminate".into(), kind: "Task".into(), ..Issue::default() }
    }

    #[test]
    fn a_lane_is_named_by_its_column_or_its_category() {
        let column = BoardLane { name: "Review".into(), category: None, issues: vec![issue()] };
        assert_eq!(lane_name(&column), "Review");
        let category = BoardLane { name: String::new(), category: Some(BoardCategory::Done), issues: Vec::new() };
        assert_eq!(lane_name(&category), "Hecho");
    }

    #[test]
    fn the_detail_shows_what_the_issue_has_and_leaves_out_what_it_does_not() {
        let detail = IssueDetail {
            raw_description: "h1. Title\nbody".into(),
            assignee: "Ana".into(),
            pull_requests: vec![PullRequest { title: "Fix".into(), url: "u".into(), status: "OPEN".into() }],
            ..IssueDetail::default()
        };
        let comments = [Comment { author: "Bea".into(), created: "2026-01-02T10:00:00.000+0100".into(), body: "ok".into() }];
        let transitions = [Transition { to_name: "Done".into(), ..Transition::default() }];
        let shown = text(&detail_lines(&issue(), &detail, &comments, &transitions));
        for expected in ["BEN-1", "Add panel", "Asignada   Ana", "Title", "OPEN    Fix", "Bea  2026-01-02", "ok", "Mover a (m)", "Done"] {
            assert!(shown.contains(expected), "{expected} in\n{shown}");
        }
        assert!(!shown.contains("h1."), "the markup is drawn, not shown");
        assert!(!shown.contains("Subtareas"), "no sub-tasks, no section");
        assert!(!shown.contains("Prioridad"), "no priority, no line");
        assert!(!shown.contains("Adjuntos"));
    }

    #[test]
    fn the_picker_marks_the_picked_row() {
        let lines = picker_lines("Tableros", "ben", &["A".into(), "B".into()], 1);
        assert_eq!(lines[4].spans[0].style, PICKED);
        assert_ne!(lines[3].spans[0].style, PICKED);
    }

    #[test]
    fn the_relations_show_with_what_each_is_to_the_issue() {
        let linked = |key: &str, status: &str| LinkedIssue { key: key.into(), summary: format!("about {key}"), status: status.into(), ..LinkedIssue::default() };
        let relations = Relations {
            parent: Some(linked("APP-1", "En curso")),
            subtasks: vec![linked("APP-9", "Por hacer")],
            links: vec![bento_jira::relations::IssueLink { relation: "blocks".into(), issue: linked("APP-3", "Hecho") }],
            children: Vec::new(),
            is_epic: false,
        };
        let detail = IssueDetail { relations, ..IssueDetail::default() };
        let shown = text(&detail_lines(&issue(), &detail, &[], &[]));
        for expected in ["Pertenece  APP-1  about APP-1  ● En curso", "Subtareas · 1", "APP-9  about APP-9", "Enlazadas · 1", "blocks     APP-3"] {
            assert!(shown.contains(expected), "{expected} in\n{shown}");
        }
        assert!(!shown.contains("Issues de la épica"));
    }
}
