//! What a worktree's pages and routes look like to the user: the pages to
//! open, and the routes Bento used with where they came from, so the user can
//! see them and, when Bento guessed wrong, give the project its own.

use serde::Serialize;

use crate::port_probe::ServiceUrl;
use crate::routes::{RoutePlan, RouteSource};

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct RouteView {
    pub prefix: String,
    pub service: String,
}

/// `source`: `project` (the user's), `compose` (its traefik labels), `apps`
/// (what each app announced) or `ports` (one port per service).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct RoutesView {
    pub source: String,
    pub routes: Vec<RouteView>,
    pub separate: Vec<String>,
}

impl Default for RoutesView {
    fn default() -> Self {
        RoutesView { source: "ports".into(), routes: vec![], separate: vec![] }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct TaskPages {
    pub pages: Vec<ServiceUrl>,
    pub routes: RoutesView,
}

pub fn routes_view(plan: &RoutePlan) -> RoutesView {
    let source = match plan.source {
        RouteSource::Project => "project",
        RouteSource::Compose => "compose",
        RouteSource::Announced => "apps",
        RouteSource::Ports => "ports",
    };
    let mut routes = vec![];
    for route in &plan.shared {
        routes.push(RouteView { prefix: route.prefix.clone(), service: route.service.clone() });
    }
    if let Some(root) = &plan.fallback {
        routes.push(RouteView { prefix: "/".into(), service: root.service.clone() });
    }
    let mut separate: Vec<String> = vec![];
    for endpoint in &plan.separate {
        if !separate.contains(&endpoint.service) {
            separate.push(endpoint.service.clone());
        }
    }
    RoutesView { source: source.into(), routes, separate }
}
