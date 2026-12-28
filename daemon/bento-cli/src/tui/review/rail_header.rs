//! The Review rail's top and foot, laid out as the desktop panel has them:
//! the icon buttons (open a repo, refresh, refresh on its own, saved reviews,
//! run), the agents it will run, the base, the agent and compare controls,
//! the Ramas | PRs tabs and their filter; at the foot, the files' buttons and
//! how many are reviewed. Each part answers a click with the key that does
//! the same, so the mouse and the keyboard cannot drift apart, and one table
//! says both what is drawn and what a click there means.

use crossterm::event::KeyCode;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::{ReviewState, SidebarTab};
use crate::i18n::{n_, t, tf};

const DIM: Style = Style::new().fg(Color::DarkGray);
const ON: Style = Style::new().fg(Color::Indexed(4)).add_modifier(Modifier::BOLD);
const ERROR: Style = Style::new().fg(Color::Red);
/// An icon button: bright on a ground, so a glyph the font draws small still
/// reads as something to press; lit ones turn blue.
const BUTTON: Style = Style::new().fg(Color::White).bg(GROUND).add_modifier(Modifier::BOLD);
const BUTTON_ON: Style = BUTTON.fg(Color::Indexed(39));

/// A button drawn as a glyph, the key it presses, and its name, shown by it
/// while the pointer rests on it, as the desktop's tooltip.
#[derive(Clone, Copy)]
struct Icon {
    glyph: &'static str,
    key: KeyCode,
    tip: &'static str,
}

/// A button's name where it is drawn, in the panel's cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tip {
    pub(crate) text: &'static str,
    pub(crate) column: u16,
    pub(crate) row: u16,
}

/// Every icon takes this many columns: the glyph with a blank either side.
const ICON_WIDTH: u16 = 3;
/// A button is three lines tall: a terminal draws a glyph a letter's size and
/// cannot draw it larger, so it is the button around it that grows.
pub(crate) const BUTTON_LINES: usize = 3;
/// The ground's colour, which the half blocks over and under the glyph share.
const GROUND: Color = Color::Indexed(237);

/// What a line of the header answers a click with.
enum Hit {
    Nothing,
    Key(KeyCode),
    Icons(Vec<Icon>),
    Tabs,
}

/// The rail's title: the project under review, or what is being picked.
pub(crate) fn title(review: &ReviewState) -> String {
    match review.sidebar_tab {
        SidebarTab::Projects if review.browsing_folders => t("ABRIR REPO").to_string(),
        SidebarTab::Projects => t("PROYECTOS").to_string(),
        SidebarTab::Reviews => "REVIEWS".to_string(),
        _ => crate::tui::tasks::project_name(&review.cwd).to_uppercase(),
    }
}

/// The header's lines, `width` columns wide inside the rail's border.
pub(crate) fn header(review: &ReviewState, width: u16) -> Vec<Line<'static>> {
    rows(review, width).into_iter().map(|(line, _)| line).collect()
}

/// The key a click on line `line`, column `column` of the header presses
/// (both counted from inside the rail's border).
pub(crate) fn key_at(review: &ReviewState, line: usize, column: u16, width: u16) -> Option<KeyCode> {
    match rows(review, width).into_iter().nth(line)?.1 {
        Hit::Nothing => None,
        Hit::Key(key) => Some(key),
        Hit::Icons(icons) => icon_at(&icons, column, width).map(|icon| icon.key),
        Hit::Tabs => tab_key_at(column),
    }
}

/// The foot: the files' buttons over how many files are reviewed.
pub(crate) fn footer(review: &ReviewState, width: u16) -> Vec<Line<'static>> {
    let reviewed = tf("{done}/{total} revisados", &[("done", &review.reviewed.len()), ("total", &review.files.len())]);
    let mut lines = buttons(&foot_icons(), |_| false, width);
    lines.push(Line::from(Span::styled(reviewed, DIM)));
    // As the desktop's foot: the project, what a new review would be of
    // (★ launches it), and how the reviews go.
    let target = review.branch.clone().unwrap_or_else(|| t("cambios sin commitear").to_string());
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![Span::raw(format!("📁 {}", crate::tui::tasks::project_name(&review.cwd))), Span::styled("  (o)", DIM)]));
    lines.push(Line::from(vec![Span::raw(format!("◎ {target}")), Span::styled("  (b/p) · ★ r", DIM)]));
    let super::run_groups::RunsSummary { done, total, live } = review.runs_summary;
    lines.push(Line::styled(tf("TERMINADAS {done}/{total}", &[("done", &done), ("total", &total)]), DIM));
    lines.push(Line::styled(tf("EN CURSO {live}", &[("live", &live)]), DIM));
    lines
}

