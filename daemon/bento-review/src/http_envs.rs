//! The environments an HTTP client can call for a project: main and every
//! worktree, Tasks' and Tech Review's, each with the services it serves now
//! and the base address of each. Read only: nothing is started or changed.

use bento_docker::port_probe::ServiceUrl;
use serde::{Deserialize, Serialize};

use crate::worktree_origin::Origin;
use crate::worktrees::WorktreeInfo;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct HttpService {
    pub service: String,
    /// The page as the browser opens it (`http://localhost:20225/aps/`).
    pub url: String,
    /// Where its API paths hang from (`http://localhost:20225`).
    pub base: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct HttpEnvironment {
    pub path: String,
    pub branch: Option<String>,
    pub is_main: bool,
    pub origin: Origin,
    /// Empty while its stack is stopped.
    pub services: Vec<HttpService>,
}

/// `url`'s scheme, host and port, without its path.
pub fn base_of(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_string() };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    format!("{scheme}://{}", &rest[..end])
}

/// Where a worktree goes in the list: main, then Tasks', then Tech Review's.
fn rank(worktree: &WorktreeInfo) -> u8 {
    if worktree.is_main {
        return 0;
    }
    match worktree.origin {
        Origin::Task => 1,
        Origin::Review => 2,
    }
}

fn service_of(page: ServiceUrl) -> HttpService {
    let base = base_of(&page.url);
    HttpService { service: page.service, url: page.url, base }
}

/// Each worktree as an environment: main first, then Tasks', then Tech
/// Review's. `pages_of` says what a worktree serves now.
pub fn environments_of(mut worktrees: Vec<WorktreeInfo>, pages_of: impl Fn(&WorktreeInfo) -> Vec<ServiceUrl>) -> Vec<HttpEnvironment> {
    // Stable: within each group, git's order.
    worktrees.sort_by_key(rank);
    let mut found = Vec::with_capacity(worktrees.len());
    for worktree in worktrees {
        if worktree.bare {
            continue;
        }
        let mut services = Vec::new();
        for page in pages_of(&worktree) {
            services.push(service_of(page));
        }
        found.push(HttpEnvironment { path: worktree.path, branch: worktree.branch, is_main: worktree.is_main, origin: worktree.origin, services });
    }
    found
}

/// The environments of the project at `repo`, as they are now. `local_ports`
/// says what a worktree's terminals serve without Docker.
pub fn environments(repo: &str, local_ports: impl Fn(&str) -> Vec<u16>) -> Vec<HttpEnvironment> {
    let pages_of = |worktree: &WorktreeInfo| crate::web_routes::task_pages(&worktree.path, &local_ports(&worktree.path)).pages;
    environments_of(crate::worktrees::list(repo), pages_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worktree(path: &str, is_main: bool, origin: Origin) -> WorktreeInfo {
        WorktreeInfo { path: path.into(), branch: Some(path.rsplit('/').next().unwrap_or("").into()), head: "abc".into(), bare: false, is_main, origin }
    }

    fn page(service: &str, url: &str) -> ServiceUrl {
        ServiceUrl { service: service.into(), url: url.into() }
    }

    #[test]
    fn a_service_s_base_is_its_address_without_the_path() {
        assert_eq!(base_of("http://localhost:20225/aps/"), "http://localhost:20225");
        assert_eq!(base_of("https://localhost:8003"), "https://localhost:8003");
        assert_eq!(base_of("https://localhost:8003/"), "https://localhost:8003");
        assert_eq!(base_of("http://[::1]:8080/api?x=1"), "http://[::1]:8080");
    }

    #[test]
    fn main_comes_first_then_tasks_then_reviews_each_with_its_services() {
        let worktrees = vec![
            worktree("/r/aps.worktrees/APS-1066", false, Origin::Review),
            worktree("/r/aps", true, Origin::Task),
            worktree("/r/aps.worktrees/feat-login", false, Origin::Task),
        ];
        let pages_of = |worktree: &WorktreeInfo| match worktree.path.as_str() {
            "/r/aps" => vec![page("client", "http://localhost:3000/aps/")],
            "/r/aps.worktrees/feat-login" => vec![page("php-fpm", "https://localhost:20223")],
            _ => vec![],
        };
        let found = environments_of(worktrees, pages_of);
        let paths: Vec<&str> = found.iter().map(|environment| environment.path.as_str()).collect();
        assert_eq!(paths, ["/r/aps", "/r/aps.worktrees/feat-login", "/r/aps.worktrees/APS-1066"]);
        assert_eq!(found[0].services, [HttpService { service: "client".into(), url: "http://localhost:3000/aps/".into(), base: "http://localhost:3000".into() }]);
        assert!(found[0].is_main);
        assert_eq!(found[2].origin, Origin::Review);
        assert!(found[2].services.is_empty(), "stopped: listed, with nothing to call");
    }

    #[test]
    fn a_bare_repository_is_no_environment() {
        let mut bare = worktree("/r/aps.git", true, Origin::Task);
        bare.bare = true;
        assert!(environments_of(vec![bare], |_| vec![]).is_empty());
    }
}
