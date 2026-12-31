use super::*;
use crate::test_support::{SAMPLE, SAMPLE_NO_SUBNET};
use super::blocks::PortBlock;

fn free(_: u16) -> bool {
    false
}

fn input<'a>(base: &'a str, subnets: &'a [Subnet]) -> PlanInput<'a> {
    PlanInput { worktree_dir: "wt", base, main_override: "", previous: "", siblings: &[], subnets, layers: &[], known: &[], claimed: &[] }
}

fn nixon_subnet() -> &'static [Subnet] {
    static SUBNETS: std::sync::OnceLock<Vec<Subnet>> = std::sync::OnceLock::new();
    SUBNETS.get_or_init(|| {
        let cidr = |text: &str| Cidr::parse(text).unwrap();
        vec![Subnet { network: "nixon-network".into(), main: cidr("10.189.20.0/24"), own: cidr("10.189.22.0/24") }]
    })
}

#[test]
fn every_service_is_read_with_its_static_ip_when_it_has_one() {
    let services = stack_services(SAMPLE);
    assert_eq!(
        services,
        vec![
            StackService { name: "app".into(), addresses: vec![("nixon-network".into(), "10.189.20.10".into())] },
            StackService { name: "typesense".into(), addresses: vec![("nixon-network".into(), "10.189.20.6".into())] },
        ]
    );
}

#[test]
fn a_stack_without_static_ips_still_lists_its_services() {
    assert_eq!(stack_services(SAMPLE_NO_SUBNET), vec![StackService { name: "web".into(), addresses: vec![] }]);
}

#[test]
fn services_of_a_stack_skip_its_other_sections_and_comments() {
    let compose = "services:\n  # the api\n  api:\n    image: x\nvolumes:\n  data:\n";
    assert_eq!(stack_services(compose), vec![StackService { name: "api".into(), addresses: vec![] }]);
}

#[test]
fn the_ports_of_main_and_of_every_other_worktree_are_reserved() {
    let base = "services:\n  web:\n    ports:\n      - \"8080:80\"\n";
    let main_override = "services:\n  web:\n    ports:\n      - \"9090:90\"\n";
    let sibling = "services:\n  web:\n    ports: !override\n      - \"127.0.0.1:20105:80\"\n".to_string();
    assert_eq!(reserved_ports(base, main_override, &[sibling]), vec![8080, 9090, 20105]);
}

#[test]
fn a_service_with_a_static_ip_moves_to_the_worktree_subnet() {
    let plan = plan_worktree(&input(SAMPLE, nixon_subnet()), free);
    let typesense = &plan.services[1];
    assert_eq!(typesense.name, "typesense");
    assert_eq!(typesense.container, "wt-typesense");
    assert_eq!(typesense.addresses, vec![Address { network: "nixon-network".into(), main_ip: "10.189.20.6".into(), ip: "10.189.22.6".into() }]);
    // 20000 + subnet offset (2) × 100 + the address's last octet.
    assert_eq!(typesense.ports, vec![(20206, 8108)]);
}

#[test]
fn a_service_publishing_nothing_gets_no_ports() {
    let plan = plan_worktree(&input(SAMPLE, nixon_subnet()), free);
    assert!(plan.services[0].ports.is_empty());
}

#[test]
fn a_stack_without_static_ips_keeps_its_network_and_gets_free_ports() {
    let plan = plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free);
    let web = &plan.services[0];
    assert!(web.addresses.is_empty());
    assert_eq!(web.container, "wt-web");
    let base = 20000 + stable_port_offset("wt") * 100;
    assert_eq!(web.ports, vec![(base, 3000)]);
}

#[test]
fn a_port_another_worktree_holds_is_never_given_again() {
    let base = 20000 + stable_port_offset("wt") * 100;
    let sibling = format!("services:\n  web:\n    ports: !override\n      - \"127.0.0.1:{base}:3000\"\n");
    let siblings = [sibling];
    let plan = plan_worktree(&PlanInput { siblings: &siblings, ..input(SAMPLE_NO_SUBNET, &[]) }, free);
    assert_eq!(plan.services[0].ports, vec![(base + 1, 3000)]);
}

#[test]
fn a_worktree_keeps_the_ports_it_already_had() {
    let previous = "services:\n  web:\n    ports: !override\n      - \"127.0.0.1:24444:3000\"\n";
    let plan = plan_worktree(&PlanInput { previous, ..input(SAMPLE_NO_SUBNET, &[]) }, |_| true);
    assert_eq!(plan.services[0].ports, vec![(24444, 3000)]);
}

