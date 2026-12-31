use super::*;
use crate::compose_config::{Resolved, ResolvedPort, ResolvedService};
use crate::environment::PlannedService;

fn service(name: &str) -> ResolvedService {
    ResolvedService { name: name.into(), ..ResolvedService::default() }
}

fn labelled(name: &str, labels: &[(&str, &str)]) -> ResolvedService {
    let mut found = service(name);
    for (label, value) in labels {
        found.labels.push((label.to_string(), value.to_string()));
    }
    found
}

fn traefik(command: &[&str]) -> ResolvedService {
    let mut proxy = service("traefik");
    proxy.image = Some("traefik:v3.6".into());
    for arg in command {
        proxy.command.push(arg.to_string());
    }
    for (published, target) in [(80, 80), (443, 443)] {
        proxy.ports.push(ResolvedPort { host_ip: None, published, target, udp: false });
    }
    proxy.mounts.push(("/p/.devcontainer/traefik/dynamic".into(), "/etc/traefik/dynamic".into()));
    proxy
}

const ZETESIS_COMMAND: [&str; 6] = [
    "--providers.docker=true",
    "--providers.docker.exposedbydefault=false",
    "--entrypoints.web.address=:80",
    "--entrypoints.websecure.address=:443",
    "--providers.file.directory=/etc/traefik/dynamic",
    "--providers.file.watch=true",
];

fn zetesis() -> Resolved {
    let app = labelled(
        "app",
        &[
            ("traefik.enable", "true"),
            ("traefik.http.routers.app.entrypoints", "websecure"),
            ("traefik.http.routers.app.rule", "Host(`app.localhost`)"),
            ("traefik.http.routers.app.service", "app"),
            ("traefik.http.routers.app.tls", "true"),
            ("traefik.http.services.app.loadbalancer.server.port", "3000"),
        ],
    );
    let keycloak = labelled(
        "keycloak",
        &[
            ("traefik.enable", "true"),
            ("traefik.http.routers.keycloak.entrypoints", "websecure"),
            ("traefik.http.routers.keycloak.rule", "Host(`auth.localhost`)"),
            ("traefik.http.routers.keycloak.tls", "true"),
            ("traefik.http.routers.keycloak.middlewares", "secure@docker"),
            ("traefik.http.services.keycloak.loadbalancer.server.port", "8080"),
        ],
    );
    Resolved { project: "zetesis".into(), services: vec![traefik(&ZETESIS_COMMAND), app, keycloak, service("db")], ..Resolved::default() }
}

/// ZetesisPortal: its stack runs its own Traefik; the worktree's has to
/// route the worktree's services without ever seeing main's.
#[test]
fn a_stack_s_own_traefik_is_found_with_its_entrypoints_and_only_sees_the_worktree() {
    let proxy = own_proxy(&zetesis(), "zetesis-feat-x").expect("its own proxy");
    assert_eq!(proxy.service, "traefik");
    assert_eq!(proxy.entrypoints, [("web".to_string(), 80), ("websecure".to_string(), 443)]);
    assert_eq!(proxy.routes_at, "/etc/traefik/bento/bento-worktree.yml");
    assert!(proxy.command.contains(&"--providers.file.directory=/etc/traefik/bento".to_string()), "{:?}", proxy.command);
    assert!(!proxy.command.contains(&"--providers.file.directory=/etc/traefik/dynamic".to_string()), "{:?}", proxy.command);
    assert!(proxy.command.contains(&"--providers.file.watch=true".to_string()));
    assert_eq!(proxy.command.last().unwrap(), "--providers.docker.constraints=Label(`com.docker.compose.project`,`zetesis-feat-x`)");
}

/// ZetesisPortal mounts its files' folder read-only: nothing can be put in
/// it. The project's folder is read inside Bento's instead (Traefik reads a
/// directory's folders too), as it is.
#[test]
fn the_project_s_own_files_are_read_inside_bentos_folder() {
    let proxy = own_proxy(&zetesis(), "zetesis-feat-x").unwrap();
    assert_eq!(proxy.mounts, [("/p/.devcontainer/traefik/dynamic".to_string(), "/etc/traefik/bento/project".to_string())]);
}

#[test]
fn a_traefik_reading_no_directory_is_given_bentos() {
    let stack = Resolved { services: vec![traefik(&["--providers.docker=true", "--entrypoints.web.address=:80"])], ..Resolved::default() };
    let proxy = own_proxy(&stack, "p-feat").unwrap();
    assert!(proxy.command.contains(&"--providers.file.directory=/etc/traefik/bento".to_string()), "{:?}", proxy.command);
    assert_eq!(proxy.routes_at, "/etc/traefik/bento/bento-worktree.yml");
}

#[test]
fn a_stack_without_its_own_traefik_has_none() {
    let shared = Resolved { services: vec![labelled("web", &[("traefik.enable", "true")])], ..Resolved::default() };
    assert!(own_proxy(&shared, "p-feat").is_none(), "the machine's proxy is not the stack's");
    let one_file = Resolved { services: vec![traefik(&["--providers.docker=true", "--providers.file.filename=/etc/t.yml"])], ..Resolved::default() };
    assert!(own_proxy(&one_file, "p-feat").is_none(), "Traefik reads one file or one directory, never both");
}

#[test]
fn the_routes_file_sends_each_router_to_its_service_in_the_worktree() {
    let proxy = own_proxy(&zetesis(), "zetesis-feat-x").unwrap();
    let expected = "\
http:
  routers:
    app:
      entryPoints: [\"websecure\"]
      rule: 'Host(`app.localhost`)'
      service: 'app'
      tls: {}
    keycloak:
      entryPoints: [\"websecure\"]
      middlewares: [\"secure@file\"]
      rule: 'Host(`auth.localhost`)'
      service: 'keycloak'
      tls: {}
  services:
    app:
      loadBalancer:
        servers:
          - url: 'http://app:3000'
    keycloak:
      loadBalancer:
        servers:
          - url: 'http://keycloak:8080'
";
    assert_eq!(proxy.routes, expected);
}

#[test]
fn its_names_are_the_worktree_s_on_the_port_the_worktree_publishes_its_entrypoint() {
    let proxy = own_proxy(&zetesis(), "zetesis-feat-x").unwrap();
    let planned = PlannedService { name: "traefik".into(), container: "wt-traefik".into(), ports: vec![(22804, 80), (22805, 443)], blocks: Vec::new(), addresses: Vec::new() };
    let names = own_names_of(&proxy, &[planned]);
    assert_eq!(names.len(), 2);
    assert_eq!(names[0], OwnName { host: "app.localhost".into(), path: String::new(), own: "https://app.localhost:22805".into() });
    assert_eq!(names[1].own, "https://auth.localhost:22805");
}

/// As Docker's provider: a router naming no service on a container that
/// defines several is left out, never written without one.
#[test]
fn a_router_whose_service_cannot_be_told_is_left_out() {
    let app = labelled(
        "app",
        &[
            ("traefik.http.routers.app.rule", "Host(`app.localhost`)"),
            ("traefik.http.services.app.loadbalancer.server.port", "3000"),
            ("traefik.http.services.storybook.loadbalancer.server.port", "6006"),
        ],
    );
    let stack = Resolved { services: vec![traefik(&ZETESIS_COMMAND), app], ..Resolved::default() };
    let proxy = own_proxy(&stack, "p-feat").unwrap();
    assert!(!proxy.routes.contains("routers"), "{}", proxy.routes);
    assert!(proxy.hosts.is_empty());
}
