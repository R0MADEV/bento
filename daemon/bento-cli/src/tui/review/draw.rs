//! Rendering for the Review tab: the split-pane browser and the three

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, List, ListItem, ListState, Paragraph};
use serde_json::Value;

use super::format::{checkpoint_row, short_path};
use super::super::drawer::{Ask, Drawer, History};
use super::super::pane::Pane;
use super::super::sidebar::{ItemStatus, Sidebar, SidebarItem};
use super::rows::{filter_bar, pane_row_item};
use super::{Focus, InputPurpose, ReviewState, SidebarTab};
use crate::i18n::{t, tf};

pub(crate) fn draw(frame: &mut ratatui::Frame, area: Rect, review: &ReviewState, sidebar_width: u16, resizing: bool) {
    draw_browse(frame, area, review, sidebar_width, resizing);
    if let Some(tip) = review.hover {
        draw_tip(frame, area, tip);
    }
}

/// The review's keys, in two columns split between groups when the pane is
/// wide enough: in one they run past a laptop's screen.
fn draw_keys(frame: &mut ratatui::Frame, area: Rect) {
    let mut keys = crate::tui::shortcuts::lines(crate::tui::shortcuts::Place::Review);
    let half = keys.len() / 2;
    let split = blank_nearest(&keys, half);
    let Some(split) = split.filter(|_| area.width >= 80) else {
        frame.render_widget(Paragraph::new(keys), area);
        return;
    };
    let right = keys.split_off(split + 1);
    let [left_area, right_area] = Layout::horizontal([Constraint::Percentage(50); 2]).areas(area);
    frame.render_widget(Paragraph::new(keys), left_area);
    frame.render_widget(Paragraph::new(right), right_area);
}

/// The blank line closest to line `half`, the first of two as close.
fn blank_nearest(lines: &[Line], half: usize) -> Option<usize> {
    let mut nearest: Option<usize> = None;
    for (index, line) in lines.iter().enumerate() {
        if line.width() != 0 {
            continue;
        }
        let is_closer = nearest.is_none_or(|best| index.abs_diff(half) < best.abs_diff(half));
        if is_closer {
            nearest = Some(index);
        }
    }
    nearest
}

/// A button's name over whatever is under it, kept inside the panel.
fn draw_tip(frame: &mut ratatui::Frame, area: Rect, tip: super::rail_header::Tip) {
    let width = (tip.text.chars().count() as u16 + 2).min(area.width);
    let x = (area.x + tip.column.saturating_sub(1)).min(area.right().saturating_sub(width));
    let rect = Rect::new(x, area.y + tip.row, width, 1).intersection(area);
    frame.render_widget(ratatui::widgets::Clear, rect);
    frame.render_widget(Paragraph::new(format!(" {} ", tip.text)).style(TIP), rect);
}


const ERROR: Style = Style::new().fg(Color::Red);
/// Dark on light, as a tooltip, so it reads as over the rail and not in it.
const TIP: Style = Style::new().fg(Color::Black).bg(Color::Indexed(252));
/// Same accent the rail and the pane use for focus.
const FOCUSED: Style = Style::new().fg(Color::Indexed(4));
/// The extra passes are dimmed while compare is off — that is precisely
/// when they have no effect.
const DIM: Style = Style::new().fg(Color::DarkGray);

