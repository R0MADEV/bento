//! Whether each page of a worktree can open, and if not, why, said where its
//! pages are listed: any stack, nothing known about the project. A port the
//! plan publishes can lead nowhere because its container is stopped, never
//! made, or running with nothing listening on that port (a devcontainer's
//! dev server is started by whoever works in it).

use serde::Serialize;

use crate::Container;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PageState {
    /// Something listens on it: the page opens.
    Serving,
    /// Its container runs, but nothing listens on `port` inside it.
    NotListening { service: String, port: u16 },
    /// Its container is not running.
    Stopped { service: String },
    /// No container was made for it yet.
    NotCreated { service: String },
}

/// The state of the page on a worktree's `host_port`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct PageCheck {
    pub host_port: u16,
    pub state: PageState,
}

/// The state of `service`'s page on `port` inside its container, from its
/// container (none when not made) and the ports listening in it.
pub fn state_of(service: &str, port: u16, container: Option<&Container>, listening: &[u16]) -> PageState {
    let Some(container) = container else { return PageState::NotCreated { service: service.to_string() } };
    if !container.is_running() {
        return PageState::Stopped { service: service.to_string() };
    }
    if !listening.contains(&port) {
        return PageState::NotListening { service: service.to_string(), port };
    }
    PageState::Serving
}

/// The state of every page the worktree's plan publishes, as its
/// containers are now.
pub fn page_checks(worktree: &str) -> Vec<PageCheck> {
    let plan = crate::stack_files::plan_text(worktree);
    let containers = crate::task_containers(worktree, &crate::list());
    let mut checks = Vec::new();
    for (service, ports) in crate::isolate_ports::host_ports_by_service(&plan) {
        let container = containers.iter().find(|container| container.service == service);
        let listening = listening_of(container);
        for (host_port, container_port) in ports {
            checks.push(PageCheck { host_port, state: state_of(&service, container_port, container, &listening) });
        }
    }
    checks
}

/// The state of each of `pages` (as the worktree's lists show them), in
/// their order: the page on the host port its URL names.
pub fn page_states(worktree: &str, pages: &[crate::port_probe::ServiceUrl]) -> Vec<PageState> {
    states_for(&page_checks(worktree), pages)
}

/// `checks` laid on `pages`: a page whose port none of them names opens.
pub fn states_for(checks: &[PageCheck], pages: &[crate::port_probe::ServiceUrl]) -> Vec<PageState> {
    let mut states = Vec::with_capacity(pages.len());
    for page in pages {
        let port = crate::pages::url_port(&page.url);
        states.push(state_on(checks, port));
    }
    states
}

// The state of the page on `port`; one no check names opens.
fn state_on(checks: &[PageCheck], port: Option<u16>) -> PageState {
    for check in checks {
        if Some(check.host_port) == port {
            return check.state.clone();
        }
    }
    PageState::Serving
}

// What listens in a running container; nothing in a stopped or missing one.
fn listening_of(container: Option<&Container>) -> Vec<u16> {
    let Some(container) = container else { return Vec::new() };
    if !container.is_running() {
        return Vec::new();
    }
    crate::gateway_docker::container_listening_ports(&container.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(state: &str) -> Container {
        Container { service: "app".into(), state: state.into(), ..Container::default() }
    }

    #[test]
    fn a_page_opens_when_something_listens_on_its_port() {
        assert_eq!(state_of("app", 3000, Some(&container("running")), &[3000, 8000]), PageState::Serving);
    }

    /// konect's devcontainer: `app` sleeps until its dev server is started.
    #[test]
    fn a_running_container_with_nothing_on_the_port_says_so() {
        assert_eq!(
            state_of("app", 3000, Some(&container("running")), &[2345]),
            PageState::NotListening { service: "app".into(), port: 3000 }
        );
    }

    #[test]
    fn each_page_gets_the_state_of_its_port_in_its_order() {
        let page = |url: &str| crate::port_probe::ServiceUrl { service: "x".into(), url: url.into() };
        let checks = [PageCheck { host_port: 20110, state: PageState::Stopped { service: "app".into() } }];
        let pages = [page("http://localhost:20105/admin/"), page("http://localhost:20110/aps/"), page("not a url")];
        assert_eq!(states_for(&checks, &pages), [PageState::Serving, PageState::Stopped { service: "app".into() }, PageState::Serving]);
    }

    #[test]
    fn a_stopped_or_missing_container_says_so() {
        assert_eq!(state_of("app", 3000, Some(&container("exited")), &[]), PageState::Stopped { service: "app".into() });
        assert_eq!(state_of("app", 3000, Some(&container("created")), &[]), PageState::Stopped { service: "app".into() });
        assert_eq!(state_of("app", 3000, None, &[]), PageState::NotCreated { service: "app".into() });
    }
}