// The plan without its tag's labels (`the_override_tags_every_service_with_its_plan`).
fn without_tag(yaml: &str) -> String {
    let mut kept = String::new();
    for line in yaml.lines() {
        let is_tag = line.trim_start().starts_with(PLAN_LABEL) || line == "    labels:";
        if is_tag {
            continue;
        }
        kept.push_str(line);
        kept.push('\n');
    }
    kept
}

#[test]
fn the_override_of_a_stack_with_static_ips_moves_its_subnet_and_addresses() {
    let plan = plan_worktree(&input(SAMPLE, nixon_subnet()), free);
    let yaml = without_tag(&override_yaml(&plan, None));
    // SAMPLE fixes its project name (`name: nixon_devcontainer`): the worktree's is its own.
    let expected = concat!(
        "name: wt\n",
        "networks:\n  nixon-network:\n    ipam:\n      config:\n        - subnet: 10.189.22.0/24\n\n",
        "services:\n",
        "  app:\n",
        "    container_name: wt-app\n",
        "    environment:\n",
        "      BENTO_SERVICE_APP: \"10.189.22.10\"\n",
        "      BENTO_SERVICE_TYPESENSE: \"10.189.22.6\"\n",
        "    networks:\n      nixon-network:\n        ipv4_address: 10.189.22.10\n",
        "  typesense:\n",
        "    container_name: wt-typesense\n",
        "    ports: !override\n      - \"127.0.0.1:20206:8108\"\n",
        "    environment:\n",
        "      BENTO_SERVICE_APP: \"10.189.22.10\"\n",
        "      BENTO_SERVICE_TYPESENSE: \"10.189.22.6\"\n",
        "    networks:\n      nixon-network:\n        ipv4_address: 10.189.22.6\n",
    );
    assert_eq!(yaml, expected);
}

#[test]
fn the_override_of_a_stack_without_static_ips_names_each_service_by_its_name() {
    let plan = plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free);
    let base = 20000 + stable_port_offset("wt") * 100;
    assert_eq!(
        without_tag(&override_yaml(&plan, None)),
        format!(
            "services:\n  web:\n    container_name: wt-web\n    ports: !override\n      - \"127.0.0.1:{base}:3000\"\n    environment:\n      BENTO_SERVICE_WEB: \"web\"\n"
        )
    );
}

#[test]
fn the_override_mounts_the_main_repository_for_git_inside_the_containers() {
    let plan = plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free);
    let yaml = override_yaml(&plan, Some("/repo/.git"));
    assert!(yaml.contains("    volumes:\n      - /repo/.git:/repo/.git:ro\n"), "{yaml}");
}

/// A build of the branch must never replace the image main runs, nor its
/// data share a volume named outside the project.
#[test]
fn the_override_gives_the_worktree_its_own_images_and_volumes() {
    let mut plan = plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free);
    plan.state = crate::compose_config::StateIsolation {
        images: vec![("web".into(), "app-feat-x-web".into())],
        volumes: vec![("data".into(), "app-feat-x_data".into())],
        host_network: vec![],
        seeds: vec![],
        proxy_off: vec![],
    };
    let yaml = override_yaml(&plan, None);
    assert!(yaml.contains("  web:\n    container_name: wt-web\n    image: app-feat-x-web\n"), "{yaml}");
    assert!(yaml.ends_with("volumes:\n  data:\n    name: app-feat-x_data\n    external: false\n"), "{yaml}");
}

/// A worktree's service never joins the shared Traefik main's is behind.
#[test]
fn the_override_keeps_a_service_out_of_a_shared_traefik() {
    let mut plan = plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free);
    let first = plan.services[0].name.clone();
    plan.state.proxy_off = vec![first.clone()];
    let yaml = override_yaml(&plan, None);
    assert!(yaml.contains("    labels:\n      traefik.enable: \"false\"\n"), "{yaml}");
    assert_eq!(yaml.matches("traefik.enable").count(), 1, "only its own service: {yaml}");
}

