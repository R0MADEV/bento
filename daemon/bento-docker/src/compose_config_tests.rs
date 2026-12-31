use super::*;

/// What Docker answered for a compose with `include`, a profile, long and
/// short ports, a variable, UDP on loopback, a range, a static address on a
/// /16, a volume named outside the project and a service on the host network.
const RESOLVED: &str = r#"{
  "name": "cc1",
  "networks": {
    "back": { "name": "cc1_back", "ipam": { "config": [ { "subnet": "10.50.0.0/16" } ] } },
    "default": { "name": "cc1_default", "ipam": {} }
  },
  "services": {
    "dev": { "profiles": ["debug"], "image": "alpine", "networks": { "default": null },
      "ports": [ { "mode": "ingress", "target": 4000, "published": "4000", "protocol": "tcp" } ] },
    "hosty": { "image": "alpine", "network_mode": "host" },
    "web": {
      "build": { "context": "/x", "dockerfile": "Dockerfile" },
      "image": "nginx",
      "environment": { "KC_HOSTNAME": "https://auth.localhost", "UNSET": null },
      "labels": { "traefik.enable": "true", "traefik.http.routers.web.rule": "Host(`shop.localhost`)" },
      "networks": { "back": { "ipv4_address": "10.50.0.5" } },
      "ports": [
        { "mode": "ingress", "target": 80, "published": "8080", "protocol": "tcp" },
        { "mode": "ingress", "target": 81, "published": "8088", "protocol": "tcp" },
        { "mode": "ingress", "host_ip": "127.0.0.1", "target": 5000, "published": "5000", "protocol": "udp" },
        { "mode": "ingress", "target": 6000, "published": "6000", "protocol": "tcp" },
        { "mode": "ingress", "target": 6001, "published": "6001", "protocol": "tcp" },
        { "mode": "ingress", "target": 6002, "published": "6002", "protocol": "tcp" },
        { "mode": "ingress", "target": 9229, "protocol": "tcp" }
      ],
      "volumes": [ { "type": "volume", "source": "data", "target": "/data", "volume": {} } ]
    },
    "worker": { "build": { "context": "/x" }, "networks": { "default": null } }
  },
  "volumes": {
    "cache": { "name": "cc1_cache" },
    "data": { "name": "shared-data" },
    "ext": { "name": "ext", "external": true }
  }
}"#;

fn resolved() -> Resolved {
    parse(RESOLVED).expect("Docker's answer reads")
}

fn service<'a>(stack: &'a Resolved, name: &str) -> &'a ResolvedService {
    stack.services.iter().find(|service| service.name == name).unwrap()
}

#[test]
fn every_port_reads_alike_whatever_syntax_it_was_written_in() {
    let stack = resolved();
    let web = service(&stack, "web");
    assert_eq!(web.ports[0], ResolvedPort { host_ip: None, published: 8080, target: 80, udp: false });
    assert_eq!(web.ports[1].published, 8088, "a variable, as Docker resolved it");
    assert_eq!(web.ports[2], ResolvedPort { host_ip: Some("127.0.0.1".into()), published: 5000, target: 5000, udp: true });
    assert_eq!(web.ports.len(), 6, "a port without a host side is Docker's to pick");
}

#[test]
fn addresses_images_builds_and_the_host_network_are_read() {
    let stack = resolved();
    let web = service(&stack, "web");
    assert_eq!(web.addresses, [("back".to_string(), "10.50.0.5".to_string())]);
    assert_eq!(web.image.as_deref(), Some("nginx"));
    assert!(web.builds);
    assert!(service(&stack, "hosty").host_network);
    assert_eq!(stack.project, "cc1");
}

/// A worktree's container never joins a shared proxy main is behind: it
/// would get main's names and share their traffic.
#[test]
fn a_service_behind_a_shared_traefik_is_kept_out_of_it() {
    let stack = resolved();
    assert_eq!(service(&stack, "web").labels.len(), 2);
    assert_eq!(state_isolation(&stack, "cc1-feat").proxy_off, ["web"]);
}

