//! A pull request's CI checks: how each is doing, what it is called, and how
//! they are doing together. Every client words them; none decides them.

use serde::{Deserialize, Serialize};

/// A CI check as `statusCheckRollup` returns it: GitHub mixes two different
/// shapes there (checks and commit statuses), hence almost everything being
/// optional.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct PrCheck {
    pub name: Option<String>,
    pub context: Option<String>,
    pub conclusion: Option<String>,
    pub state: Option<String>,
    pub status: Option<String>,
    /// A check run's workflow, when the run has no name of its own.
    #[serde(default)]
    pub workflow_name: Option<String>,
    /// Where it can be looked at (a commit status's link).
    #[serde(default)]
    pub target_url: Option<String>,
}

/// How a check is doing. GitHub mixes three ways of saying it: a finished
/// check's result is in `conclusion`, a commit status's in `state` and a
/// running one's in `status`, so they're read in that order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "lowercase")]
pub enum CheckVerdict {
    Failed,
    Pending,
    #[default]
    Passed,
}

/// What really blocks: a check that failed or asks for action. An
/// `action_required` isn't a "pass": GitHub won't let you merge with it.
const FAILED: [&str; 6] = [
    "FAILURE",
    "ERROR",
    "TIMED_OUT",
    "CANCELLED",
    "ACTION_REQUIRED",
    "STARTUP_FAILURE",
];

const PENDING: [&str; 6] = [
    "PENDING",
    "QUEUED",
    "IN_PROGRESS",
    "WAITING",
    "EXPECTED",
    "REQUESTED",
];

/// What GitHub says of a check: the first non-blank of conclusion, state and
/// status, in that order.
pub fn signal(check: &PrCheck) -> String {
    for field in [&check.conclusion, &check.state, &check.status] {
        let Some(value) = field else { continue };
        if value.trim().is_empty() {
            continue;
        }
        return value.clone();
    }
    String::new()
}

pub fn check_verdict(check: &PrCheck) -> CheckVerdict {
    let signal = signal(check).to_uppercase();
    let has_failed = FAILED.iter().any(|needle| signal.contains(needle));
    if has_failed {
        return CheckVerdict::Failed;
    }
    let is_pending = PENDING.iter().any(|needle| signal.contains(needle));
    if is_pending {
        return CheckVerdict::Pending;
    }
    // Anything unrecognised (SUCCESS, NEUTRAL, SKIPPED, empty) doesn't block:
    // better not to show a warning than to make one up.
    CheckVerdict::Passed
}

/// How a PR's checks are doing: one by one and overall.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct ChecksReport {
    /// One verdict per check, in the order they arrived.
    pub verdicts: Vec<CheckVerdict>,
    /// What each check is called, in the same order; empty when GitHub
    /// gives it no name.
    #[serde(default)]
    pub names: Vec<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub failed: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub pending: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total: u32,
}

/// What a check is called: a check run's name, else its workflow's, else a
/// commit status's context; empty when none says anything.
pub fn name_of(check: &PrCheck) -> String {
    for field in [&check.name, &check.workflow_name, &check.context] {
        let Some(value) = field else { continue };
        if value.trim().is_empty() {
            continue;
        }
        return value.clone();
    }
    String::new()
}

pub fn checks_report(checks: &[PrCheck]) -> ChecksReport {
    let mut names = Vec::new();
    for check in checks {
        names.push(name_of(check));
    }
    let verdicts: Vec<CheckVerdict> = checks.iter().map(check_verdict).collect();
    ChecksReport {
        failed: verdicts.iter().filter(|v| **v == CheckVerdict::Failed).count() as u32,
        pending: verdicts.iter().filter(|v| **v == CheckVerdict::Pending).count() as u32,
        total: verdicts.len() as u32,
        verdicts,
        names,
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn check(conclusion: Option<&str>, state: Option<&str>, status: Option<&str>) -> PrCheck {
        PrCheck {
            name: Some("build".into()),
            context: None,
            conclusion: conclusion.map(str::to_string),
            state: state.map(str::to_string),
            status: status.map(str::to_string),
            workflow_name: None,
            target_url: None,
        }
    }

    #[test]
    fn each_check_is_named_as_every_client_names_it() {
        // A check run has a name, else its workflow's; a commit status, a context.
        let named = |name: Option<&str>, workflow: Option<&str>, context: Option<&str>| PrCheck {
            name: name.map(String::from),
            workflow_name: workflow.map(String::from),
            context: context.map(String::from),
            ..check(None, None, None)
        };
        let report = checks_report(&[
            named(Some("build"), Some("CI"), None),
            named(None, Some("deploy"), None),
            named(None, None, Some("ci/circleci")),
            named(Some(" "), None, None),
        ]);
        assert_eq!(report.names, ["build", "deploy", "ci/circleci", ""], "none: the client says it is a check");
    }

    #[test]
    fn a_finished_check_is_read_from_its_conclusion() {
        assert_eq!(check_verdict(&check(Some("SUCCESS"), None, None)), CheckVerdict::Passed);
        assert_eq!(check_verdict(&check(Some("NEUTRAL"), None, None)), CheckVerdict::Passed);
        assert_eq!(check_verdict(&check(Some("SKIPPED"), None, None)), CheckVerdict::Passed);
        assert_eq!(check_verdict(&check(Some("FAILURE"), None, None)), CheckVerdict::Failed);
        assert_eq!(check_verdict(&check(Some("TIMED_OUT"), None, None)), CheckVerdict::Failed);
        assert_eq!(check_verdict(&check(Some("startup_failure"), None, None)), CheckVerdict::Failed);
    }

    #[test]
    fn one_that_needs_a_person_is_not_passing() {
        // GitHub won't let you merge with an action_required: counting it as a pass
        // is exactly what must not happen.
        assert_eq!(check_verdict(&check(Some("ACTION_REQUIRED"), None, None)), CheckVerdict::Failed);
    }

    #[test]
    fn one_still_running_is_read_from_the_state_or_the_status() {
        assert_eq!(check_verdict(&check(None, Some("PENDING"), None)), CheckVerdict::Pending);
        assert_eq!(check_verdict(&check(None, Some("EXPECTED"), None)), CheckVerdict::Pending);
        assert_eq!(check_verdict(&check(None, None, Some("IN_PROGRESS"))), CheckVerdict::Pending);
        // An empty conclusion doesn't hide a status that does say something.
        assert_eq!(check_verdict(&check(Some(""), None, Some("QUEUED"))), CheckVerdict::Pending);
    }

    #[test]
    fn nothing_recognisable_never_blocks_the_badge() {
        assert_eq!(check_verdict(&check(None, None, None)), CheckVerdict::Passed);
        assert_eq!(check_verdict(&check(Some("WHATEVER"), None, None)), CheckVerdict::Passed);
    }

    #[test]
    fn the_report_counts_each_kind_and_keeps_the_order() {
        let report = checks_report(&[
            check(Some("SUCCESS"), None, None),
            check(Some("FAILURE"), None, None),
            check(None, None, Some("IN_PROGRESS")),
        ]);
        assert_eq!((report.failed, report.pending, report.total), (1, 1, 3));
        assert_eq!(
            report.verdicts,
            vec![CheckVerdict::Passed, CheckVerdict::Failed, CheckVerdict::Pending]
        );
        let empty = checks_report(&[]);
        assert_eq!((empty.failed, empty.pending, empty.total), (0, 0, 0));
    }

}
