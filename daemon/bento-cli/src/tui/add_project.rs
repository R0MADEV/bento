//! "Añadir proyecto…" at the foot of the Tasks rail. The app picks a folder in
//! a dialog; here the pane turns into one: the folders where you are, the git
//! repos marked, ↑↓ to choose, → in, ← up, ↵ to add, typing to narrow them.
//! The project goes in the list shared with the app, `bento_core::task_repos`.

use crossterm::event::KeyCode;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use crate::i18n::t;

/// One row of the picker.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Choice {
    /// The folder shown, when it is a repo itself.
    Here,
    Folder { name: String, is_repo: bool },
}

/// The picker: `path` is the folder shown and, after its last `/`, what is
/// typed to narrow its folders.
#[derive(Debug, PartialEq)]
pub(super) struct AddProject {
    pub(super) path: String,
    folder: String,
    choices: Vec<Choice>,
    chosen: usize,
}

/// What a key or a click did.
#[derive(Debug, PartialEq)]
pub(super) enum Typed {
    Typing,
    Cancel,
    /// The repo's folder, `~` spelled out.
    Add(String),
}

/// Lines over the choices in the pane: where you are, the keys, a gap.
const HEADER_LINES: usize = 3;

impl AddProject {
    /// Opens beside the project the CLI was started in, on it, its siblings
    /// being the likeliest others; anywhere else, inside the folder.
    pub(super) fn new(cwd: &str) -> Self {
        let cwd = match cwd.trim_end_matches('/') {
            "" => "/",
            trimmed => trimmed,
        };
        let path = if cwd == "/" { cwd.to_string() } else { format!("{cwd}/") };
        let mut form = Self { path, folder: String::new(), choices: Vec::new(), chosen: 0 };
        if is_repo(cwd) {
            let (parent, name) = split(cwd);
            form.path = parent.to_string();
            form.refresh();
            form.choose(name);
            return form;
        }
        form.refresh();
        form
    }

    /// Letters narrow, ↑↓ choose, → opens, ← goes up, ↵ adds a repo or opens
    /// a folder, Esc gives up.
    pub(super) fn key(&mut self, code: KeyCode) -> Typed {
        let last = self.choices.len().saturating_sub(1);
        match code {
            KeyCode::Char(letter) => self.edit(|path| path.push(letter)),
            KeyCode::Backspace => self.edit(|path| {
                path.pop();
            }),
            KeyCode::Up => self.chosen = self.chosen.saturating_sub(1),
            KeyCode::Down => self.chosen = (self.chosen + 1).min(last),
            KeyCode::Right | KeyCode::Tab => self.open(),
            KeyCode::Left => self.up(),
            KeyCode::Enter => return self.pick(self.chosen),
            KeyCode::Esc => return Typed::Cancel,
            _ => {}
        }
        Typed::Typing
    }

    /// A click on choice `index`: a repo is added, a folder is opened.
    pub(super) fn pick(&mut self, index: usize) -> Typed {
        let Some(choice) = self.choices.get(index).cloned() else { return Typed::Typing };
        self.chosen = index;
        match choice {
            Choice::Here => Typed::Add(self.folder.trim_end_matches('/').to_string()),
            Choice::Folder { name, is_repo: true } => Typed::Add(format!("{}{name}", self.folder)),
            Choice::Folder { .. } => {
                self.open();
                Typed::Typing
            }
        }
    }

    /// The choice on line `line` of the pane, `height` lines tall.
    pub(super) fn choice_at(&self, line: usize, height: usize) -> Option<usize> {
        let row = line.checked_sub(HEADER_LINES)?;
        let index = first_shown(self.chosen, height.saturating_sub(HEADER_LINES)) + row;
        (index < self.choices.len()).then_some(index)
    }

    fn edit(&mut self, change: impl FnOnce(&mut String)) {
        change(&mut self.path);
        self.refresh();
        self.chosen = 0;
    }

    /// Into the chosen folder.
    fn open(&mut self) {
        let Some(Choice::Folder { name, .. }) = self.choices.get(self.chosen) else { return };
        self.path = format!("{}{name}/", self.folder);
        self.refresh();
        self.chosen = 0;
    }

    /// Out to the parent, on the folder left.
    fn up(&mut self) {
        let here = self.folder.trim_end_matches('/');
        if here.is_empty() {
            return;
        }
        let (parent, name) = split(here);
        let name = name.to_string();
        self.path = parent.to_string();
        self.refresh();
        self.choose(&name);
    }

    fn choose(&mut self, name: &str) {
        let is_it = |choice: &Choice| matches!(choice, Choice::Folder { name: found, .. } if found == name);
        self.chosen = self.choices.iter().position(is_it).unwrap_or(0);
    }