/// The key a click on the foot's buttons presses: lines 0 to 2 are theirs.
pub(crate) fn footer_key_at(line: usize, column: u16, width: u16) -> Option<KeyCode> {
    foot_icon_at(line, column, width).map(|icon| icon.key)
}

/// The name of the head's button at `line`, `column`, if it is on one.
pub(crate) fn tip_at(review: &ReviewState, line: usize, column: u16, width: u16) -> Option<&'static str> {
    let is_their_line = line < BUTTON_LINES;
    icon_at(&head_icons(review), column, width).filter(|_| is_their_line).map(|icon| icon.tip)
}

/// The name of the foot's button at `line`, `column`, if it is on one.
pub(crate) fn footer_tip_at(line: usize, column: u16, width: u16) -> Option<&'static str> {
    foot_icon_at(line, column, width).map(|icon| icon.tip)
}

fn foot_icon_at(line: usize, column: u16, width: u16) -> Option<Icon> {
    let is_their_line = line < BUTTON_LINES;
    icon_at(&foot_icons(), column, width).filter(|_| is_their_line)
}

/// The header, each line with what a click on it does: one table for both.
fn rows(review: &ReviewState, width: u16) -> Vec<(Line<'static>, Hit)> {
    let icons = head_icons(review);
    let auto = review.auto_refresh;
    let lines = buttons(&icons, |key| auto && key == KeyCode::Char('U'), width);
    let mut rows: Vec<_> = lines.into_iter().map(|line| (line, Hit::Icons(icons.clone()))).collect();
    // One line, like the desktop's ⚙, until asked for: the rail is the reviews'.
    if !review.settings_open {
        rows.push((settings_line(review), Hit::Key(KeyCode::Char('S'))));
        return with_lists(review, rows, width);
    }
    rows.push((Line::from(Span::styled(agents_badge(review), Style::new().add_modifier(Modifier::BOLD))), Hit::Nothing));
    rows.push((labelled(t("Base: "), review.base.clone(), ""), Hit::Key(KeyCode::Char('b'))));
    rows.push((labelled(t("Agente: "), agent_label(&review.agent), " ▾"), Hit::Key(KeyCode::Char('g'))));
    let compare = if review.compare { "x" } else { " " };
    rows.push((Line::raw(format!("[{compare}] {}", t("Comparar agentes"))), Hit::Key(KeyCode::Char('x'))));
    // Dimmed while compare is off, which is when they do nothing.
    let extra = if review.compare { Style::default() } else { DIM };
    let pass = |agent: &Option<String>| agent.as_deref().map_or(t("Ninguno").to_string(), agent_label);
    rows.push((Line::styled(tf("  Secundario: {agent}", &[("agent", &pass(&review.secondary))]), extra), Hit::Key(KeyCode::Char('G'))));
    rows.push((Line::styled(tf("  Terciario: {agent}", &[("agent", &pass(&review.tertiary))]), extra), Hit::Key(KeyCode::Char('t'))));
    with_lists(review, rows, width)
}

/// The agents and the base, folded into one line that opens them (`S`).
fn settings_line(review: &ReviewState) -> Line<'static> {
    let mut names: Vec<String> = Vec::new();
    for agent in review.run_agents() {
        names.push(agent_label(agent));
    }
    Line::from(vec![
        Span::raw("⚙ "),
        Span::styled(names.join(" + "), Style::new().add_modifier(Modifier::BOLD)),
        Span::styled(tf(" · base {base}", &[("base", &review.base)]), DIM),
    ])
}

