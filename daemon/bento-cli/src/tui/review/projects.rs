//! Picking the project to review as Tasks picks it: from the projects shared
//! with the app (`bento_core::task_repos`), the last one picked remembered.
//! Any other folder is still reachable, browsing the disk from the last row.

use crossterm::event::KeyCode;

use super::{Focus, ReviewState, SidebarTab};
use crate::i18n::{t, tf};
use crate::tui::sidebar::{ItemStatus, SidebarItem};

/// Where the pick is remembered, beside the other tabs' (`remembered`).
const REMEMBERED_AS: &str = "review";

/// What a row of the projects' list opens.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Pick {
    Project(String),
    /// The last row: any other folder, browsing the disk.
    Browse,
}

/// The row at `index`: a project, or the way to any other folder after them.
pub(super) fn pick_at(projects: &[String], index: usize) -> Option<Pick> {
    if let Some(project) = projects.get(index) {
        return Some(Pick::Project(project.clone()));
    }
    let is_last_row = index == projects.len();
    is_last_row.then_some(Pick::Browse)
}

/// The rail's rows: each project by its name, its folder under it; then
/// the way to any other folder.
pub(super) fn rows(projects: &[String], open: &str) -> Vec<SidebarItem> {
    let mut rows = Vec::new();
    for project in projects {
        let status = match project == open {
            true => ItemStatus::Active,
            false => ItemStatus::Idle,
        };
        let name = bento_core::task_repos::project_name(project).to_string();
        rows.push(SidebarItem::new(name, project.clone(), status));
    }
    rows.push(SidebarItem::new(format!("⌂ {}", t("Otra carpeta…")), String::new(), ItemStatus::Idle));
    rows
}

/// The project Review opens on when started outside one: the one picked
/// last if it is still shared, else the first. None inside a repo, which is
/// reviewed where it is, or with no project shared.
pub(super) fn starting_project(cwd_is_repo: bool, remembered: Option<String>, projects: &[String]) -> Option<String> {
    if cwd_is_repo {
        return None;
    }
    let is_still_shared = remembered.as_ref().is_some_and(|project| projects.contains(project));
    if is_still_shared {
        return remembered;
    }
    projects.first().cloned()
}

impl ReviewState {
    /// The projects' list on the rail, read again from the shared list.
    pub(super) fn open_projects(&mut self) {
        self.projects = bento_core::task_repos::list().unwrap_or_default();
        self.browsing_folders = false;
        self.projects_selected = 0;
        for (index, project) in self.projects.iter().enumerate() {
            if *project == self.cwd {
                self.projects_selected = index;
            }
        }
        self.sidebar_tab = SidebarTab::Projects;
        self.focus = Focus::Sidebar;
    }

    /// Opens the row picked: a project, remembered for next time, or the
    /// folders of the disk.
    pub(super) fn pick_project(&mut self) {
        match pick_at(&self.projects, self.projects_selected) {
            Some(Pick::Project(project)) => {
                crate::tui::panels::remembered::pick(REMEMBERED_AS, &project);
                self.open_project(project);
            }
            Some(Pick::Browse) => {
                self.browsing_folders = true;
                self.refresh_browse();
            }
            None => {}
        }
    }

    /// On entering Review outside a repo, the project it should open instead.
    pub(super) fn open_starting_project(&mut self) {
        let is_repo = bento_review::branches::has_git_folder(std::path::Path::new(&self.cwd));
        let projects = bento_core::task_repos::list().unwrap_or_default();
        let remembered = crate::tui::panels::remembered::picked(REMEMBERED_AS);
        if let Some(project) = starting_project(is_repo, remembered, &projects) {
            self.base = bento_review::branches::review_base(&project);
            (self.cwd, self.branch) = (project, None);
        }
    }
}