    /// Reads the folder `path` names again and what in it fits the typing.
    fn refresh(&mut self) {
        let full = expanded(&self.path);
        let (folder, typed) = split(&full);
        let typed = typed.to_lowercase();
        let wants_hidden = typed.starts_with('.');
        let mut names: Vec<String> = Vec::new();
        for name in subfolders(folder) {
            let is_shown = wants_hidden || !name.starts_with('.');
            let fits = is_shown && name.to_lowercase().starts_with(&typed);
            if !fits {
                continue;
            }
            names.push(name);
        }
        names.sort_by_key(|name| name.to_lowercase());
        let mut choices = Vec::new();
        let is_here_a_repo = typed.is_empty() && is_repo(folder);
        if is_here_a_repo {
            choices.push(Choice::Here);
        }
        for name in names {
            choices.push(Choice::Folder { is_repo: is_repo(&format!("{folder}{name}")), name });
        }
        self.choices = choices;
        self.folder = folder.to_string();
        self.chosen = self.chosen.min(self.choices.len().saturating_sub(1));
    }
}

/// The names of the folders right inside `folder`; none when it cannot be read.
fn subfolders(folder: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        names.push(entry.file_name().to_string_lossy().to_string());
    }
    names
}

/// `path` cut after its last `/`: the folder (with its `/`) and the rest.
fn split(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(cut) => (&path[..=cut], &path[cut + 1..]),
        None => ("/", path),
    }
}

/// `~` at the start as the home folder, as a shell reads it.
fn expanded(path: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    if path == "~" {
        return format!("{home}/");
    }
    match path.strip_prefix("~/") {
        Some(rest) => format!("{home}/{rest}"),
        None => path.to_string(),
    }
}

fn is_repo(folder: &str) -> bool {
    bento_review::branches::has_git_folder(std::path::Path::new(folder))
}

/// The first choice drawn in `rows` rows so the chosen one is among them.
fn first_shown(chosen: usize, rows: usize) -> usize {
    (chosen + 1).saturating_sub(rows.max(1))
}

/// The picker filling the pane, `height` lines tall, the chosen row in sight.
pub(super) fn pane_lines(form: &AddProject, height: usize) -> Vec<Line<'static>> {
    let dim = Style::new().fg(Color::DarkGray);
    let home = std::env::var("HOME").unwrap_or_default();
    let shown = match form.folder.strip_prefix(&home).filter(|_| !home.is_empty()) {
        Some(rest) => format!("~{rest}"),
        None => form.folder.clone(),
    };
    let mut lines = vec![
        Line::from(vec![Span::styled(t("Carpeta "), dim), Span::styled(shown, Style::new().add_modifier(Modifier::BOLD))]),
        Line::from(Span::styled(t("↑↓ elegir · → entrar · ← subir · ↵ añadir repo · escribe para filtrar · Esc cancelar"), dim)),
        Line::raw(""),
    ];
    if form.choices.is_empty() {
        lines.push(Line::from(Span::styled(t("  Ninguna carpeta coincide"), dim)));
    }
    let rows = height.saturating_sub(HEADER_LINES);
    let first = first_shown(form.chosen, rows);
    for (index, choice) in form.choices.iter().enumerate().skip(first).take(rows) {
        let mut line = match choice {
            Choice::Here => Line::from(Span::styled(t("  ✓ Añadir esta carpeta"), Style::new().fg(Color::Green))),
            Choice::Folder { name, is_repo: true } => Line::from(vec![Span::styled("  ● ", Style::new().fg(Color::Green)), Span::raw(name.clone()), Span::styled(t("  repo git"), dim)]),
            Choice::Folder { name, .. } => Line::from(vec![Span::styled("  ▸ ", dim), Span::raw(format!("{name}/"))]),
        };
        if index == form.chosen {
            line = line.patch_style(Style::new().bg(crate::tui::code_selection::SELECTED));
        }
        lines.push(line);
    }
    lines.truncate(height);
    lines
}