fn draw_browse(frame: &mut ratatui::Frame, area: Rect, review: &ReviewState, sidebar_width: u16, resizing: bool) {
    // The text box takes the last three lines instead of being drawn
    // on top: as an overlay it covered the list's last rows and the PR
    // band, which is exactly what you're looking at while commenting.
    let [area, bottom] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(input_height(review)),
    ])
    .areas(area);
    // Three columns: what you can pick, what you picked, and the report about
    // it. The drawer only takes width when there is something in it — running
    // a review no longer replaces the panel with a full-screen view.
    // Driven by the flag, not by whether there is text: a run that ends with
    // nothing still has an error worth reading.
    let drawer_width = if review.drawer_open { review.drawer_width } else { 0 };
    let cols = Layout::horizontal([
        Constraint::Length(sidebar_width),
        Constraint::Min(1),
        Constraint::Length(drawer_width),
    ])
    .split(area);
    draw_sidebar(frame, review, cols[0]);
    draw_file_browser(frame, review, cols[1], resizing);
    if drawer_width > 0 && review.showing_history {
        // The history lives where the report does, so picking which review to
        // read is one column, not a trip to the rail. Drawn with the drawer's
        // own chrome, not the rail's: this column folds to the right.
        let rows: Vec<String> = review.checkpoints.iter().map(checkpoint_row).collect();
        History {
            rows: &rows,
            selected: review.checkpoints_selected,
            focused: matches!(review.focus, Focus::Drawer),
            empty_message: t("Sin reviews guardadas."),
        }
        .render(frame, cols[2]);
    } else if drawer_width > 0 && review.shown_terminal.is_some() {
        // A review in a terminal: its report on top, its agent below.
        review.draw_right(frame, cols[2]);
    } else if drawer_width > 0 {
        let title = review.drawer_title();
        let hint = review.drawer_hint();
        let max = Drawer {
            title: &title,
            hint,
            body: review.drawer_body(),
            scroll: review.scroll,
            focused: matches!(review.focus, Focus::Drawer),
            // Asking sits with the report, like a chat's box under it.
            ask: review.asks_review().then(|| {
                let typing = matches!(review.input_purpose, Some(InputPurpose::Ask));
                Ask { text: if typing { &review.input } else { "" }, typing }
            }),
        }
        .render(frame, cols[2]);
        review.drawer_max.set(max);
    }

    // Any open text box gets drawn. Only the context one used to be, so
    // opening the search sent keys to an invisible field: no cursor, no
    // box, no arrows moving anything. It looks exactly like a hung
    // panel.
    // The open PR has its box even if you're not typing yet: the one at
    // the bottom on the desktop, with its buttons turned into keys.
    // With a PR open, the buttons take the last line: they're the desktop's,
    // with their key written out and clickable like everything else.
    let [bottom, buttons] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(u16::from(review.current_pr.is_some())),
    ])
    .areas(bottom);
    if review.current_pr.is_some() {
        frame.render_widget(Paragraph::new(super::rows::buttons_line()), buttons);
    }
    let Some(label) = browse_input_label(review) else {
        if review.current_pr.is_some() {
            let waiting = Paragraph::new(Line::from(t("Deja un comentario de revisión en el PR…")).style(DIM))
                .block(pane_block(t("Comentario de revisión (m para la review entera)")));
            frame.render_widget(waiting, bottom);
        }
        return;
    };
    {
        let input = Paragraph::new(review.input.as_str())
            .block(pane_block(label).border_style(FOCUSED));
        frame.render_widget(input, bottom);
        // A real cursor rather than a drawn "▏": on a tall screen the box
        // opens far from where the eye is, and without a blinking cursor it
        // reads as "nothing happened".
        let x = bottom.x + 1 + review.input.chars().count() as u16;
        frame.set_cursor_position((x.min(bottom.x + bottom.width - 2), bottom.y + 1));
    }
}

fn draw_sidebar(frame: &mut ratatui::Frame, review: &ReviewState, area: ratatui::layout::Rect) {
    // Inside the rail's border.
    let header = super::rail_header::header(review, area.width.saturating_sub(2));
    let title = super::rail_header::title(review);
    let (_, items, selected) = sidebar_rows(review);
    // Picking a project, the foot says how; elsewhere it is the desktop's
    // buttons under the files and how many are reviewed.
    let picking = review.sidebar_tab == SidebarTab::Projects;
    let footer = if picking { Vec::new() } else { super::rail_header::footer(review, area.width.saturating_sub(2)) };
    Sidebar {
        header: &header,
        footer: &footer,
        focused: matches!(review.focus, Focus::Sidebar),
        empty_message: t("Nada que mostrar."),
        action: picking.then_some(t("Enter entra · espacio elige ●")),
        ..Sidebar::new(&title, &items, selected)
    }
    .render(frame, area);
}

/// The text word-wrapped into lines of `width` columns. A word longer
/// than the rail is split wherever it falls: not seeing it is worse.
pub(super) fn wrapped(text: &str, width: u16) -> Vec<String> {
    let width = usize::from(width).max(1);
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("siempre hay una");
        let fits = line.chars().count() + 1 + word.chars().count() <= width;
        if line.is_empty() || fits {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
            continue;
        }
        lines.push(word.to_string());
    }
    // A single word wider than the rail is chopped at the end, once placed.
    let mut pieces = Vec::new();
    for line in lines {
        let chars: Vec<char> = line.chars().collect();
        for chunk in chars.chunks(width) {
            pieces.push(chunk.iter().collect::<String>());
        }
    }
    pieces
}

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

