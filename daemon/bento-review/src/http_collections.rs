//! The HTTP client's collections, a project's: each the endpoints of a spec,
//! at paths relative to whichever environment a request is sent to. Filed
//! under `~/.bento/http-collections` by the project's identity, so main and
//! its worktrees share them, and so do the desktop, the CLI and the phone.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::openapi::{path_part, ApiEndpoint, ApiSpec};

const STORE: &str = "http-collections";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct ApiCollection {
    pub id: String,
    pub name: String,
    /// The path its spec was read at (`/aps/api/docs.json`): found again in
    /// another environment, the same collection. Empty for one kept from
    /// before collections were relative.
    pub source: String,
    pub endpoints: Vec<ApiEndpoint>,
}

/// A collection as the desktop kept it before: each endpoint at a whole URL.
#[derive(Debug, Clone, Deserialize)]
pub struct LegacyCollection {
    pub id: String,
    pub name: String,
    pub endpoints: Vec<LegacyEndpoint>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LegacyEndpoint {
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub headers: String,
}

/// `collections` with `spec` in: the one read at the same path updated,
/// keeping the name it was given, else a new one at the end.
pub fn with_spec(mut collections: Vec<ApiCollection>, spec: &ApiSpec) -> Vec<ApiCollection> {
    let source = path_part(&spec.spec_url).to_string();
    for collection in &mut collections {
        if collection.source != source {
            continue;
        }
        collection.endpoints = spec.endpoints.clone();
        return collections;
    }
    let id = format!("col-{}", crate::store::fnv1a(&source));
    collections.push(ApiCollection { id, name: spec.title.clone(), source, endpoints: spec.endpoints.clone() });
    collections
}

/// `collections` with those kept before added, each endpoint at its path;
/// one already there (the same id) is not added again.
pub fn with_legacy(mut collections: Vec<ApiCollection>, legacy: &[LegacyCollection]) -> Vec<ApiCollection> {
    for old in legacy {
        let is_there = collections.iter().any(|collection| collection.id == old.id);
        if is_there {
            continue;
        }
        let mut endpoints = Vec::with_capacity(old.endpoints.len());
        for endpoint in &old.endpoints {
            endpoints.push(ApiEndpoint {
                method: endpoint.method.clone(),
                path: path_part(&endpoint.url).to_string(),
                summary: endpoint.summary.clone(),
                body: endpoint.body.clone(),
                headers: endpoint.headers.clone(),
            });
        }
        collections.push(ApiCollection { id: old.id.clone(), name: old.name.clone(), source: String::new(), endpoints });
    }
    collections
}

pub fn without(mut collections: Vec<ApiCollection>, id: &str) -> Vec<ApiCollection> {
    collections.retain(|collection| collection.id != id);
    collections
}

/// `collections` with the one `id` named `name`; a blank name changes nothing.
pub fn renamed(mut collections: Vec<ApiCollection>, id: &str, name: &str) -> Vec<ApiCollection> {
    let name = name.trim();
    if name.is_empty() {
        return collections;
    }
    for collection in &mut collections {
        if collection.id == id {
            collection.name = name.to_string();
        }
    }
    collections
}

/// The collections filed in `dir` for the project `identity`.
pub fn load_in(dir: &Path, identity: &str) -> Vec<ApiCollection> {
    let Ok(raw) = std::fs::read_to_string(file_in(dir, identity)) else { return Vec::new() };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_in(dir: &Path, identity: &str, collections: &[ApiCollection]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let raw = serde_json::to_string(collections).map_err(|e| e.to_string())?;
    std::fs::write(file_in(dir, identity), raw).map_err(|e| e.to_string())
}

fn file_in(dir: &Path, identity: &str) -> std::path::PathBuf {
    dir.join(format!("{}.json", crate::store::fnv1a(identity)))
}

/// The collections of the project `folder` is in.
pub fn load(folder: &str) -> Vec<ApiCollection> {
    let Some(dir) = crate::store::store_dir(STORE) else { return Vec::new() };
    load_in(&dir, &crate::store::project_identity(folder))
}

/// Changes the collections of the project `folder` is in with `change`,
/// saves them, and gives them back.
pub fn update(folder: &str, change: impl FnOnce(Vec<ApiCollection>) -> Vec<ApiCollection>) -> Result<Vec<ApiCollection>, String> {
    let dir = crate::store::store_dir(STORE).ok_or("no home dir")?;
    let identity = crate::store::project_identity(folder);
    let changed = change(load_in(&dir, &identity));
    save_in(&dir, &identity, &changed)?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(method: &str, path: &str) -> ApiEndpoint {
        ApiEndpoint { method: method.into(), path: path.into(), summary: String::new(), body: String::new(), headers: String::new() }
    }

    fn spec(title: &str, spec_url: &str, paths: &[&str]) -> ApiSpec {
        let mut endpoints = Vec::new();
        for path in paths {
            endpoints.push(endpoint("GET", path));
        }
        ApiSpec { title: title.into(), spec_url: spec_url.into(), endpoints }
    }

    #[test]
    fn a_spec_found_again_in_another_environment_updates_its_collection() {
        let first = with_spec(Vec::new(), &spec("APS", "http://localhost:3000/aps/api/docs.json", &["/aps/api/users"]));
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].name, "APS");
        assert_eq!(first[0].source, "/aps/api/docs.json");
        let id = first[0].id.clone();
        let named = renamed(first, &id, "APS local");
        // The same spec, read in a worktree: one collection, its name kept.
        let again = with_spec(named, &spec("APS", "http://localhost:20225/aps/api/docs.json", &["/aps/api/users", "/aps/api/admin_login"]));
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].name, "APS local");
        assert_eq!(again[0].endpoints.len(), 2);
    }

    #[test]
    fn another_spec_is_another_collection_at_the_end() {
        let one = with_spec(Vec::new(), &spec("APS", "http://localhost:3000/aps/api/docs.json", &["/a"]));
        let two = with_spec(one, &spec("Pets", "http://localhost:8000/openapi.json", &["/pets"]));
        let names: Vec<&str> = two.iter().map(|collection| collection.name.as_str()).collect();
        assert_eq!(names, ["APS", "Pets"]);
        assert_ne!(two[0].id, two[1].id);
    }

    #[test]
    fn collections_kept_before_come_in_at_their_paths_once() {
        let legacy = vec![LegacyCollection {
            id: "col-old".into(),
            name: "Old".into(),
            endpoints: vec![LegacyEndpoint { method: "POST".into(), url: "http://localhost:3000/aps/api/users/{id}".into(), summary: "Edit".into(), body: "{}".into(), headers: String::new() }],
        }];
        let migrated = with_legacy(Vec::new(), &legacy);
        assert_eq!(migrated.len(), 1);
        assert_eq!(migrated[0].id, "col-old");
        assert_eq!(migrated[0].source, "");
        assert_eq!(migrated[0].endpoints[0].path, "/aps/api/users/{id}");
        assert_eq!(migrated[0].endpoints[0].summary, "Edit");
        assert_eq!(with_legacy(migrated, &legacy).len(), 1, "not twice");
    }

    #[test]
    fn a_collection_is_removed_and_renamed_by_its_id() {
        let two = with_spec(with_spec(Vec::new(), &spec("A", "http://h/a.json", &[])), &spec("B", "http://h/b.json", &[]));
        let id_b = two[1].id.clone();
        let renamed_b = renamed(two, &id_b, "Bee");
        assert_eq!(renamed_b[1].name, "Bee");
        let blank = renamed(renamed_b, &id_b, "  ");
        assert_eq!(blank[1].name, "Bee", "a blank name changes nothing");
        let left = without(blank, &id_b);
        let names: Vec<&str> = left.iter().map(|collection| collection.name.as_str()).collect();
        assert_eq!(names, ["A"]);
    }

    #[test]
    fn collections_are_filed_per_project_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let collections = with_spec(Vec::new(), &spec("APS", "http://localhost:3000/aps/api/docs.json", &["/a"]));
        save_in(dir.path(), "github.com/acme/aps", &collections).unwrap();
        assert_eq!(load_in(dir.path(), "github.com/acme/aps"), collections);
        assert!(load_in(dir.path(), "github.com/acme/other").is_empty());
    }
}
