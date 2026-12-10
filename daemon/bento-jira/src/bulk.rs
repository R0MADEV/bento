//! Creating several issues from text: one per line, "summary" or
//! "summary | description".

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct BulkIssue {
    pub summary: String,
    pub description: String,
}

/// The issues the text asks for; blank lines are skipped.
pub fn parse_bulk(text: &str) -> Vec<BulkIssue> {
    let mut issues = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let issue = match line.split_once('|') {
            Some((summary, description)) => BulkIssue { summary: summary.trim().into(), description: description.trim().into() },
            None => BulkIssue { summary: line.into(), description: String::new() },
        };
        issues.push(issue);
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bulk(summary: &str, description: &str) -> BulkIssue {
        BulkIssue { summary: summary.into(), description: description.into() }
    }

    #[test]
    fn one_issue_per_line_with_an_optional_description() {
        let text = "  Fix login  \n\nAdd panel | with tests | and docs\n";
        assert_eq!(parse_bulk(text), [bulk("Fix login", ""), bulk("Add panel", "with tests | and docs")]);
        assert!(parse_bulk("\n  \n").is_empty());
    }
}