/// A framed box in the panel's own style, for the places that need a `Block`
/// rather than `Pane`'s inner area — an input, or a paragraph that scrolls.
/// Square, undimmed borders here read as a different application.
/// Whether the PR status says something has failed. Red is for
/// that: "commenting lines 12-20" used to come out as if it had gone wrong.
pub(super) fn status_is_failure(status: &str) -> bool {
    // Said in the user's language: "could not…" in English.
    status.starts_with(t("no se pudo")) || status.starts_with("error")
}

fn pane_block(title: &str) -> Block<'static> {
    Block::default()
        .title(Line::from(Span::styled(format!(" {title} "), DIM)))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(DIM)
}

fn draw_file_browser(frame: &mut ratatui::Frame, review: &ReviewState, area: ratatui::layout::Rect, resizing: bool) {
    // The width inside the frame: the two columns share that.
    let inner_width = area.width.saturating_sub(2);
    let visible = review.visible_files();
    let total = review.pane_rows_len();
    let inner = Pane {
        title: &tf("ARCHIVOS {shown}/{total} · {reviewed} revisados", &[("shown", &visible.len()), ("total", &review.files.len()), ("reviewed", &review.reviewed.len())]),
        // In size mode the footer says what the arrows do, because they stop
        // moving the selection.
        hint: match (resizing, review.selected_comment().is_some()) {
            (true, _) => t("MODO TAMAÑO · ←/→ raíl · ↑/↓ informe · s o Esc salir"),
            // Over a comment, what you can do with it: they're the
            // buttons the desktop puts next to the bubble.
            (false, true) => t("? atajos · Enter responder · e editar · d borrar · espacio resolver"),
            (false, false) => crate::tui::shortcuts::hint(crate::tui::shortcuts::Place::Review),
        },
        focused: matches!(review.focus, Focus::Files),
    }
    .render(frame, area);
    // Every key, where the files were, until `?` or Esc.
    if review.help {
        draw_keys(frame, inner);
        return;
    }
    // The bar takes the first line inside the frame and, with a PR
    // open, its band takes the last: the title and CI go under the
    // files, as on the desktop, and not in a column that covers them.
    let strip = u16::from(!review.pr_summary.is_empty());
    let [bar, rest, pr] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(strip),
    ])
    .areas(inner);
    frame.render_widget(Paragraph::new(filter_bar(review)), bar);

    // Only the rows that fit on screen are built. All of them used to be: with
    // the sixty-six files open that's thirteen thousand, of which forty are
    // visible, and each carries its highlighting — scrolling was jerky
    // because every key redrew the whole diff.
    let height = super::mouse::list_height(review, area);
    let first = review.scroll_offset(review.files_selected, height, total);
    // Only the ones that fit: building them copies every line of every open diff.
    let rows = review.pane_rows_window(first, height);
    // Kept for the mouse: translating a screen row into a list row
    // needs to know where the visible part starts.
    review.files_offset.set(first);
    let items: Vec<ListItem> = match rows.is_empty() {
        true => vec![ListItem::new(tf("Sin archivos ({filter}) respecto a {base}.", &[("filter", &super::format::filter_label(review.file_filter)), ("base", &review.base)]))],
        false => {
            // Once per frame, not once per row: asking per row
            // rebuilds the rows every time.
            let marks = super::rows::Marks::of(review);
            let mut items = Vec::new();
            for (offset, row) in rows.iter().enumerate() {
                let index = first + offset;
                items.push(pane_row_item(review, row, inner_width, index, marks));
                if index == review.files_selected {
                    items.extend(super::rows::comment_box(review));
                }
            }
            items
        }
    };
    let mut state = ListState::default();
    if !rows.is_empty() {
        state.select(Some(review.files_selected.saturating_sub(first)));
    }
    let list = List::new(items)
        .highlight_style(Style::default().add_modifier(ratatui::style::Modifier::REVERSED));
    frame.render_stateful_widget(list, rest, &mut state);
    if strip > 0 {
        // The latest thing that happened to the PR beats its card: sending something
        // and seeing nothing means not knowing whether it went out, and a failure goes unnoticed.
        let (text, style) = match review.pr_status.is_empty() {
            true => (review.pr_summary.clone(), FOCUSED),
            false => (
                review.pr_status.clone(),
                match status_is_failure(&review.pr_status) {
                    true => ERROR,
                    false => FOCUSED,
                },
            ),
        };
        frame.render_widget(Paragraph::new(Line::from(text).style(style)), pr);
    }
}