/// Every service carries the plan's tag: a container made from an earlier
/// plan is told apart, whatever changed (`devcontainer::applied`).
#[test]
fn the_override_tags_every_service_with_its_plan() {
    let mut plan = plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free);
    let yaml = override_yaml(&plan, None);
    let tag = plan_tag_of(&yaml).expect("a tag");
    assert_eq!(tag.len(), 16, "{yaml}");
    assert_eq!(yaml.matches(&format!("bento.plan: \"{tag}\"")).count(), plan.services.len(), "{yaml}");
    assert_eq!(plan_tag_of(&override_yaml(&plan, None)), Some(tag.clone()), "the same plan, the same tag");
    plan.environment = vec![(plan.services[0].name.clone(), vec![("A".into(), "b".into())])];
    assert_ne!(plan_tag_of(&override_yaml(&plan, None)), Some(tag), "a changed plan, another tag");
}

/// The stack's own proxy runs the planned command and reads Bento's routes
/// file where it reads its files, beside main's `.git`.
#[test]
fn the_override_gives_the_stack_s_own_proxy_its_command_and_routes() {
    let mut plan = plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free);
    let first = plan.services[0].name.clone();
    plan.own_proxy = Some(crate::stack_proxy::OwnProxy {
        service: first.clone(),
        command: vec!["--providers.docker=true".into(), "--providers.docker.constraints=Label(`a`,`b`)".into()],
        routes_at: "/etc/traefik/dynamic/bento-worktree.yml".into(),
        routes_file: "/home/me/.bento/stacks/wt.traefik.yml".into(),
        ..Default::default()
    });
    let yaml = override_yaml(&plan, Some("/r/.git"));
    assert!(yaml.contains("    command:\n      - \"--providers.docker=true\"\n      - \"--providers.docker.constraints=Label(`a`,`b`)\"\n"), "{yaml}");
    assert!(yaml.contains("    volumes:\n      - /r/.git:/r/.git:ro\n      - \"/home/me/.bento/stacks/wt.traefik.yml:/etc/traefik/dynamic/bento-worktree.yml:ro\"\n"), "{yaml}");
    assert_eq!(yaml.matches("    command:").count(), 1, "only the proxy's: {yaml}");
}

/// A service told main's address is told the worktree's, in the plan alone;
/// `$` stays a dollar (Compose reads `$$` as one).
#[test]
fn the_override_gives_a_service_its_own_addresses() {
    let mut plan = plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free);
    let first = plan.services[0].name.clone();
    plan.environment = vec![(first.clone(), vec![("KC_HOSTNAME".into(), "http://localhost:20105".into()), ("ODD".into(), "a\"b$c".into())])];
    let yaml = override_yaml(&plan, None);
    let mut block = String::new();
    let mut inside = false;
    for line in yaml.lines() {
        let is_service = line.starts_with("  ") && !line.starts_with("   ");
        if is_service {
            inside = line == format!("  {first}:");
            continue;
        }
        if inside && line.starts_with("    ") {
            block.push_str(line);
            block.push('\n');
        }
    }
    assert!(block.contains("    environment:\n"), "{yaml}");
    assert!(block.contains("      KC_HOSTNAME: \"http://localhost:20105\"\n"), "{yaml}");
    assert!(block.contains("      ODD: \"a\\\"b$$c\"\n"), "{yaml}");
    assert_eq!(yaml.matches("KC_HOSTNAME").count(), 1, "only its own service: {yaml}");
}

/// A Windows path is not a path inside a Linux container, and `C:` reads
/// as a volume's separator: such a mount would stop the stack.
#[test]
fn a_repository_on_windows_is_not_mounted_into_the_containers() {
    let plan = plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free);
    let yaml = override_yaml(&plan, Some("C:\\work\\app\\.git"));
    assert!(!yaml.contains("volumes:"), "{yaml}");
}

#[test]
fn only_services_with_a_static_ip_need_their_main_address_redirected() {
    let plan = plan_worktree(&input(SAMPLE, nixon_subnet()), free);
    assert_eq!(
        redirect_moves(&plan),
        vec![
            ("app".to_string(), "10.189.20.10".to_string(), "10.189.22.10".to_string()),
            ("typesense".to_string(), "10.189.20.6".to_string(), "10.189.22.6".to_string()),
        ]
    );
    assert!(redirect_moves(&plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free)).is_empty());
}

const SFU: &str = "services:\n  sfu:\n    ports:\n      - \"7880:7880\"\n      - \"40000-40099:40000-40099/udp\"\n";

#[test]
fn a_udp_range_moves_to_a_free_run_of_its_own() {
    let plan = plan_worktree(&input(SFU, &[]), free);
    let sfu = &plan.services[0];
    let base = 20000 + stable_port_offset("wt") * 100;
    assert_eq!(sfu.ports, vec![(base, 7880)]);
    assert_eq!(sfu.blocks, vec![PortBlock { host: base + 1, container: 40000, count: 100, udp: true }]);
}