impl ReviewState {
    /// A key on the projects' rail: the projects shared with the app, or the
    /// folders on disk while browsing them.
    pub(super) fn projects_key(&mut self, code: KeyCode) {
        if self.browsing_folders {
            self.folders_key(code);
            return;
        }
        match code {
            KeyCode::Up => self.projects_selected = self.projects_selected.saturating_sub(1),
            KeyCode::Down => {
                if self.projects_selected < self.projects.len() {
                    self.projects_selected += 1;
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.pick_project(),
            _ => {}
        }
    }

    /// Enter goes into the folder; space keeps the one you're looking at.
    /// Same gesture as the phone's browser.
    fn folders_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Up => self.projects_selected = self.projects_selected.saturating_sub(1),
            KeyCode::Down => {
                if self.projects_selected + 1 < self.browse_dirs.len() {
                    self.projects_selected += 1;
                }
            }
            KeyCode::Enter => self.enter_folder(),
            KeyCode::Char(' ') => self.choose_folder(),
            _ => {}
        }
    }

    fn enter_folder(&mut self) {
        let Some(name) = self.browse_dirs.get(self.projects_selected).cloned() else { return };
        self.browse_path = match name.as_str() {
            ".." => self.browse_path.parent().map(std::path::Path::to_path_buf).unwrap_or_else(|| self.browse_path.clone()),
            name => self.browse_path.join(name),
        };
        self.refresh_browse();
    }

    /// Space picks the marked folder, which is what a picker does: going
    /// into it to then pick it was an extra step, and not one you'd guess.
    fn choose_folder(&mut self) {
        let chosen = match self.browse_dirs.get(self.projects_selected).map(String::as_str) {
            Some("..") => self.browse_path.parent().map(std::path::Path::to_path_buf),
            Some(name) => Some(self.browse_path.join(name)),
            None => Some(self.browse_path.clone()),
        };
        let Some(chosen) = chosen else { return };
        // Without a repository there's nothing to review, and git would
        // answer with its own error pasted into the panel.
        if !bento_review::branches::has_git_folder(&chosen) {
            self.status = tf("{folder} no es un repositorio git", &[("folder", &chosen.display())]);
            return;
        }
        self.open_project(chosen.display().to_string());
    }

    /// Switches to the repo at `cwd` and loads it whole, with its own base:
    /// `enter` only loads once, so the old project's files and rail stayed.
    pub(super) fn open_project(&mut self, cwd: String) {
        self.base = bento_review::branches::review_base(&cwd);
        (self.cwd, self.branch, self.entered) = (cwd, None, true);
        self.files.clear();
        self.request_files();
        self.request_sidebar_tab(SidebarTab::Branches);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projects() -> Vec<String> {
        vec!["/r/deitu".to_string(), "/r/ivoz".to_string()]
    }

    #[test]
    fn the_rows_are_the_projects_and_then_any_other_folder() {
        let rows = rows(&projects(), "/r/ivoz");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].label, "deitu");
        assert_eq!(rows[0].detail, "/r/deitu");
        assert!(matches!(rows[1].status, ItemStatus::Active), "the one open is marked");
        assert!(rows[2].label.contains("Otra carpeta"));
    }

    #[test]
    fn a_row_opens_its_project_and_the_last_one_the_disk() {
        assert_eq!(pick_at(&projects(), 1), Some(Pick::Project("/r/ivoz".into())));
        assert_eq!(pick_at(&projects(), 2), Some(Pick::Browse));
        assert_eq!(pick_at(&projects(), 3), None);
        assert_eq!(pick_at(&[], 0), Some(Pick::Browse), "with none shared, only the disk");
    }

    #[test]
    fn outside_a_repo_review_opens_the_project_picked_last_or_the_first() {
        assert_eq!(starting_project(false, Some("/r/ivoz".into()), &projects()), Some("/r/ivoz".into()));
        assert_eq!(starting_project(false, Some("/r/gone".into()), &projects()), Some("/r/deitu".into()), "one no longer shared is not");
        assert_eq!(starting_project(false, None, &projects()), Some("/r/deitu".into()));
        assert_eq!(starting_project(false, None, &[]), None);
    }

    #[test]
    fn inside_a_repo_review_stays_where_it_was_started() {
        assert_eq!(starting_project(true, Some("/r/ivoz".into()), &projects()), None);
    }
}
