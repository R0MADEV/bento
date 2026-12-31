//! Whether a worktree's devcontainer runs the plan Bento has for it now: a
//! re-plan (ports reserved again, a service added) changes the plan but not
//! the containers already made from the old one, and VS Code's tool reuses
//! those as they are. The services found behind are what starting it again
//! has to make anew; compose itself keeps every other one as it is.

use crate::Container;

/// The services of `plan` whose containers (the worktree's, `containers`)
/// do not publish what it says: none made yet, or running with other ports.
/// A stopped one shows no ports and is not judged.
pub fn pending_services(plan: &str, containers: &[Container]) -> Vec<String> {
    let mut pending = Vec::new();
    let tag = crate::environment::plan_tag_of(plan).unwrap_or_default();
    let tagged = tagged_services(plan);
    for (service, planned) in crate::isolate_ports::host_ports_by_service(plan) {
        let Some(container) = containers.iter().find(|container| container.service == service) else {
            pending.push(service);
            continue;
        };
        if !container.is_running() {
            continue;
        }
        let published = published_pairs(&container.ports);
        let runs_the_plan = planned.iter().all(|pair| published.contains(pair));
        if !runs_the_plan {
            pending.push(service);
        }
    }
    for container in containers {
        let behind = container.is_running() && tagged.contains(&container.service) && container.plan != tag;
        if behind && !pending.contains(&container.service) {
            pending.push(container.service.clone());
        }
    }
    pending
}

// The services of a written plan that carry its tag (Bento's helpers added
// after it do not).
fn tagged_services(plan: &str) -> Vec<String> {
    let marker = format!("{}:", crate::environment::PLAN_LABEL);
    let mut tagged = Vec::new();
    let mut current = String::new();
    for line in plan.lines() {
        let is_service = line.starts_with(SERVICE_INDENT) && !line.starts_with(FIELD_INDENT) && line.trim_end().ends_with(':');
        if is_service {
            current = line.trim().trim_end_matches(':').to_string();
            continue;
        }
        if line.trim_start().starts_with(&marker) && !current.is_empty() && !tagged.contains(&current) {
            tagged.push(current.clone());
        }
    }
    tagged
}

const SERVICE_INDENT: &str = "  ";
const FIELD_INDENT: &str = "   ";

/// The services of the worktree at `worktree` that do not run its plan now,
/// as its containers are this moment.
pub fn pending(worktree: &str) -> Vec<String> {
    let Some(plan) = crate::stack_files::devcontainer_plan_text(worktree) else {
        return Vec::new();
    };
    pending_services(&plan, &crate::task_containers(worktree, &crate::list()))
}

// `(host, container)` of each port `docker ps` shows published.
fn published_pairs(ports: &str) -> Vec<(u16, u16)> {
    let mut pairs = Vec::new();
    for port in crate::ps_ports::ps_ports(ports) {
        let Some(host) = port.host else { continue };
        pairs.push((host, port.container));
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str = "services:\n  app:\n    ports:\n      - \"20110:3000\"\n  litellm:\n    ports:\n      - \"20112:4000\"\n  keycloak:\n    ports:\n      - \"20105:8080\"\n  redis:\n    ports:\n      - \"20109:6379\"\n";

    fn running(service: &str, ports: &str) -> Container {
        Container { service: service.into(), state: "running".into(), ports: ports.into(), ..Container::default() }
    }

    /// konect: app was made before it had a port, litellm kept an old one,
    /// keycloak was never made, redis runs as planned.
    #[test]
    fn the_services_not_running_the_plan_are_the_ones_to_make_anew() {
        let containers = [
            running("app", ""),
            running("litellm", "127.0.0.1:20111->4000/tcp"),
            running("redis", "127.0.0.1:20109->6379/tcp, [::1]:20109->6379/tcp"),
        ];
        assert_eq!(pending_services(PLAN, &containers), ["app", "litellm", "keycloak"]);
    }

    /// ZetesisPortal: a re-plan gave its proxy a command and a routes file;
    /// its ports were the same, and the container went on with the old ones.
    #[test]
    fn a_container_made_from_an_earlier_plan_is_made_anew() {
        let plan = "services:\n  app:\n    labels:\n      bento.plan: \"new1\"\n    ports:\n      - \"20110:3000\"\n  proxy:\n    labels:\n      bento.plan: \"new1\"\n";
        let mut app = running("app", "127.0.0.1:20110->3000/tcp");
        app.plan = "new1".into();
        let mut proxy = running("proxy", "");
        proxy.plan = "old0".into();
        assert_eq!(pending_services(plan, &[app, proxy]), ["proxy"]);
    }

    #[test]
    fn a_devcontainer_running_its_plan_has_nothing_to_make_anew() {
        let containers = [
            running("app", "127.0.0.1:20110->3000/tcp"),
            running("litellm", "127.0.0.1:20112->4000/tcp"),
            running("keycloak", "0.0.0.0:20105->8080/tcp, [::]:20105->8080/tcp"),
            Container { service: "redis".into(), state: "exited".into(), ..Container::default() },
        ];
        assert!(pending_services(PLAN, &containers).is_empty());
    }
}
