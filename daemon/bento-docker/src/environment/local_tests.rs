use super::*;
use crate::environment::ledger::{claimed_by_others, with_ports, without_missing, Ledger};

fn free(_: u16) -> bool {
    false
}

#[test]
fn a_worktree_gets_a_port_of_its_own_and_records_it() {
    let (port, ledger) = local_port(&Ledger::default(), "/w/a", free);
    assert_eq!(port, Some(local_base("/w/a")));
    assert_eq!(claimed_by_others(&ledger, "/w/b"), vec![local_base("/w/a")]);
}

#[test]
fn it_keeps_the_same_port_every_time() {
    let (first, ledger) = local_port(&Ledger::default(), "/w/a", free);
    let (again, _) = local_port(&ledger, "/w/a", |_| true);
    assert_eq!(again, first);
}

#[test]
fn a_port_another_worktree_or_its_own_stack_holds_is_skipped() {
    let base = local_base("/w/a");
    let ledger = with_ports(&Ledger::default(), "/w/b", &[base]);
    let ledger = with_ports(&ledger, "/w/a", &[base + 1]);
    let (port, _) = local_port(&ledger, "/w/a", free);
    assert_eq!(port, Some(base + 2));
}

#[test]
fn its_terminals_learn_it_unless_they_were_given_one() {
    assert_eq!(local_env(Some(41010), &[]), vec![("PORT".to_string(), "41010".to_string()), ("BENTO_PORT".to_string(), "41010".to_string())]);
    let given = [("PORT".to_string(), "8080".to_string())];
    assert_eq!(local_env(Some(41010), &given), vec![("BENTO_PORT".to_string(), "41010".to_string())]);
    assert!(local_env(None, &[]).is_empty());
}

#[test]
fn a_removed_worktree_frees_its_own_port_too() {
    let (_, ledger) = local_port(&Ledger::default(), "/w/gone", free);
    assert!(claimed_by_others(&without_missing(&ledger, |_| false), "/w/b").is_empty());
    assert!(!claimed_by_others(&without_missing(&ledger, |folder| folder == "/w/gone"), "/w/b").is_empty());
}