/// What follows the settings: the lists' tabs, the filter, what is loading
/// and what went wrong.
fn with_lists(review: &ReviewState, mut rows: Vec<(Line<'static>, Hit)>, width: u16) -> Vec<(Line<'static>, Hit)> {
    rows.push((Line::raw(""), Hit::Nothing));
    rows.push((tabs_line(review), Hit::Tabs));
    let filter = match review.search.is_empty() {
        true => Line::from(Span::styled(t("⌕ Filtrar…"), DIM)),
        false => Line::raw(format!("⌕ {}", review.search)),
    };
    rows.push((filter, Hit::Key(KeyCode::F(3))));
    if review.loading {
        rows.push((Line::styled(t("Cargando…"), ON), Hit::Nothing));
    }
    // A gh error does not fit the rail, and cut off only its start is read.
    for line in super::draw::wrapped(&review.status, width) {
        if line.is_empty() {
            continue;
        }
        rows.push((Line::styled(line, ERROR), Hit::Nothing));
    }
    rows
}

/// The desktop's buttons over the rail: open a repo, refresh, refresh on its
/// own, saved reviews, and run (stop, while running).
fn head_icons(review: &ReviewState) -> Vec<Icon> {
    let run = match review.running {
        true => Icon { glyph: "■", key: KeyCode::Char('c'), tip: t("Parar (c)") },
        false => Icon { glyph: "★", key: KeyCode::Char('r'), tip: "AI Review (r)" },
    };
    vec![
        Icon { glyph: "⌂", key: KeyCode::Char('o'), tip: t("Abrir repo… (o)") },
        Icon { glyph: "↻", key: KeyCode::Char('u'), tip: t("Actualizar (u)") },
        Icon { glyph: "◉", key: KeyCode::Char('U'), tip: t("Auto-actualizar (U)") },
        Icon { glyph: "≡", key: KeyCode::Char('h'), tip: t("Historial (h)") },
        run,
    ]
}

/// The desktop's buttons under the files: open or close them all, as a tree,
/// in two columns, copy the diff, and to the comment before and after.
fn foot_icons() -> Vec<Icon> {
    [
        ("⇕", 'z', t("Expandir / colapsar todo (z)")),
        ("⊞", 'l', t("Vista árbol / lista (l)")),
        ("◫", '2', t("Vista dividida / unificada (2)")),
        ("⎘", 'C', t("Copiar diff (C)")),
        ("‹", ',', t("Comentario anterior (,)")),
        ("›", '.', t("Comentario siguiente (.)")),
    ]
    .into_iter()
    .map(|(glyph, key, tip)| Icon { glyph, key: KeyCode::Char(key), tip })
        .collect()
}

/// The columns from one button to the next: with a gap between them when
/// they all fit with it in `width`, touching when not.
fn stride(count: usize, width: u16) -> u16 {
    let spaced = count as u16 * (ICON_WIDTH + 1) - 1;
    match spaced <= width {
        true => ICON_WIDTH + 1,
        false => ICON_WIDTH,
    }
}

/// The icons as three-line buttons: a half block over the glyph, the glyph
/// on its ground, a half block under; `lit` says which are on.
fn buttons(icons: &[Icon], lit: impl Fn(KeyCode) -> bool, width: u16) -> Vec<Line<'static>> {
    let gap = " ".repeat(usize::from(stride(icons.len(), width) - ICON_WIDTH));
    let edge = |block: char| {
        let mut spans = Vec::new();
        for _ in icons {
            spans.push(Span::styled(block.to_string().repeat(3), Style::new().fg(GROUND)));
            spans.push(Span::raw(gap.clone()));
        }
        Line::from(spans)
    };
    let mut glyphs = Vec::new();
    for icon in icons {
        let style = if lit(icon.key) { BUTTON_ON } else { BUTTON };
        glyphs.push(Span::styled(format!(" {} ", icon.glyph), style));
        glyphs.push(Span::raw(gap.clone()));
    }
    vec![edge('▄'), Line::from(glyphs), edge('▀')]
}

/// The button at `column`, if it fell on one and not on a gap.
fn icon_at(icons: &[Icon], column: u16, width: u16) -> Option<Icon> {
    let stride = stride(icons.len(), width);
    let is_on_a_button = column % stride < ICON_WIDTH;
    icons.get(usize::from(column / stride)).filter(|_| is_on_a_button).copied()
}

/// "Agente fijo: Claude", or every agent a compared run takes.
fn agents_badge(review: &ReviewState) -> String {
    let mut names: Vec<String> = Vec::new();
    for agent in review.run_agents() {
        names.push(agent_label(agent));
    }
    match names.as_slice() {
        [one] => tf("Agente fijo: {agent}", &[("agent", one)]),
        many => tf("Agentes fijos: {agents}", &[("agents", &many.join(" + "))]),
    }
}

fn agent_label(agent: &str) -> String {
    bento_review::agents::label(agent).to_string()
}

/// A control: its name dimmed, its value, and a hint of how it opens.
fn labelled(name: &'static str, value: String, after: &'static str) -> Line<'static> {
    Line::from(vec![Span::styled(name, DIM), Span::raw(value), Span::styled(after, DIM)])
}

