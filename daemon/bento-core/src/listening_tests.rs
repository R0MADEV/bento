use super::*;
use std::collections::HashSet;

#[test]
fn lsof_tells_each_process_and_the_ports_it_listens_on() {
    let text = "p639\nf10\nn*:49537\nf11\nn[::1]:49537\np683\nf9\nn127.0.0.1:5173\n";
    assert_eq!(parse_lsof(text), vec![(639, 49537), (639, 49537), (683, 5173)]);
}

#[test]
fn netstat_on_windows_tells_the_listening_ports_and_their_process() {
    let text = "\r\nActive Connections\r\n\r\n  Proto  Local Address          Foreign Address        State           PID\r\n  TCP    0.0.0.0:5173           0.0.0.0:0              LISTENING       4120\r\n  TCP    127.0.0.1:50000        127.0.0.1:50001        ESTABLISHED     4120\r\n  TCP    [::]:3000              [::]:0                 LISTENING       77\r\n";
    assert_eq!(parse_netstat(text), vec![(4120, 5173), (77, 3000)]);
}

#[test]
fn proc_net_tcp_on_linux_tells_the_listening_sockets() {
    let text = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 31337 1 0000000000000000 100 0 0 10 0\n   1: 0100007F:1F90 0100007F:9C40 01 00000000:00000000 00:00000000 00000000  1000        0 4242 1 0000000000000000 100 0 0 10 0\n";
    assert_eq!(parse_proc_tcp(text), vec![(31337, 3000)]);
}

#[test]
fn a_socket_link_names_its_inode() {
    assert_eq!(socket_inode("socket:[31337]"), Some(31337));
    assert_eq!(socket_inode("/dev/null"), None);
}

#[test]
fn only_the_ports_of_the_given_processes_count_each_once_in_order() {
    let pairs = [(10, 5173), (11, 3000), (99, 8080), (10, 5173)];
    let pids: HashSet<u32> = [10, 11].into_iter().collect();
    assert_eq!(ports_of(&pairs, &pids), vec![3000, 5173]);
}

#[test]
fn a_terminal_owns_every_process_below_it() {
    let parents = [(2, 1), (3, 2), (4, 3), (9, 8)];
    let owned = descendants(&[1], &parents);
    let expected: HashSet<u32> = [1, 2, 3, 4].into_iter().collect();
    assert_eq!(owned, expected);
}

#[test]
fn a_terminal_of_the_task_or_opened_inside_its_folder_is_the_worktrees() {
    let scope = "task:/w/app-1";
    assert!(in_worktree("/anywhere", Some(scope), "/w/app-1", scope));
    assert!(in_worktree("/w/app-1", None, "/w/app-1", scope));
    assert!(in_worktree("/w/app-1/web", None, "/w/app-1", scope));
    assert!(in_worktree("C:\\w\\app-1\\web", None, "C:\\w\\app-1", scope));
}

#[test]
fn a_terminal_of_a_sibling_folder_is_not_the_worktrees() {
    let scope = "task:/w/app-1";
    assert!(!in_worktree("/w/app-10", None, "/w/app-1", scope));
    assert!(!in_worktree("/w/other", Some("task:/w/other"), "/w/app-1", scope));
}
