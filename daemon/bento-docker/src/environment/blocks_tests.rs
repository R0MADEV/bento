use super::*;

#[test]
fn a_udp_range_is_read_as_one_block() {
    let compose = "services:\n  sfu:\n    ports:\n      - \"7880:7880\"\n      - \"40000-40099:40000-40099/udp\"\n";
    assert_eq!(
        blocks_by_service(compose),
        vec![("sfu".to_string(), vec![PortBlock { host: 40000, container: 40000, count: 100, udp: true }])]
    );
}

#[test]
fn a_single_udp_port_and_a_tcp_range_are_blocks_too() {
    let compose = "services:\n  dns:\n    ports:\n      - \"53:53/udp\"\n      - 127.0.0.1:9000-9001:9000-9001\n";
    assert_eq!(
        blocks_by_service(compose),
        vec![(
            "dns".to_string(),
            vec![
                PortBlock { host: 53, container: 53, count: 1, udp: true },
                PortBlock { host: 9000, container: 9000, count: 2, udp: false },
            ]
        )]
    );
}

#[test]
fn a_port_without_a_host_side_or_with_mismatched_ranges_is_no_block() {
    let compose = "services:\n  x:\n    ports:\n      - \"5000-5010/udp\"\n      - \"6000-6001:7000-7005\"\n";
    assert!(blocks_by_service(compose).is_empty());
}

#[test]
fn a_block_gets_a_free_run_of_host_ports_as_long_as_it_is() {
    let wanted = [PortBlock { host: 40000, container: 40000, count: 3, udp: true }];
    let mut taken = vec![20001];
    let picked = pick_blocks(&wanted, 20000, &[], |port| port == 20004, &mut taken);
    assert_eq!(picked, vec![PortBlock { host: 20005, container: 40000, count: 3, udp: true }]);
    assert!(taken.contains(&20005) && taken.contains(&20006) && taken.contains(&20007));
}

#[test]
fn a_block_keeps_the_host_run_it_already_had() {
    let wanted = [PortBlock { host: 40000, container: 40000, count: 3, udp: true }];
    let kept = [PortBlock { host: 25000, container: 40000, count: 3, udp: true }];
    let mut taken = vec![];
    assert_eq!(pick_blocks(&wanted, 20000, &kept, |_| true, &mut taken)[0].host, 25000);
}

#[test]
fn a_block_is_written_on_the_loopback_with_its_protocol() {
    assert_eq!(block_item(&PortBlock { host: 20005, container: 40000, count: 3, udp: true }), "\"127.0.0.1:20005-20007:40000-40002/udp\"");
    assert_eq!(block_item(&PortBlock { host: 20005, container: 53, count: 1, udp: true }), "\"127.0.0.1:20005:53/udp\"");
    assert_eq!(block_item(&PortBlock { host: 20005, container: 9000, count: 2, udp: false }), "\"127.0.0.1:20005-20006:9000-9001\"");
}

#[test]
fn a_block_holds_each_of_its_host_ports() {
    let block = PortBlock { host: 40000, container: 40000, count: 3, udp: true };
    assert_eq!(block.host_ports(), [40000, 40001, 40002]);
    assert!(PortBlock { count: 0, ..block }.host_ports().is_empty());
}