#[test]
fn the_ranges_of_main_and_of_other_worktrees_are_reserved_too() {
    let sibling = "services:\n  sfu:\n    ports: !override\n      - \"127.0.0.1:21000-21001:40000-40001/udp\"\n".to_string();
    let reserved = reserved_ports(SFU, "", &[sibling]);
    assert!(reserved.contains(&40000) && reserved.contains(&40099), "{reserved:?}");
    assert!(reserved.contains(&21000) && reserved.contains(&21001), "{reserved:?}");
}

#[test]
fn the_override_publishes_a_range_beside_the_pages() {
    let plan = plan_worktree(&input(SFU, &[]), free);
    let base = 20000 + stable_port_offset("wt") * 100;
    let yaml = override_yaml(&plan, None);
    let expected = format!(
        "    ports: !override\n      - \"127.0.0.1:{base}:7880\"\n      - \"127.0.0.1:{}-{}:40000-40099/udp\"\n",
        base + 1,
        base + 100
    );
    assert!(yaml.contains(&expected), "{yaml}");
}

#[test]
fn a_service_publishing_only_a_range_still_gets_its_ports_block() {
    let compose = "services:\n  media:\n    ports:\n      - \"50000-50001:50000-50001/udp\"\n";
    let yaml = override_yaml(&plan_worktree(&input(compose, &[]), free), None);
    assert!(yaml.contains("    ports: !override\n      - \"127.0.0.1:"), "{yaml}");
}

#[test]
fn a_stack_that_names_its_project_gets_the_worktree_name_instead() {
    let compose = format!("name: nixon\n{SAMPLE_NO_SUBNET}");
    let plan = plan_worktree(&input(&compose, &[]), free);
    assert_eq!(plan.project.as_deref(), Some("wt"));
    assert!(override_yaml(&plan, None).starts_with("name: wt\nservices:\n"));
}

#[test]
fn a_stack_without_a_project_name_keeps_the_folder_one() {
    let plan = plan_worktree(&input(SAMPLE_NO_SUBNET, &[]), free);
    assert_eq!(plan.project, None);
}

const RECIPE: &str = "services:\n  web:\n    ports:\n      - \"${BENTO_HOST_9229:-9229}:9229\"\n  keycloak:\n    image: keycloak\n    ports:\n      - \"${BENTO_HOST_8080:-8080}:8080\"\n";

#[test]
fn a_service_a_layer_adds_is_planned_with_its_ports() {
    let layers = [RECIPE.to_string()];
    let plan = plan_worktree(&PlanInput { layers: &layers, ..input(SAMPLE_NO_SUBNET, &[]) }, free);
    let keycloak = &plan.services[1];
    assert_eq!(keycloak.name, "keycloak");
    assert_eq!(keycloak.container, "wt-keycloak");
    assert_eq!(keycloak.ports.len(), 1);
    assert_eq!(keycloak.ports[0].1, 8080);
}

#[test]
fn a_port_a_layer_adds_to_a_base_service_joins_its_own() {
    let layers = [RECIPE.to_string()];
    let plan = plan_worktree(&PlanInput { layers: &layers, ..input(SAMPLE_NO_SUBNET, &[]) }, free);
    let web = &plan.services[0];
    let mut containers = Vec::new();
    for &(_, container) in &web.ports {
        containers.push(container);
    }
    assert_eq!(containers, vec![3000, 9229]);
}

#[test]
fn a_known_host_port_is_kept_where_the_worktree_had_no_override() {
    let layers = [RECIPE.to_string()];
    let known = [(8080, 20104)];
    let plan = plan_worktree(&PlanInput { layers: &layers, known: &known, ..input(SAMPLE_NO_SUBNET, &[]) }, |_| true);
    assert_eq!(plan.services[1].ports, vec![(20104, 8080)]);
}

#[test]
fn a_layer_service_is_published_on_the_loopback_too() {
    let layers = [RECIPE.to_string()];
    let yaml = override_yaml(&plan_worktree(&PlanInput { layers: &layers, ..input(SAMPLE_NO_SUBNET, &[]) }, free), None);
    assert!(yaml.contains("  keycloak:\n    container_name: wt-keycloak\n    ports: !override\n      - \"127.0.0.1:"), "{yaml}");
}

