//! A comment on a line of a pull request, anchored where GitHub wants it: the
//! PR's own last commit. Each client used to work that out its own way — the
//! phone by rev-parsing the PR's branch, which is usually not here; the CLI
//! from HEAD, which is not the PR — so the same comment failed or landed on
//! another commit depending on who sent it.

use serde_json::Value;

/// Comments `body` on `file`:`line` (a range from `start_line`) of PR `pr`,
/// anchored to its last commit. Returns the comment's URL.
pub fn add_line_comment(cwd: &str, pr: u64, file: &str, line: u64, start_line: Option<u64>, body: &str) -> Result<String, String> {
    let view = crate::pr::gh_json(cwd, &["pr", "view", &pr.to_string(), "--json", "headRefOid"])?;
    let commit = head_commit_of(&view).ok_or_else(|| "no se pudo saber el último commit del PR".to_string())?;
    crate::pr::add_review_comment(cwd, pr, &commit, file, line, start_line, body)
}

/// The PR's last commit, from `gh pr view --json headRefOid`.
fn head_commit_of(view: &Value) -> Option<String> {
    let commit = view.get("headRefOid").and_then(Value::as_str)?;
    if commit.is_empty() {
        return None;
    }
    Some(commit.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_comment_is_anchored_to_the_pr_s_own_last_commit() {
        assert_eq!(head_commit_of(&json!({ "headRefOid": "0123abcd" })).as_deref(), Some("0123abcd"));
        assert_eq!(head_commit_of(&json!({ "headRefOid": "" })), None, "no commit to anchor to");
        assert_eq!(head_commit_of(&json!({})), None);
    }
}
