//! A new Jira issue, or several, written in the user's editor: a terminal's
//! place for a form with a long text. A few `Campo: valor` lines on top, the
//! text under them; lines starting with `#` are help and are dropped. What a
//! batch's lines mean and creating them is `bento_jira`'s.

use bento_jira::client::NewIssue;

use crate::i18n::{n_, t};

// The fields' labels, in the language the form is written in.
const PROJECT: &str = n_("Proyecto:");
const KIND: &str = n_("Tipo:");
const ASSIGNEE: &str = n_("Asignar a:");

/// The fields' lines, as the user last left them.
fn fields(previous: &NewIssue) -> String {
    format!("{} {}\n{} {}\n{} {}\n", t(PROJECT), previous.project, t(KIND), previous.kind, t(ASSIGNEE), previous.assignee_email)
}

/// The form for one issue, with the fields it last had.
pub(super) fn new_issue_template(previous: &NewIssue) -> String {
    let help = t("# Proyecto (la clave, p. ej. BEN), tipo (Task si se deja vacío) y a quién\n# se asigna (su email; vacío, a nadie). Debajo, la primera línea es el\n# resumen y el resto la descripción. Guarda y cierra para crearla.\n");
    format!("{}{help}\n", fields(previous))
}

/// The form for several, one issue per line.
pub(super) fn bulk_template(previous: &NewIssue) -> String {
    let help = t("# Una tarjeta por línea: \"resumen\" o \"resumen | descripción\". Todas van\n# al mismo proyecto, del mismo tipo y a la misma persona.\n");
    format!("{}{help}\n", fields(previous))
}

/// The form's fields, and the text under them with its help lines dropped.
fn split(text: &str) -> (NewIssue, String) {
    let mut issue = NewIssue::default();
    let mut body = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') {
            continue;
        }
        let trimmed = line.trim();
        if let Some(value) = trimmed.strip_prefix(t(PROJECT)) {
            issue.project = value.trim().to_string();
            continue;
        }
        if let Some(value) = trimmed.strip_prefix(t(KIND)) {
            issue.kind = value.trim().to_string();
            continue;
        }
        if let Some(value) = trimmed.strip_prefix(t(ASSIGNEE)) {
            issue.assignee_email = value.trim().to_string();
            continue;
        }
        body.push(line);
    }
    (issue, body.join("\n").trim().to_string())
}

/// The issue the form asks for: the fields, the first text line as the
/// summary and the rest as its description.
pub(super) fn read_new_issue(text: &str) -> Result<NewIssue, String> {
    let (mut issue, body) = split(text);
    let (summary, description) = body.split_once('\n').unwrap_or((body.as_str(), ""));
    issue.summary = summary.trim().to_string();
    issue.description = description.trim().to_string();
    let is_complete = !issue.project.is_empty() && !issue.summary.is_empty();
    if !is_complete {
        return Err(t("Faltan el proyecto o el resumen").into());
    }
    Ok(issue)
}

/// The fields every issue of the batch shares, and its lines as written.
pub(super) fn read_bulk(text: &str) -> Result<(NewIssue, String), String> {
    let (issue, lines) = split(text);
    let is_complete = !issue.project.is_empty() && !lines.is_empty();
    if !is_complete {
        return Err(t("Faltan el proyecto o alguna línea").into());
    }
    Ok((issue, lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn previous() -> NewIssue {
        NewIssue { project: "BEN".into(), kind: "Bug".into(), assignee_email: "me@x.com".into(), ..NewIssue::default() }
    }

    #[test]
    fn the_form_reads_back_what_was_written_in_it() {
        let mut text = new_issue_template(&previous());
        text.push_str("Fix the login\nIt fails on Safari.\n\nSteps below.\n");
        let issue = read_new_issue(&text).expect("issue");
        assert_eq!(issue.project, "BEN");
        assert_eq!(issue.kind, "Bug");
        assert_eq!(issue.assignee_email, "me@x.com");
        assert_eq!(issue.summary, "Fix the login");
        assert_eq!(issue.description, "It fails on Safari.\n\nSteps below.");
    }

    #[test]
    fn a_form_left_without_project_or_summary_is_refused() {
        assert!(read_new_issue(&new_issue_template(&NewIssue::default())).is_err(), "nothing written");
        let no_project = "Proyecto:\nTipo: Task\nAsignar a:\n\nA summary\n";
        assert!(read_new_issue(no_project).is_err());
    }

    #[test]
    fn an_empty_assignee_leaves_it_unassigned() {
        let text = "Proyecto: KAN\nTipo:\nAsignar a:\n\nOne\n";
        let issue = read_new_issue(text).expect("issue");
        assert_eq!((issue.kind.as_str(), issue.assignee_email.as_str()), ("", ""));
    }

    #[test]
    fn a_batch_keeps_its_fields_and_its_lines() {
        let mut text = bulk_template(&previous());
        text.push_str("Panel Docker | gestionar contenedores\nSQL runner\n");
        let (fields, lines) = read_bulk(&text).expect("batch");
        assert_eq!(fields.project, "BEN");
        assert_eq!(lines.trim(), "Panel Docker | gestionar contenedores\nSQL runner");
        assert!(read_bulk(&bulk_template(&previous())).is_err(), "no lines");
    }
}
