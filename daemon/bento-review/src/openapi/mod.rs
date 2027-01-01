//! OpenAPI / Swagger specs as the HTTP client calls them: each operation as
//! a path relative to the environment it is sent to, so one collection
//! serves main and every worktree. Found on its own next to a service, or
//! imported from the spec's address.

mod discover;
mod example;
mod parse;

use serde::{Deserialize, Serialize};

pub use discover::{candidates, discover, discover_with, import, CANDIDATES};
pub(crate) use discover::is_this_machine;
pub use parse::{parse, path_part};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct ApiEndpoint {
    pub method: String,
    /// From the environment's base, the spec's own prefix included (`/api/users/{id}`).
    pub path: String,
    pub summary: String,
    /// A sample JSON body, empty when it takes none.
    pub body: String,
    /// Its header parameters, one `Name: value` per line.
    pub headers: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct ApiSpec {
    pub title: String,
    /// Where it was read from.
    pub spec_url: String,
    pub endpoints: Vec<ApiEndpoint>,
}
