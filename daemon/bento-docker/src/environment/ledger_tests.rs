use super::*;

fn ledger(entries: &[(&str, &[u16])]) -> Ledger {
    let mut ledger = Ledger::default();
    for (path, ports) in entries {
        ledger = with_ports(&ledger, path, ports);
    }
    ledger
}

#[test]
fn the_ports_of_every_other_worktree_are_claimed() {
    let book = ledger(&[("/a", &[20100, 20101]), ("/b", &[22400]), ("/c", &[20100])]);
    assert_eq!(claimed_by_others(&book, "/a"), vec![22400, 20100]);
}

#[test]
fn recording_a_worktree_replaces_what_it_had() {
    let book = ledger(&[("/a", &[1, 2]), ("/a", &[3])]);
    assert_eq!(claimed_by_others(&book, "/z"), vec![3]);
}

#[test]
fn a_worktree_no_longer_on_disk_frees_its_ports() {
    let book = ledger(&[("/gone", &[1]), ("/here", &[2])]);
    let kept = without_missing(&book, |path| path == "/here");
    assert_eq!(claimed_by_others(&kept, "/z"), vec![2]);
}

#[test]
fn the_ledger_reads_back_what_it_wrote() {
    let book = ledger(&[("/a", &[1, 2]), ("/b", &[3])]);
    assert_eq!(parse_ledger(&ledger_text(&book)), book);
}

#[test]
fn an_unreadable_ledger_is_an_empty_one() {
    assert_eq!(parse_ledger("{not json"), Ledger::default());
}

#[test]
fn the_subnets_other_worktrees_and_mains_use_are_claimed() {
    let book = with_entry(&Ledger::default(), "/a", &[1], &["10.189.21.0/24".to_string()]);
    let book = with_entry(&book, "/main#main", &[], &["10.189.20.0/24".to_string()]);
    assert_eq!(claimed_subnets(&book, "/b"), vec!["10.189.21.0/24".to_string(), "10.189.20.0/24".to_string()]);
    assert_eq!(claimed_subnets(&book, "/a"), vec!["10.189.20.0/24".to_string()]);
}

#[test]
fn a_ledger_written_before_subnets_reads_with_none() {
    let book = parse_ledger("[{\"path\":\"/a\",\"ports\":[1]}]");
    assert_eq!(claimed_by_others(&book, "/z"), vec![1]);
    assert!(claimed_subnets(&book, "/z").is_empty());
}

#[test]
fn a_main_checkout_entry_goes_with_its_folder() {
    let book = with_entry(&Ledger::default(), "/gone#main", &[], &["10.0.0.0/24".to_string()]);
    assert!(claimed_subnets(&without_missing(&book, |_| false), "/z").is_empty());
}