#[test]
fn a_service_s_environment_is_read_as_docker_resolved_it() {
    let stack = resolved();
    assert_eq!(service(&stack, "web").environment, [("KC_HOSTNAME".to_string(), "https://auth.localhost".to_string())], "one left unset has no value");
    assert!(service(&stack, "hosty").environment.is_empty());
}

#[test]
fn a_profile_s_service_is_part_of_the_stack() {
    let stack = resolved();
    assert_eq!(service(&stack, "dev").ports[0].published, 4000);
}

#[test]
fn the_canonical_compose_is_the_shape_the_planner_reads() {
    let text = canonical(&resolved());
    assert!(text.starts_with("services:\n"), "{text}");
    assert!(text.contains("  web:\n    ports:\n      - \"8080:80\"\n      - \"8088:81\"\n      - \"127.0.0.1:5000:5000/udp\"\n      - \"6000-6002:6000-6002\"\n"), "{text}");
    assert!(text.contains("    networks:\n      back:\n        ipv4_address: 10.50.0.5\n"), "{text}");
    assert!(text.contains("networks:\n  back:\n    ipam:\n      config:\n        - subnet: 10.50.0.0/16\n"), "{text}");
    assert!(!text.contains("  default:"), "a network without a subnet is Docker's: {text}");
}

#[test]
fn the_canonical_compose_lists_its_services_as_planner_services() {
    let text = canonical(&resolved());
    let mut names = Vec::new();
    for service in crate::environment::stack_services(&text) {
        names.push(service.name);
    }
    assert_eq!(names, ["dev", "hosty", "web", "worker"]);
    let ports = crate::isolate_ports::host_ports_by_service(&text);
    assert!(ports.contains(&("web".to_string(), vec![(8080, 80), (8088, 81)])), "{ports:?}");
}

#[test]
fn two_consecutive_ports_stay_two_pages() {
    let json = r#"{"name":"p","services":{"web":{"ports":[
        {"target":3000,"published":"3000","protocol":"tcp"},
        {"target":3001,"published":"3001","protocol":"tcp"}]}}}"#;
    let text = canonical(&parse(json).unwrap());
    assert!(text.contains("      - \"3000:3000\"\n      - \"3001:3001\"\n"), "{text}");
}

#[test]
fn what_the_worktree_builds_and_names_is_its_own() {
    let isolation = state_isolation(&resolved(), "aps-feat-x");
    assert_eq!(isolation.images, [("web".to_string(), "aps-feat-x-web".to_string())]);
    assert_eq!(isolation.volumes, [
        ("data".to_string(), "aps-feat-x_data".to_string()),
        ("ext".to_string(), "aps-feat-x_ext".to_string()),
    ]);
    assert_eq!(isolation.host_network, ["hosty"]);
}

#[test]
fn a_service_building_without_an_image_name_is_already_the_worktree_s() {
    let isolation = state_isolation(&resolved(), "aps-feat-x");
    let mut services = Vec::new();
    for (service, _) in &isolation.images {
        services.push(service.as_str());
    }
    assert!(!services.contains(&"worker"), "Compose names it after the worktree's project");
}

#[test]
fn what_docker_rejects_is_none() {
    assert_eq!(parse("not json"), None);
    assert_eq!(parse("{}"), Some(Resolved::default()));
}

/// The worktree's own image starts as the one main already has: a build
/// main once made (behind a VPN, say) is not redone to start a worktree.
#[test]
fn the_worktree_s_image_starts_as_main_s() {
    let isolation = state_isolation(&resolved(), "aps-feat-x");
    assert_eq!(isolation.seeds, [("nginx".to_string(), "aps-feat-x-web".to_string())]);
}

#[test]
fn only_a_missing_image_is_seeded_and_only_from_one_that_exists() {
    let seeds = vec![
        ("main-a".to_string(), "wt-a".to_string()),
        ("main-b".to_string(), "wt-b".to_string()),
        ("main-c".to_string(), "wt-c".to_string()),
    ];
    let present = ["main-a", "main-b", "wt-b"];
    let to_tag = images_to_seed(&seeds, |image| present.contains(&image));
    assert_eq!(to_tag, [("main-a".to_string(), "wt-a".to_string())]);
}