#[test]
fn a_port_another_projects_worktree_holds_is_never_given_again() {
    let base = 20000 + stable_port_offset("wt") * 100;
    let claimed = [base];
    let plan = plan_worktree(&PlanInput { claimed: &claimed, ..input(SAMPLE_NO_SUBNET, &[]) }, free);
    assert_eq!(plan.services[0].ports, vec![(base + 1, 3000)]);
}

#[test]
fn the_host_ports_a_layer_declares_are_mains_and_never_given() {
    let layers = ["services:\n  worker:\n    ports:\n      - \"9000:9000\"\n  keycloak:\n    ports:\n      - \"${BENTO_HOST_8080:-8080}:8080\"\n".to_string()];
    let plan = plan_worktree(&PlanInput { layers: &layers, ..input(SAMPLE_NO_SUBNET, &[]) }, free);
    for service in &plan.services {
        for &(host, _) in &service.ports {
            assert!(host != 9000 && host != 8080, "{service:?}");
        }
    }
    assert_eq!(layer_hosts(&layers), vec![9000, 8080]);
}

/// Only the first network and a /24 were moved: a second static network, or
/// a /16, kept main's subnet and Docker refused to start the worktree.
const TWO_NETWORKS: &str = "services:\n  api:\n    networks:\n      back:\n        ipv4_address: 10.50.3.5\n      front:\n        ipv4_address: 10.189.10.7\nnetworks:\n  back:\n    ipam:\n      config:\n        - subnet: 10.50.0.0/16\n  front:\n    ipam:\n      config:\n        - subnet: 10.189.10.0/24\n";

fn two_subnets() -> &'static [Subnet] {
    static SUBNETS: std::sync::OnceLock<Vec<Subnet>> = std::sync::OnceLock::new();
    SUBNETS.get_or_init(|| {
        let cidr = |text: &str| Cidr::parse(text).unwrap();
        vec![
            Subnet { network: "back".into(), main: cidr("10.50.0.0/16"), own: cidr("10.51.0.0/16") },
            Subnet { network: "front".into(), main: cidr("10.189.10.0/24"), own: cidr("10.189.11.0/24") },
        ]
    })
}

#[test]
fn every_network_fixing_its_subnet_is_read_whatever_its_size() {
    let networks = static_networks(TWO_NETWORKS);
    let mut read = Vec::new();
    for (name, cidr) in networks {
        read.push(format!("{name} {cidr}"));
    }
    assert_eq!(read, ["back 10.50.0.0/16", "front 10.189.10.0/24"]);
}

#[test]
fn each_address_moves_to_its_own_network_s_subnet_at_the_same_offset() {
    let plan = plan_worktree(&input(TWO_NETWORKS, two_subnets()), free);
    let mut moved = Vec::new();
    for address in &plan.services[0].addresses {
        moved.push(format!("{} {}", address.network, address.ip));
    }
    assert_eq!(moved, ["back 10.51.3.5", "front 10.189.11.7"]);
    let yaml = override_yaml(&plan, None);
    assert!(yaml.starts_with("networks:\n  back:\n    ipam:\n      config:\n        - subnet: 10.51.0.0/16\n  front:\n    ipam:\n      config:\n        - subnet: 10.189.11.0/24\n\n"), "{yaml}");
    assert!(yaml.contains("    networks:\n      back:\n        ipv4_address: 10.51.3.5\n      front:\n        ipv4_address: 10.189.11.7\n"), "{yaml}");
}

/// Planned again, a worktree keeps every port it had: a service listed
/// earlier (app) gaining ports took litellm's, and litellm moved.
#[test]
fn a_port_a_service_had_is_never_given_to_another_planned_before_it() {
    let base = "services:\n  app:\n    ports:\n      - \"3000:3000\"\n      - \"8000:8000\"\n  litellm:\n    ports:\n      - \"4000:4000\"\n";
    // Litellm had exactly the port app would take first.
    let first = 20000 + stable_port_offset("wt") * 100;
    let previous = format!("services:\n  litellm:\n    ports: !override\n      - \"127.0.0.1:{first}:4000\"\n");
    let plan = plan_worktree(&PlanInput { previous: &previous, ..input(base, &[]) }, free);
    let litellm = plan.services.iter().find(|service| service.name == "litellm").unwrap();
    assert_eq!(litellm.ports, vec![(first, 4000)]);
    let app = plan.services.iter().find(|service| service.name == "app").unwrap();
    for (host, _) in &app.ports {
        assert_ne!(*host, first, "{:?}", app.ports);
    }
}
