//! When a pull request's CI is worth telling about: it finished and passed, or
//! something in it failed. Decided here once, so every client tells the same
//! thing at the same moment instead of each guessing from the badge.

use serde::{Deserialize, Serialize};

use crate::pr_checks::ChecksReport;

/// What the CI of a pull request just did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "lowercase")]
pub enum CiTurn {
    /// Every check that was running finished, and none failed.
    Passed,
    /// A check failed that had not failed before.
    Failed,
}

/// How the checks went from `before` to `after`. Nothing when this is the
/// first look (`before` is none: no change was seen happen), when nothing
/// settled, or when the failure was already told.
pub fn ci_turn(before: Option<&ChecksReport>, after: &ChecksReport) -> Option<CiTurn> {
    let before = before?;
    let failed_now = before.failed == 0 && after.failed > 0;
    if failed_now {
        return Some(CiTurn::Failed);
    }
    let finished_clean = before.pending > 0 && after.pending == 0 && after.failed == 0 && after.total > 0;
    if finished_clean {
        return Some(CiTurn::Passed);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(failed: u32, pending: u32, total: u32) -> ChecksReport {
        ChecksReport { failed, pending, total, ..ChecksReport::default() }
    }

    #[test]
    fn the_first_look_tells_nothing() {
        assert_eq!(ci_turn(None, &report(1, 0, 1)), None);
        assert_eq!(ci_turn(None, &report(0, 0, 1)), None);
    }

    #[test]
    fn checks_that_finish_without_failing_have_passed() {
        assert_eq!(ci_turn(Some(&report(0, 2, 3)), &report(0, 0, 3)), Some(CiTurn::Passed));
    }

    #[test]
    fn a_check_that_fails_is_told_at_once_even_while_others_run() {
        assert_eq!(ci_turn(Some(&report(0, 3, 3)), &report(1, 2, 3)), Some(CiTurn::Failed));
    }

    #[test]
    fn a_failure_already_told_is_not_told_again_when_the_rest_finish() {
        assert_eq!(ci_turn(Some(&report(1, 2, 3)), &report(1, 0, 3)), None);
    }

    #[test]
    fn nothing_settled_tells_nothing() {
        assert_eq!(ci_turn(Some(&report(0, 3, 3)), &report(0, 1, 3)), None);
        assert_eq!(ci_turn(Some(&report(0, 0, 3)), &report(0, 0, 3)), None);
        assert_eq!(ci_turn(Some(&report(0, 0, 3)), &report(0, 3, 3)), None);
    }

    #[test]
    fn a_new_push_that_passes_after_a_failure_is_told() {
        let rerunning = report(0, 3, 3);
        assert_eq!(ci_turn(Some(&report(1, 0, 3)), &rerunning), None);
        assert_eq!(ci_turn(Some(&rerunning), &report(0, 0, 3)), Some(CiTurn::Passed));
    }

    #[test]
    fn checks_that_vanish_have_not_passed() {
        assert_eq!(ci_turn(Some(&report(0, 2, 2)), &report(0, 0, 0)), None);
    }
}
