//! The routes a project's web services are reached by, when Bento cannot
//! tell them on its own (`bento_docker::routes`, source 1): `/brand/` is
//! served by `portal-brand`. Kept for the project as a whole (its remote, so
//! every task, client and clone finds them), apart from its other settings so
//! that saving one never drops the other.

use serde::Serialize;
use std::path::Path;

use crate::project_settings::{key_of, path_in};

const STORE: &str = "web-routes";

/// A route saved for a project: the core's (`bento_docker::routes`).
pub use bento_docker::routes::RouteRule as WebRoute;

/// The routes saved for the project `folder` is in, a task of it included.
pub fn load(folder: &str) -> Vec<WebRoute> {
    let Some(dir) = crate::store::store_dir(STORE) else { return vec![] };
    load_in(&dir, &key_of(&dir, folder))
}

/// The first problem of `routes`, as the core judges a route
/// (`bento_docker::routes::route_problem`), with the prefix it is about.
pub fn problem_of(routes: &[WebRoute]) -> Option<RouteProblem> {
    for route in routes {
        let Some(kind) = bento_docker::routes::route_problem(&route.prefix, &route.service) else { continue };
        return Some(RouteProblem { kind: kind.to_string(), prefix: route.prefix.clone() });
    }
    None
}

/// What is wrong with a route, and which one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct RouteProblem {
    /// `path` (not a path a page can live at) or `service` (none named).
    pub kind: String,
    pub prefix: String,
}

/// Saves the project's routes when every one is valid.
pub fn save_checked(folder: &str, routes: &[WebRoute]) -> Result<(), RouteProblem> {
    if let Some(problem) = problem_of(routes) {
        return Err(problem);
    }
    save(folder, routes).map_err(|error| RouteProblem { kind: error, prefix: String::new() })
}

/// The project's routes as the pages are planned with them.
pub fn rules(folder: &str) -> Vec<WebRoute> {
    load(folder)
}

/// The pages of the worktree at `path`, each at the path its server opens
/// on, the project's own routes first, with those its terminals serve
/// without Docker (`local_ports`). Nothing of the project is started.
pub fn task_pages(path: &str, local_ports: &[u16]) -> bento_docker::routes_view::TaskPages {
    let found = bento_docker::pages::task_pages_at_their_paths(path, &bento_docker::list(), &rules(path));
    bento_docker::pages::with_local_pages(found, local_ports)
}

/// Saves the project's routes; none goes back to what Bento detects.
pub fn save(folder: &str, routes: &[WebRoute]) -> Result<(), String> {
    let dir = crate::store::store_dir(STORE).ok_or("no home dir")?;
    save_in(&dir, &key_of(&dir, folder), routes)
}

fn load_in(dir: &Path, repo: &str) -> Vec<WebRoute> {
    let Ok(raw) = std::fs::read_to_string(path_in(dir, repo)) else { return vec![] };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_in(dir: &Path, repo: &str, routes: &[WebRoute]) -> Result<(), String> {
    let path = path_in(dir, repo);
    if routes.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let raw = serde_json::to_string(routes).map_err(|e| e.to_string())?;
    std::fs::write(path, raw).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bento-web-routes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn brand() -> WebRoute {
        WebRoute { prefix: "/brand/".into(), service: "portal-brand".into(), port: Some(3000) }
    }

    #[test]
    fn a_route_the_core_finds_wrong_is_named_with_its_prefix() {
        assert_eq!(problem_of(&[brand()]), None);
        let bad = WebRoute { prefix: String::new(), ..brand() };
        let problem = problem_of(&[brand(), bad]).expect("an empty prefix is no route");
        assert_eq!(problem, RouteProblem { kind: "path".into(), prefix: String::new() });
    }

    #[test]
    fn the_routes_saved_for_a_project_read_back_and_others_keep_none() {
        let dir = dir("roundtrip");
        save_in(&dir, "/code/provider/", &[brand()]).unwrap();
        assert_eq!(load_in(&dir, "/code/provider"), [brand()]);
        assert!(load_in(&dir, "/code/other").is_empty());
    }

    #[test]
    fn saving_no_routes_goes_back_to_what_bento_detects() {
        let dir = dir("clear");
        save_in(&dir, "/code/provider", &[brand()]).unwrap();
        save_in(&dir, "/code/provider", &[]).unwrap();
        assert!(load_in(&dir, "/code/provider").is_empty());
    }

    #[test]
    fn a_broken_file_reads_as_no_routes() {
        let dir = dir("broken");
        save_in(&dir, "/code/x", &[brand()]).unwrap();
        for entry in std::fs::read_dir(&dir).unwrap() {
            std::fs::write(entry.unwrap().path(), "{not json").unwrap();
        }
        assert!(load_in(&dir, "/code/x").is_empty());
    }

    #[test]
    fn a_route_is_written_in_the_camel_case_every_client_reads() {
        let json = serde_json::to_string(&brand()).unwrap();
        assert_eq!(json, r#"{"prefix":"/brand/","service":"portal-brand","port":3000}"#);
    }
}