/// The two tabs of the desktop, the open one underlined. Picking a project
/// is neither: the folder icon opens it.
const TABS: [(&str, char, SidebarTab); 3] = [(n_("Ramas"), 'b', SidebarTab::Branches), ("PRs", 'p', SidebarTab::Prs), ("Reviews", 'i', SidebarTab::Reviews)];

fn tabs_line(review: &ReviewState) -> Line<'static> {
    let mut spans = Vec::new();
    for (label, _, tab) in TABS {
        let style = match review.sidebar_tab == tab {
            true => ON.add_modifier(Modifier::UNDERLINED),
            false => DIM,
        };
        spans.push(Span::styled(format!(" {} ", t(label)), style));
    }
    Line::from(spans)
}

/// Where each tab starts and ends, measured from the labels drawn.
fn tab_ranges() -> Vec<(u16, u16, char)> {
    let mut left = 0;
    let mut ranges = Vec::new();
    for (label, key, _) in TABS {
        let width = label.chars().count() as u16 + 2;
        ranges.push((left, left + width, key));
        left += width;
    }
    ranges
}

/// The key of the tab under `column`, if it fell on one.
fn tab_key_at(column: u16) -> Option<KeyCode> {
    for (start, end, key) in tab_ranges() {
        if (start..end).contains(&column) {
            return Some(KeyCode::Char(key));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: u16 = 22;

    fn state() -> ReviewState {
        let mut review = ReviewState::new("/x/ivozprovider".to_string());
        // Most of these are about the settings, shown whole.
        review.settings_open = true;
        review
    }

    /// The rail is for the reviews, as on the desktop: the agent's settings
    /// are one line until asked for, like the desktop's ⚙.
    #[test]
    fn the_rail_is_titled_reviews_while_it_shows_them() {
        let mut review = ReviewState::new("/x/ivozprovider".to_string());
        review.sidebar_tab = SidebarTab::Reviews;
        assert_eq!(title(&review), "REVIEWS");
    }

    #[test]
    fn the_agent_settings_fold_into_one_line_until_asked_for() {
        let mut review = ReviewState::new("/x/ivozprovider".to_string());
        let lines = text(&header(&review, WIDTH));
        let folded = lines.iter().position(|line| line.starts_with("⚙")).expect("the settings' line");
        assert!(lines[folded].contains("Claude"), "{}", lines[folded]);
        assert!(!lines.iter().any(|line| line.contains("Secundario")));
        assert_eq!(key_at(&review, folded, 1, WIDTH), Some(KeyCode::Char('S')));
        review.settings_open = true;
        assert!(text(&header(&review, WIDTH)).iter().any(|line| line.contains("Secundario")));
    }

    /// Like the desktop's foot: the project, what a new review is of, and
    /// how the reviews go.
    #[test]
    fn the_rail_foot_says_the_project_what_to_review_and_how_the_reviews_go() {
        let review = ReviewState::new("/x/ivozprovider".to_string());
        let foot = text(&footer(&review, WIDTH)).join("\n");
        assert!(foot.contains("ivozprovider"), "{foot}");
        assert!(foot.contains("cambios sin commitear"), "{foot}");
        assert!(foot.contains("TERMINADAS 0/0"), "{foot}");
        assert!(foot.contains("EN CURSO 0"), "{foot}");
    }

    #[test]
    fn the_rail_foot_paints_the_daemon_s_summary() {
        let mut review = ReviewState::new("/x/ivozprovider".to_string());
        review.runs_summary = super::super::run_groups::RunsSummary { done: 4, total: 6, live: 2 };
        let foot = text(&footer(&review, WIDTH)).join("\n");
        assert!(foot.contains("TERMINADAS 4/6"), "{foot}");
        assert!(foot.contains("EN CURSO 2"), "{foot}");
    }

    fn text(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    fn line_of(review: &ReviewState, starts: &str) -> usize {
        text(&header(review, WIDTH)).iter().position(|line| line.trim_start().starts_with(starts)).unwrap_or_else(|| panic!("{starts}"))
    }

    #[test]
    fn it_has_the_desktop_s_controls_in_its_order() {
        let review = state();
        let lines = text(&header(&review, WIDTH));
        let order = ["⌂", "Agente fijo: Claude", "Base: ", "Agente: Claude", "[ ] Comparar agentes", "Secundario", "Terciario", "Ramas", "⌕ Filtrar…"];
        let mut found: Vec<usize> = Vec::new();
        for wanted in order {
            let at = lines.iter().position(|line| line.contains(wanted));
            found.push(at.unwrap_or_else(|| panic!("{wanted} in {lines:?}")));
        }
        assert!(found.windows(2).all(|pair| pair[0] < pair[1]), "{lines:?}");
        assert!(lines[1].contains('↻') && lines[1].contains('◉') && lines[1].contains('≡') && lines[1].contains('★'), "{lines:?}");
        assert!(lines.iter().all(|line| !line.contains("(g)") && !line.contains("(x)")), "no keys spelt out: {lines:?}");
    }

    #[test]
    fn the_title_is_the_project() {
        assert_eq!(title(&state()), "IVOZPROVIDER");
    }

    #[test]
    fn comparing_names_every_agent_that_will_run() {
        let mut review = state();
        review.compare = true;
        review.secondary = Some("codex".into());
        assert!(text(&header(&review, WIDTH)).iter().any(|line| line.contains("Agentes fijos: Claude + Codex")));
    }

    #[test]
    fn each_control_presses_its_key() {
        let review = state();
        for (starts, key) in [("Base:", KeyCode::Char('b')), ("Agente:", KeyCode::Char('g')), ("[ ] Comparar", KeyCode::Char('x')), ("Secundario", KeyCode::Char('G')), ("Terciario", KeyCode::Char('t')), ("⌕", KeyCode::F(3))] {
            assert_eq!(key_at(&review, line_of(&review, starts), 3, WIDTH), Some(key), "{starts}");
        }
        assert_eq!(key_at(&review, line_of(&review, "Agente fijo"), 3, WIDTH), None, "a label, not a button");
    }

    #[test]
    fn each_icon_presses_its_own_key() {
        let review = state();
        let wanted = [KeyCode::Char('o'), KeyCode::Char('u'), KeyCode::Char('U'), KeyCode::Char('h'), KeyCode::Char('r')].map(Some);
        // Any of a button's three lines and three columns presses it.
        for line in 0..3 {
            for column in 0..3 {
                let keys: Vec<Option<KeyCode>> = (0..5).map(|index| key_at(&review, line, index * 4 + column, WIDTH)).collect();
                assert_eq!(keys, wanted, "line {line}, column {column}");
            }
            assert_eq!(key_at(&review, line, 3, WIDTH), None, "the gap between two buttons");
            assert_eq!(key_at(&review, line, 5 * 4 + 1, WIDTH), None, "past the last icon");
        }
    }

    #[test]
    fn the_icons_read_as_buttons_not_as_faint_text() {
        let review = state();
        let rows = [header(&review, WIDTH).remove(1), footer(&review, WIDTH).remove(1)];
        for line in &rows {
            for span in &line.spans {
                if span.content.trim().is_empty() {
                    continue;
                }
                assert!(span.style.bg.is_some(), "{:?} has a button's ground", span.content);
                assert_ne!(span.style.fg, Some(Color::DarkGray), "{:?} is not dimmed", span.content);
            }
        }
    }

    #[test]
    fn the_buttons_are_three_lines_tall_with_the_same_glyphs() {
        let review = state();
        let head = text(&header(&review, WIDTH));
        let foot = text(&footer(&review, WIDTH));
        for (lines, glyphs) in [(&head, "⌂↻◉≡★"), (&foot, "⇕⊞◫⎘‹›")] {
            assert!(lines[0].chars().all(|c| c == '▄' || c == ' ') && lines[0].contains('▄'), "{lines:?}");
            assert!(glyphs.chars().all(|glyph| lines[1].contains(glyph)), "{lines:?}");
            assert!(lines[2].chars().all(|c| c == '▀' || c == ' ') && lines[2].contains('▀'), "{lines:?}");
        }
        assert!(head[..3].iter().chain(&foot[..3]).all(|line| line.chars().count() <= usize::from(WIDTH)), "inside the rail");
    }

    #[test]
    fn every_glyph_is_counted_one_cell() {
        // ratatui counts "☰" two cells (Unicode 16) while Terminal.app draws
        // it in one, which leaves the button's middle row a cell too long.
        use unicode_width::UnicodeWidthStr;
        let mut review = state();
        let mut icons = head_icons(&review);
        icons.extend(foot_icons());
        review.running = true;
        icons.extend(head_icons(&review));
        let mut glyphs: Vec<&str> = Vec::new();
        for icon in &icons {
            glyphs.push(icon.glyph);
        }
        for glyph in glyphs {
            assert_eq!(glyph.width(), 1, "{glyph:?}");
        }
    }

    #[test]
    fn each_button_is_named_with_its_key_and_nothing_else_is() {
        let review = state();
        assert_eq!(tip_at(&review, 1, 1, WIDTH), Some("Abrir repo… (o)"));
        assert_eq!(tip_at(&review, 0, 4 * 4, WIDTH), Some("AI Review (r)"));
        assert_eq!(tip_at(&review, 1, 3, WIDTH), None, "the gap between buttons");
        assert_eq!(tip_at(&review, 3, 1, WIDTH), None, "the line under them");
        assert_eq!(footer_tip_at(2, 3 * 3, WIDTH), Some("Copiar diff (C)"), "touching: six do not fit spaced");
        assert_eq!(footer_tip_at(3, 1, WIDTH), None, "the count under them");
    }

    #[test]
    fn the_eye_is_lit_while_it_refreshes_on_its_own() {
        let mut review = state();
        let eye = |review: &ReviewState| header(review, WIDTH)[1].spans.iter().find(|span| span.content.contains('◉')).unwrap().style;
        assert_eq!(eye(&review), BUTTON);
        review.auto_refresh = true;
        assert_eq!(eye(&review), BUTTON_ON);
    }

    #[test]
    fn running_the_star_stops_it() {
        let mut review = state();
        review.running = true;
        assert!(text(&header(&review, WIDTH))[1].contains('■'));
        assert_eq!(key_at(&review, 1, 4 * 4 + 1, WIDTH), Some(KeyCode::Char('c')));
    }

    #[test]
    fn the_tabs_mark_the_open_one_and_each_opens_its_own() {
        let mut review = state();
        review.sidebar_tab = SidebarTab::Prs;
        let line = line_of(&review, "Ramas");
        let tabs = &header(&review, WIDTH)[line];
        let mut marked: Vec<&str> = Vec::new();
        for span in &tabs.spans {
            if !span.style.add_modifier.contains(Modifier::UNDERLINED) {
                continue;
            }
            marked.push(span.content.trim());
        }
        assert_eq!(marked, ["PRs"]);
        let prs = tabs.to_string().find("PRs").unwrap() as u16;
        assert_eq!(key_at(&review, line, 1, WIDTH), Some(KeyCode::Char('b')));
        assert_eq!(key_at(&review, line, prs, WIDTH), Some(KeyCode::Char('p')));
    }

    #[test]
    fn the_filter_shows_what_is_typed() {
        let mut review = state();
        review.search = "2317".into();
        assert!(text(&header(&review, WIDTH)).iter().any(|line| line == "⌕ 2317"));
    }

    #[test]
    fn a_long_error_is_wrapped_inside_the_rail() {
        let mut review = state();
        review.status = "GitHub no encuentra irontec-comms/deitu: si el remoto no es de GitHub, aquí no hay PRs".into();
        let lines = text(&header(&review, WIDTH));
        let said = lines.join(" ");
        assert!(said.contains("irontec-comms/deitu:") && said.ends_with("no hay PRs"), "nothing lost: {lines:?}");
        assert!(lines.iter().all(|line| line.chars().count() <= usize::from(WIDTH)), "{lines:?}");
    }

    #[test]
    fn the_foot_counts_the_reviewed_and_its_buttons_press_their_keys() {
        let review = state();
        let lines = text(&footer(&review, WIDTH));
        assert_eq!(lines[3], "0/0 revisados");
        let wanted = [KeyCode::Char('z'), KeyCode::Char('l'), KeyCode::Char('2'), KeyCode::Char('C'), KeyCode::Char(','), KeyCode::Char('.')].map(Some);
        // Six spaced buttons need 23 columns: in the narrow rail they touch.
        for line in 0..3 {
            let keys: Vec<Option<KeyCode>> = (0..6).map(|index| footer_key_at(line, index * 3 + 1, WIDTH)).collect();
            assert_eq!(keys, wanted, "narrow, line {line}");
            let keys: Vec<Option<KeyCode>> = (0..6).map(|index| footer_key_at(line, index * 4 + 1, 30)).collect();
            assert_eq!(keys, wanted, "wide, line {line}");
        }
        assert_eq!(footer_key_at(1, 3, 30), None, "a gap, once there is room for one");
        assert_eq!(footer_key_at(3, 1, WIDTH), None, "the count is not a button");
    }
}