/// The lines at the rail's foot while picking, `width` wide: a long path
/// shows its end, where the typing is.
pub(super) fn lines(form: &AddProject, width: u16) -> Vec<Line<'static>> {
    let dim = Style::new().fg(Color::DarkGray);
    // The arrow before it and the caret after take three cells.
    let room = usize::from(width.saturating_sub(3)).max(2);
    let count = form.path.chars().count();
    let shown = match count > room {
        true => format!("…{}", form.path.chars().skip(count - (room - 1)).collect::<String>()),
        false => form.path.clone(),
    };
    vec![
        Line::raw(""),
        Line::from(vec![Span::raw(t("Añadir proyecto")), Span::styled(" · Esc", dim)]),
        Line::from(vec![Span::styled("▸ ", dim), Span::raw(shown), Span::raw("▏")]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder holding `repos` (with a `.git`) and `plain` folders, a hidden
    /// one and a file.
    fn tree(name: &str, repos: &[&str], plain: &[&str]) -> String {
        let root = std::env::temp_dir().join(format!("bento-add-project-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for repo in repos {
            std::fs::create_dir_all(root.join(repo).join(".git")).unwrap();
        }
        for folder in plain {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        std::fs::create_dir_all(root.join(".cache")).unwrap();
        std::fs::write(root.join("notes.txt"), "").unwrap();
        root.to_string_lossy().to_string()
    }

    fn folder(name: &str, is_repo: bool) -> Choice {
        Choice::Folder { name: name.into(), is_repo }
    }

    #[test]
    fn it_opens_beside_the_project_it_was_started_in_and_on_it() {
        let root = tree("beside", &["deitu", "bento"], &["docs"]);
        let form = AddProject::new(&format!("{root}/deitu"));
        assert_eq!(form.path, format!("{root}/"));
        assert_eq!(form.choices, vec![folder("bento", true), folder("deitu", true), folder("docs", false)], "no hidden folders nor files");
        assert_eq!(form.chosen, 1);
    }

    #[test]
    fn outside_a_project_it_opens_inside_the_folder() {
        let root = tree("inside", &["deitu"], &[]);
        let form = AddProject::new(&root);
        assert_eq!(form.path, format!("{root}/"));
        assert_eq!(form.choices, vec![folder("deitu", true)]);
    }

    #[test]
    fn typing_narrows_the_folders_whatever_the_case() {
        let root = tree("narrow", &["deitu", "Bento"], &["docs"]);
        let mut form = AddProject::new(&root);
        form.key(KeyCode::Char('b'));
        assert_eq!(form.choices, vec![folder("Bento", true)]);
        form.key(KeyCode::Backspace);
        assert_eq!(form.choices.len(), 3);
    }

    #[test]
    fn right_goes_in_and_left_comes_back_out_on_the_same_folder() {
        let root = tree("walk", &["deitu"], &["work", "work/inner"]);
        let mut form = AddProject::new(&root);
        form.key(KeyCode::Down);
        form.key(KeyCode::Right);
        assert_eq!(form.path, format!("{root}/work/"));
        assert_eq!(form.choices, vec![folder("inner", false)]);
        form.key(KeyCode::Left);
        assert_eq!(form.path, format!("{root}/"));
        assert_eq!(form.chosen, 1, "back on work");
    }

    #[test]
    fn enter_adds_a_repo_and_opens_a_plain_folder() {
        let root = tree("enter", &["deitu"], &["work"]);
        let mut form = AddProject::new(&root);
        form.key(KeyCode::Down);
        assert_eq!(form.key(KeyCode::Enter), Typed::Typing);
        assert_eq!(form.path, format!("{root}/work/"));
        form.key(KeyCode::Left);
        form.key(KeyCode::Up);
        assert_eq!(form.key(KeyCode::Enter), Typed::Add(format!("{root}/deitu")));
    }

    #[test]
    fn inside_a_repo_the_first_choice_adds_it() {
        let root = tree("here", &["deitu", "deitu/src"], &[]);
        let mut form = AddProject::new(&format!("{root}/"));
        form.key(KeyCode::Right);
        assert_eq!(form.choices.first(), Some(&Choice::Here));
        assert_eq!(form.key(KeyCode::Enter), Typed::Add(format!("{root}/deitu")));
    }

    #[test]
    fn a_click_picks_as_enter_does() {
        let root = tree("click", &["deitu"], &["work"]);
        let mut form = AddProject::new(&root);
        assert_eq!(form.pick(0), Typed::Add(format!("{root}/deitu")));
        assert_eq!(form.pick(1), Typed::Typing);
        assert_eq!(form.path, format!("{root}/work/"));
        assert_eq!(form.pick(9), Typed::Typing, "nothing there");
    }

    #[test]
    fn home_is_spelled_out() {
        let home = std::env::var("HOME").unwrap();
        assert_eq!(expanded("~/x"), format!("{home}/x"));
        assert_eq!(expanded("~"), format!("{home}/"));
        assert_eq!(expanded("/a/~b"), "/a/~b");
    }

    #[test]
    fn esc_gives_up() {
        let mut form = AddProject::new("/");
        assert_eq!(form.key(KeyCode::Esc), Typed::Cancel);
    }

    #[test]
    fn the_pane_lists_the_choices_the_chosen_one_in_sight() {
        let names: Vec<String> = (0..20).map(|index| format!("p{index:02}")).collect();
        let plain: Vec<&str> = names.iter().map(String::as_str).collect();
        let root = tree("pane", &[], &plain);
        let mut form = AddProject::new(&root);
        for _ in 0..15 {
            form.key(KeyCode::Down);
        }
        let text: Vec<String> = pane_lines(&form, 10).iter().map(|line| line.to_string()).collect();
        assert_eq!(text.len(), 10);
        assert!(text[0].ends_with(&format!("{root}/")), "{text:?}");
        assert!(text.iter().any(|line| line.contains("p15")), "{text:?}");
        let line = text.iter().position(|line| line.contains("p15")).unwrap();
        assert_eq!(form.choice_at(line, 10), Some(15));
        assert_eq!(form.choice_at(0, 10), None, "the header");
    }

    #[test]
    fn the_rail_shows_where_you_are() {
        let form = AddProject::new("/");
        let text: Vec<String> = lines(&form, 30).iter().map(|line| line.to_string()).collect();
        assert_eq!(text, vec!["", "Añadir proyecto · Esc", "▸ /▏"]);
    }
}