/// Which box is open in the main view, if any.
/// The lines the text box takes. With a PR open it's there
/// from the start, like the desktop's comment box: if it only
/// appeared on a keypress, there'd be no way to know you can comment.
pub(super) fn input_height(review: &ReviewState) -> u16 {
    let box_lines = u16::from(browse_input_label(review).is_some() || review.current_pr.is_some());
    // And one more line for the buttons, which only the PR has.
    let buttons = u16::from(review.current_pr.is_some());
    box_lines * 3 + buttons
}

/// What the open text box says. Without it, keys go to an invisible
/// field and the panel reads as hung.
fn browse_input_label(review: &ReviewState) -> Option<&'static str> {
    match review.input_purpose {
        Some(InputPurpose::Context) => Some(t("Contexto para la review (Enter guardar, Esc cancelar)")),
        Some(InputPurpose::Search) => Some(t("Filtrar ramas (Enter aplicar, Esc cancelar)")),
        Some(InputPurpose::FileSearch) => Some(t("Buscar archivos (Enter aplicar, Esc cancelar)")),
        // In the drawer, under the report it asks about.
        Some(InputPurpose::Ask) => None,
        Some(InputPurpose::PrComment) => Some(t("Comentario en el PR (Enter enviar, Esc cancelar)")),
        Some(InputPurpose::FileComment) => Some(t("Comentario al fichero (Enter enviar, Esc cancelar)")),
        Some(InputPurpose::PrReview("APPROVE")) => Some(t("Aprobar — texto opcional (Enter enviar, Esc cancelar)")),
        Some(InputPurpose::PrReview("REQUEST_CHANGES")) => Some(t("Pedir cambios — texto (Enter enviar, Esc cancelar)")),
        Some(InputPurpose::PrReview(_)) => Some(t("Comentario de review (Enter enviar, Esc cancelar)")),
        // A line comment has its box under the line, inside the
        // diff: down here it would show up twice.
        Some(InputPurpose::InlineComment(_)) => None,
        Some(InputPurpose::CommentReply(_)) => Some(t("Responder al comentario (Enter enviar, Esc cancelar)")),
        Some(InputPurpose::CommentEdit(_)) => Some(t("Corregir el comentario (Enter guardar, Esc cancelar)")),
        None => None,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    /// The already drawn screen, as text. The panel tests use it
    /// too: checking against what's drawn is the only thing that catches a misalignment.
    pub(in crate::tui::review) fn screen(review: &ReviewState, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, frame.area(), review, 24, false)).unwrap();
        crate::tui::test_screen::lines(terminal.backend().buffer(), width, height).join("\n")
    }

    #[test]
    fn a_request_in_flight_says_so_instead_of_looking_frozen() {
        // The panel awaits daemon calls on its event loop, so a slow one (PRs
        // shell out to `gh`) stops redrawing and stops taking keys. It cannot
        // be interrupted, but it can at least say what it is doing rather
        // than looking like it died.
        let mut review = ReviewState::new("/repo".to_string());
        review.loading = true;

        assert!(screen(&review, 80, 24).to_lowercase().contains("cargando"));
    }

    #[test]
    fn an_idle_panel_does_not_claim_to_be_loading() {
        let review = ReviewState::new("/repo".to_string());
        assert!(!screen(&review, 80, 24).to_lowercase().contains("cargando"));
    }

    #[test]
    fn asking_for_context_shows_the_input_box() {
        let mut review = ReviewState::new("/repo".to_string());
        review.input_purpose = Some(InputPurpose::Context);
        review.input = "revisa el manejo de errores".to_string();

        let text = screen(&review, 80, 24);
        assert!(text.contains("revisa el manejo de errores"), "no se ve lo que se escribe:\n{text}");
    }


    #[test]
    fn the_search_box_is_painted_so_the_panel_does_not_look_frozen() {
        // Without a box or cursor, keys go to an invisible field and the panel
        // reads as hung: that's exactly what happened.
        let mut review = ReviewState::new("/repo".to_string());
        review.input_purpose = Some(InputPurpose::FileSearch);
        review.input = "engine".to_string();

        let text = screen(&review, 80, 24);

        assert!(text.contains("Buscar archivos"), "{text}");
        assert!(text.contains("engine"), "y lo que llevas escrito: {text}");
    }

    #[test]
    fn approving_a_pr_paints_its_box_in_the_panel() {
        // Approving and requesting changes used to happen on a separate screen that no
        // longer exists: if its box isn't drawn here, the key does nothing visible.
        let mut review = ReviewState::new("/repo".to_string());
        review.current_pr = Some(291);
        review.input_purpose = Some(InputPurpose::PrReview("APPROVE"));

        let text = screen(&review, 80, 24);

        assert!(text.contains("Aprobar"), "{text}");
    }
}
