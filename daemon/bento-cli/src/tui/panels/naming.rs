//! The foot of the Tasks rail wired into the panel: "Nueva tarea…" (`n` or a
//! click; the task made comes back selected) and "Añadir proyecto…" (`a` or a
//! click; the folder goes in the list shared with the app). Apart from
//! `panels.rs` to keep it in budget.

use crossterm::event::{KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::text::Line;

use super::Panel;
use crate::tui::add_project::{self, AddProject};
use crate::tui::new_task::{self, Created, NewTask, Typed};
use crate::tui::{listing, tasks};
use crate::i18n::{t, tf};

impl Panel {
    /// Opens the form on the repo of the task selected.
    pub(super) fn start_naming(&mut self) {
        let selected = self.selected().map(|entry| entry.key.clone());
        let repos = listing::task_repos(bento_core::task_repos::list(), &self.cwd);
        let Some(tasks) = &mut self.tasks else { return };
        let current = tasks.rows.iter().find(|row| Some(&row.path) == selected.as_ref()).map(|row| row.repo.clone());
        tasks.naming = Some(NewTask::new(repos, current.as_deref()));
    }

    /// True when the form had the key.
    pub(super) fn naming_key(&mut self, key: KeyEvent) -> bool {
        let Some(tasks) = &mut self.tasks else { return false };
        let Some(form) = &mut tasks.naming else { return false };
        match form.key(key.code) {
            Typed::Typing => {}
            Typed::Cancel => tasks.naming = None,
            Typed::Create { repo, name } => {
                tasks.naming = None;
                tasks.create(repo, name.clone());
                self.notice = tf("Creando «{name}»…", &[("name", &name)]);
            }
        }
        true
    }

    pub(super) fn start_adding(&mut self) {
        let Some(tasks) = &mut self.tasks else { return };
        tasks.adding = Some(AddProject::new(&self.cwd));
    }

    /// A folder is being typed: Tab is its, to complete it.
    pub(super) fn typing_folder(&self) -> bool {
        self.tasks.as_ref().is_some_and(|tasks| tasks.adding.is_some())
    }

    /// A click on a folder of the picker: a repo is added, a folder opened.
    /// True when it was on one.
    pub(super) async fn click_picker(&mut self, mouse: MouseEvent, sidebar_width: u16) -> bool {
        let (width, height) = self.pane.get();
        let is_click = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        let is_in_pane = mouse.column > sidebar_width && mouse.column <= sidebar_width + width && (1..=height).contains(&mouse.row);
        let Some(form) = self.tasks.as_mut().and_then(|tasks| tasks.adding.as_mut()) else { return false };
        if !(is_click && is_in_pane) {
            return false;
        }
        let Some(index) = form.choice_at(usize::from(mouse.row - 1), usize::from(height)) else { return true };
        if let add_project::Typed::Add(folder) = form.pick(index) {
            if let Some(tasks) = &mut self.tasks {
                tasks.adding = None;
            }
            self.add_project(&folder).await;
        }
        true
    }

    /// True when the folder being typed had the key.
    pub(super) async fn adding_key(&mut self, key: KeyEvent) -> bool {
        let Some(tasks) = &mut self.tasks else { return false };
        let Some(form) = &mut tasks.adding else { return false };
        match form.key(key.code) {
            add_project::Typed::Typing => {}
            add_project::Typed::Cancel => tasks.adding = None,
            add_project::Typed::Add(folder) => {
                tasks.adding = None;
                self.add_project(&folder).await;
            }
        }
        true
    }

    /// Adds the repo `folder` is in, as the app adds the one picked.
    async fn add_project(&mut self, folder: &str) {
        let Some(repo) = bento_review::branches::repo_root(folder) else {
            self.status = tf("No es un repositorio git: {folder}", &[("folder", &folder)]);
            return;
        };
        // On top of the projects shown, which are the CLI's folder while the
        // shared list was never written.
        let shown = listing::task_repos(bento_core::task_repos::list(), &self.cwd);
        if let Err(error) = bento_core::task_repos::save(&bento_core::task_repos::with_added(&shown, &repo)) {
            self.status = tf("No se pudo añadir: {error}", &[("error", &error)]);
            return;
        }
        self.status.clear();
        self.notice = tf("✓ Proyecto {name} añadido", &[("name", &tasks::project_name(&repo))]);
        self.refresh(true).await;
    }

    /// The rail's foot: the form in use, or the two ways to start one.
    pub(super) fn footer(&self, width: u16) -> Vec<Line<'static>> {
        let Some(tasks) = &self.tasks else { return self.notes_footer() };
        match (&tasks.deleting, &tasks.adding) {
            (Some(deleting), _) => crate::tui::delete_task::lines(deleting),
            (None, Some(adding)) => add_project::lines(adding, width),
            (None, None) => new_task::lines(tasks.naming.as_ref()),
        }
    }

    /// A click on "Nueva tarea…" or "Añadir proyecto…", the rail's last two
    /// lines inside its border, opens that one. True when it was there.
    pub(super) fn click_naming(&mut self, mouse: MouseEvent, rail_width: u16, rail_height: u16) -> bool {
        let is_click = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        let is_idle = self.tasks.as_ref().is_some_and(|tasks| tasks.naming.is_none() && tasks.adding.is_none());
        if !(is_click && is_idle && mouse.column < rail_width) {
            return false;
        }
        match rail_height.saturating_sub(mouse.row) {
            3 => self.start_naming(),
            2 => self.start_adding(),
            _ => return false,
        }
        true
    }

    /// The task made, selected once the list has it; or why it was not.
    pub(super) async fn task_created(&mut self, created: Created) {
        self.notice.clear();
        let Some(tasks) = &mut self.tasks else { return };
        match created {
            Ok((path, warning)) => {
                tasks.wanted = Some(path);
                self.status = warning.unwrap_or_default();
                self.notice = t("✓ Tarea creada").into();
                self.refresh(true).await;
            }
            Err(error) => self.status = error,
        }
    }
}
