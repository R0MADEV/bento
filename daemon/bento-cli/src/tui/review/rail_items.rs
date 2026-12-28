//! What the rail lists on each tab, as rows: the projects or the folders
//! browsed, the branches, the PRs and the reviews. Split out of `draw.rs`.

use serde_json::Value;

use super::format::short_path;
use super::{ReviewState, SidebarTab};
use crate::i18n::t;
use crate::tui::sidebar::{ItemStatus, SidebarItem};

/// The rail's rows for the active tab. Each entry gets a label and the detail
/// that identifies it — the same shape every other panel's rail uses.
pub(crate) fn sidebar_rows(review: &ReviewState) -> (String, Vec<SidebarItem>, usize) {
    let row = |label: String, detail: String| SidebarItem::new(label, detail, ItemStatus::Idle);
    match review.sidebar_tab {
        SidebarTab::Projects if !review.browsing_folders => (
            format!("[o] {}", t("PROYECTOS")),
            super::projects::rows(&review.projects, &review.cwd),
            review.projects_selected,
        ),
        SidebarTab::Projects => (
            format!("[o] {}", short_path(&review.browse_path.display().to_string(), 18)),
            // The green dot marks the ones that are repositories: picking one that
            // isn't leads nowhere, and this way you see it before trying.
            folder_rows(review),
            review.projects_selected,
        ),
        SidebarTab::Branches => (
            format!("[b] RAMAS ({})", review.visible_branches().len()),
            review.visible_branches().into_iter().map(|b| row(b.clone(), String::new())).collect(),
            review.branches_selected,
        ),
        SidebarTab::Prs => (
            format!("[p] PRs ({})", review.prs.len()),
            pr_rows(review),
            review.prs_selected,
        ),
        SidebarTab::Reviews => {
            let items = super::run_groups::sidebar_items(&review.runs, &review.runs_folded);
            (String::from("[i] REVIEWS"), items, review.runs_selected)
        }
    }
}

/// The folders being browsed, each marked when it is a repository.
fn folder_rows(review: &ReviewState) -> Vec<SidebarItem> {
    let mut rows = Vec::new();
    for name in &review.browse_dirs {
        let status = match bento_review::branches::has_git_folder(&review.browse_path.join(name)) {
            true => ItemStatus::Active,
            false => ItemStatus::Idle,
        };
        rows.push(SidebarItem { label: name.clone(), detail: String::new(), status, badges: Vec::new() });
    }
    rows
}

/// The open PRs: number and title, with their branch under them.
fn pr_rows(review: &ReviewState) -> Vec<SidebarItem> {
    let mut rows = Vec::new();
    for pr in &review.prs {
        let number = pr.get("number").and_then(Value::as_u64).unwrap_or(0);
        let title = pr.get("title").and_then(Value::as_str).unwrap_or("");
        let branch = pr.get("headRefName").and_then(Value::as_str).unwrap_or("").to_string();
        rows.push(SidebarItem::new(format!("#{number} {title}"), branch, ItemStatus::Idle));
    }
    rows
}
