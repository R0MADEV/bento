//! Every pull request of a repo in one `gh` call, by branch. The daemon asked
//! `gh pr view` for each task, one after the other, every minute (each one
//! also running several gits of its own): about a thousand calls an hour for
//! a few projects. One list per project answers the same.

use std::collections::HashMap;

use serde_json::Value;

use crate::pr::PrStatus;

/// How many pull requests are listed, newest first: a task's branch is
/// recent, and one that falls past this is asked on its own (`pr::status`).
pub const LISTED: &str = "100";

const LIST_FIELDS: &str =
    "headRefName,isCrossRepository,state,title,url,number,baseRefName,isDraft,mergeable,reviewDecision,statusCheckRollup";

/// The repo's pull requests by branch name.
pub fn of_repo(repo: &str) -> Result<HashMap<String, PrStatus>, String> {
    let raw = crate::vcs::gh_cmd(repo, &["pr", "list", "--state", "all", "--limit", LISTED, "--json", LIST_FIELDS])?;
    Ok(by_branch(&raw))
}

/// `gh pr list --json` read by branch, as `gh pr view` picks for a branch: its
/// open pull request, else the newest one. One from a fork is not the branch's,
/// even with the same name.
pub fn by_branch(raw: &str) -> HashMap<String, PrStatus> {
    let mut prs: HashMap<String, PrStatus> = HashMap::new();
    let Ok(Value::Array(listed)) = serde_json::from_str::<Value>(raw) else { return prs };
    // Newest first, as gh lists them.
    for item in listed {
        let is_from_fork = item.get("isCrossRepository").and_then(Value::as_bool).unwrap_or(false);
        if is_from_fork {
            continue;
        }
        let Some(branch) = item.get("headRefName").and_then(Value::as_str).map(str::to_string) else { continue };
        let Ok(mut status) = serde_json::from_value::<PrStatus>(item) else { continue };
        let is_open = status.state == "OPEN";
        let known_is_open = prs.get(&branch).is_some_and(|known| known.state == "OPEN");
        let takes_its_place = !prs.contains_key(&branch) || (is_open && !known_is_open);
        if !takes_its_place {
            continue;
        }
        status.checks = crate::pr_checks::checks_report(&status.status_check_rollup);
        prs.insert(branch, status);
    }
    prs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(number: u64, branch: &str, state: &str, fork: bool) -> String {
        format!(
            r#"{{"headRefName":"{branch}","isCrossRepository":{fork},"state":"{state}","title":"t{number}","url":"u{number}","number":{number},"baseRefName":"main","isDraft":false,"mergeable":"MERGEABLE","reviewDecision":null,"statusCheckRollup":[]}}"#
        )
    }

    #[test]
    fn each_branch_gets_its_pull_request() {
        let raw = format!("[{},{}]", pr(2, "feat/a", "OPEN", false), pr(1, "feat/b", "MERGED", false));
        let prs = by_branch(&raw);
        assert_eq!(prs["feat/a"].number, 2);
        assert_eq!(prs["feat/b"].state, "MERGED");
    }

    #[test]
    fn an_open_pull_request_wins_over_older_closed_ones_of_the_same_branch() {
        let raw = format!("[{},{},{}]", pr(9, "feat/a", "CLOSED", false), pr(7, "feat/a", "OPEN", false), pr(3, "feat/a", "MERGED", false));
        assert_eq!(by_branch(&raw)["feat/a"].number, 7);
    }

    #[test]
    fn without_an_open_one_the_newest_is_the_branch_s() {
        let raw = format!("[{},{}]", pr(9, "feat/a", "MERGED", false), pr(3, "feat/a", "CLOSED", false));
        assert_eq!(by_branch(&raw)["feat/a"].number, 9);
    }

    #[test]
    fn a_fork_s_pull_request_is_not_the_branch_s() {
        let raw = format!("[{}]", pr(5, "main", "OPEN", true));
        assert!(by_branch(&raw).is_empty());
    }

    #[test]
    fn what_gh_could_not_say_is_no_pull_request() {
        assert!(by_branch("").is_empty());
        assert!(by_branch("not json").is_empty());
    }

    #[test]
    fn the_checks_are_reported_as_for_one_pull_request() {
        let raw = r#"[{"headRefName":"feat/a","isCrossRepository":false,"state":"OPEN","title":"t","url":"u","number":1,"statusCheckRollup":[{"__typename":"CheckRun","name":"ci","status":"COMPLETED","conclusion":"FAILURE"}]}]"#;
        let prs = by_branch(raw);
        let expected = crate::pr_checks::checks_report(&prs["feat/a"].status_check_rollup);
        assert_eq!(serde_json::to_value(&prs["feat/a"].checks).unwrap(), serde_json::to_value(expected).unwrap());
        assert_eq!(prs["feat/a"].checks.failed, 1);
    }
}
