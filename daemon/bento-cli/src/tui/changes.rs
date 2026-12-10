//! The middle of the Tasks tab, as the app draws it: the task's changed
//! files, each with its state and `+N -M`, opening into its diff in two
//! columns (or one). The files and their counts are `bento_review::changes`;
//! the diff lines are painted by `diff_view`, the same as Review's.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use bento_review::changes::WorktreeChange;
use bento_review::diff_lines::{diff_lines, split_rows, DiffLine, DiffLineKind};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::code_selection::{Selection, Side};
use super::diff_view::{split_line, unified_line};
use crate::i18n::t;

const DIM: Style = Style::new().fg(Color::DarkGray);
const ADDED: Style = Style::new().fg(Color::Rgb(158, 206, 106));
const REMOVED: Style = Style::new().fg(Color::Rgb(247, 118, 110));
const CURSOR: Style = Style::new().bg(Color::Indexed(236));
/// What the "no changes" line belongs to: no file.
const NO_FILE: usize = usize::MAX;

#[derive(Default)]
pub(super) struct ChangesView {
    pub(super) files: Vec<WorktreeChange>,
    /// Open files, by path, so a refresh keeps them open.
    expanded: HashSet<String>,
    /// The file the keyboard is on.
    pub(super) cursor: usize,
    /// Two columns (old | new) or one.
    pub(super) split: bool,
    /// Characters of code panned out of sight on the left, for long lines.
    pub(super) left: usize,
    /// Code picked with the mouse, and while the button is down, the line
    /// and side the press began on.
    pub(super) selection: Option<Selection>,
    pub(super) press: Option<(usize, Side)>,
    /// A search result gone to, by file and line: marked until the cursor
    /// moves or another search goes elsewhere.
    pub(super) spot: Option<(String, u32)>,
    /// Each open file's diff as last painted. Highlighting is the costly part
    /// and a draw happens on every key, wheel turn and byte of the docked
    /// terminal, so a diff is painted again only when it, the width or the
    /// layout changes.
    painted: RefCell<HashMap<String, Painted>>,
    /// How many diffs were painted, to see the cache work.
    pub(super) paints: Cell<usize>,
}

struct Painted {
    patch: String,
    width: u16,
    split: bool,
    left: usize,
    lines: Rc<Vec<Line<'static>>>,
}

impl ChangesView {
    pub(super) fn new() -> Self {
        Self { split: true, ..Self::default() }
    }

    /// New files from a refresh, keeping what was open and where the cursor was.
    pub(super) fn replace(&mut self, files: Vec<WorktreeChange>) {
        let on = self.files.get(self.cursor).map(|file| file.path.clone());
        self.files = files;
        let paths: HashSet<&str> = self.files.iter().map(|file| file.path.as_str()).collect();
        self.painted.borrow_mut().retain(|path, _| paths.contains(path.as_str()));
        let still_there = self.files.iter().position(|file| Some(&file.path) == on.as_ref());
        self.cursor = still_there.unwrap_or_else(|| self.cursor.min(self.files.len().saturating_sub(1)));
    }

    pub(super) fn toggle(&mut self, file: usize) {
        let Some(path) = self.files.get(file).map(|file| file.path.clone()) else { return };
        if !self.expanded.remove(&path) {
            self.expanded.insert(path);
        }
    }

    /// Pans the open diffs sideways by `by` characters, from their start to
    /// where the longest line's end is on screen.
    pub(super) fn pan(&mut self, by: i32, width: u16) {
        self.left = self.left.saturating_add_signed(by as isize).min(self.pan_max(width));
    }

    /// How far the open diffs can pan at `width`: 0 when every line fits.
    pub(super) fn pan_max(&self, width: u16) -> usize {
        let mut longest = 0;
        for file in &self.files {
            if !self.expanded.contains(&file.path) {
                continue;
            }
            for row in code_rows(&file.patch) {
                longest = longest.max(row.text.chars().count());
            }
        }
        longest.saturating_sub(self.code_room(width))
    }

    /// Characters of code a diff line shows at `width`: what is left after
    /// the line number and the sign, in each column when there are two.
    pub(super) fn code_room(&self, width: u16) -> usize {
        match self.split {
            true => (usize::from(width.saturating_sub(5)) / 2).saturating_sub(7),
            false => usize::from(width).saturating_sub(9),
        }
    }

    pub(super) fn move_cursor(&mut self, by: i32) {
        let last = self.files.len().saturating_sub(1) as i32;
        self.cursor = (self.cursor as i32 + by).clamp(0, last.max(0)) as usize;
    }

    /// Every line of the view at `width`, each with the file it belongs to.
    /// For tests and for small views: drawing uses `visible`.
    pub(super) fn lines(&self, width: u16, focused: bool) -> Vec<(Line<'static>, usize)> {
        if self.files.is_empty() {
            return vec![(Line::from(Span::styled(t("Sin cambios"), DIM)), NO_FILE)];
        }
        let mut lines = Vec::new();
        for index in 0..self.files.len() {
            let block = self.block(index, width, focused);
            lines.extend(block.into_iter().map(|line| (line, index)));
        }
        lines
    }

    /// The `count` lines from line `from`: only what is on screen is built.
    pub(super) fn visible(&self, width: u16, focused: bool, from: usize, count: usize) -> Vec<Line<'static>> {
        if self.files.is_empty() {
            let mut lines = Vec::new();
            for (line, _) in self.lines(width, focused).into_iter().skip(from).take(count) {
                lines.push(line);
            }
            return lines;
        }
        let until = from.saturating_add(count);
        let mut lines = Vec::new();
        let mut top = 0;
        for (index, height) in self.heights(width).into_iter().enumerate() {
            let is_on_screen = top + height > from && top < until;
            if is_on_screen {
                let skip = from.saturating_sub(top);
                let take = until.min(top + height) - top - skip;
                lines.extend(self.block(index, width, focused).into_iter().skip(skip).take(take));
            }
            top += height;
            if top >= until {
                break;
            }
        }
        lines
    }

    /// How many lines the whole view takes at `width`.
    pub(super) fn len(&self, width: u16) -> usize {
        match self.files.is_empty() {
            true => 1,
            false => self.heights(width).iter().sum(),
        }
    }

    /// Each file's lines: its heading, and its diff when open.
    fn heights(&self, width: u16) -> Vec<usize> {
        let mut heights = Vec::new();
        for file in &self.files {
            if !self.expanded.contains(&file.path) {
                heights.push(1);
                continue;
            }
            heights.push(1 + self.diff(file, width).len());
        }
        heights
    }

    fn block(&self, index: usize, width: u16, focused: bool) -> Vec<Line<'static>> {
        let file = &self.files[index];
        let open = self.expanded.contains(&file.path);
        let is_cursor = focused && index == self.cursor;
        let style = if is_cursor { CURSOR } else { Style::new() };
        let mut block = vec![heading(file, open, width, style)];
        if open {
            block.extend(self.diff(file, width).iter().cloned());
        }
        block
    }

    /// A file's diff without git's header lines, in the layout chosen,
    /// painted once and kept until it, the width or the layout changes.
    fn diff(&self, file: &WorktreeChange, width: u16) -> Rc<Vec<Line<'static>>> {
        if let Some(painted) = self.painted.borrow().get(&file.path) {
            let is_current = painted.width == width && painted.split == self.split && painted.left == self.left && painted.patch == file.patch;
            if is_current {
                return painted.lines.clone();
            }
        }
        self.paints.set(self.paints.get() + 1);
        let rows = code_rows(&file.patch);
        let lines: Vec<Line<'static>> = match self.split {
            false => rows.iter().map(|row| unified_line(row, &file.path, self.left)).collect(),
            true => split_rows(rows).iter().map(|row| split_line(row, width, &file.path, self.left)).collect(),
        };
        let lines = Rc::new(lines);
        let painted = Painted { patch: file.patch.clone(), width, split: self.split, left: self.left, lines: lines.clone() };
        self.painted.borrow_mut().insert(file.path.clone(), painted);
        lines
    }

    /// Opens the file at `path` with the cursor on it and gives the view line
    /// that shows its line `number` (as the file is now). None when the file
    /// did not change or its diff does not reach that line; nothing opens.
    pub(super) fn reveal(&mut self, width: u16, path: &str, number: u32) -> Option<usize> {
        let index = self.files.iter().position(|file| file.path == path)?;
        let row = self.row_of(index, number)?;
        self.expanded.insert(path.to_string());
        self.cursor = index;
        let heading = self.heights(width).iter().take(index).sum::<usize>();
        Some(heading + 1 + row)
    }

    /// The view line of `spot`, when its file is open and its line shown.
    pub(super) fn spot_line(&self, width: u16) -> Option<usize> {
        let (path, number) = self.spot.as_ref()?;
        let index = self.files.iter().position(|file| &file.path == path).filter(|_| self.expanded.contains(path))?;
        let heading = self.heights(width).iter().take(index).sum::<usize>();
        Some(heading + 1 + self.row_of(index, *number)?)
    }

    /// Which row of file `index`'s diff, as `diff` lays them, shows its line
    /// `number` as the file is now.
    fn row_of(&self, index: usize, number: u32) -> Option<usize> {
        let rows = code_rows(&self.files[index].patch);
        let number = Some(u64::from(number));
        match self.split {
            true => split_rows(rows).iter().position(|row| row.right.as_ref().is_some_and(|right| right.new_no == number)),
            false => rows.iter().position(|row| row.new_no == number),
        }
    }

    /// The file under line `line` of the view (scroll already added).
    pub(super) fn file_at(&self, width: u16, line: usize) -> Option<usize> {
        let mut top = 0;
        for (index, height) in self.heights(width).into_iter().enumerate() {
            if line < top + height {
                return Some(index);
            }
            top += height;
        }
        None
    }

    /// The file whose heading is line `line` of the view; None on its diff.
    pub(super) fn heading_at(&self, width: u16, line: usize) -> Option<usize> {
        let file = self.file_at(width, line)?;
        let is_heading = self.heights(width).iter().take(file).sum::<usize>() == line;
        is_heading.then_some(file)
    }

    /// The code of view lines `lines` on `side`, top down and without line
    /// numbers or signs: what a mouse selection copies. Headings, hunk
    /// headings and a side a line does not have give nothing.
    pub(super) fn code_of(&self, width: u16, lines: std::ops::RangeInclusive<usize>, side: Side) -> Vec<String> {
        let mut code = Vec::new();
        let mut top = 0;
        for (file, height) in self.files.iter().zip(self.heights(width)) {
            let diff = top + 1..top + height;
            let picked = (*lines.start()).max(diff.start)..(*lines.end() + 1).min(diff.end);
            top += height;
            if picked.is_empty() {
                continue;
            }
            let rows = code_rows(&file.patch);
            let skip = picked.start - diff.start;
            let take = picked.len();
            if side == Side::Whole {
                for row in rows.iter().skip(skip).take(take) {
                    code.extend(code_text(Some(row)));
                }
                continue;
            }
            for row in split_rows(rows).iter().skip(skip).take(take) {
                let half = if side == Side::Old { row.left.as_ref() } else { row.right.as_ref() };
                code.extend(code_text(half));
            }
        }
        code
    }

    /// The first line of the cursor's file, to keep it on screen.
    pub(super) fn cursor_line(&self, width: u16) -> usize {
        self.heights(width).iter().take(self.cursor).sum()
    }
}

/// A patch's diff rows without git's header lines.
fn code_rows(patch: &str) -> Vec<DiffLine> {
    let mut rows = Vec::new();
    for row in diff_lines(patch) {
        if row.kind == DiffLineKind::Header {
            continue;
        }
        rows.push(row);
    }
    rows
}

/// A diff row's code, or nothing for a hunk heading or a missing side.
fn code_text(row: Option<&bento_review::diff_lines::DiffLine>) -> Option<String> {
    row.filter(|row| row.kind != DiffLineKind::Hunk).map(|row| row.text.clone())
}

/// Characters a Shift+arrow pans the diffs by, and a sideways wheel step.
pub(super) const KEY_PAN: i32 = 8;
pub(super) const MOUSE_PAN: i32 = 2;

/// How far a key pans the diffs: Shift with ← or →. The bare arrows keep
/// their jobs (back to the tasks, and nothing).
pub(super) fn key_pan(key: crossterm::event::KeyEvent) -> Option<i32> {
    use crossterm::event::{KeyCode, KeyModifiers};
    if !key.modifiers.contains(KeyModifiers::SHIFT) {
        return None;
    }
    match key.code {
        KeyCode::Left => Some(-KEY_PAN),
        KeyCode::Right => Some(KEY_PAN),
        _ => None,
    }
}

/// How far a mouse event pans the diffs: a sideways swipe, or the wheel with
/// Shift held, as terminals that have no sideways wheel send it.
pub(super) fn mouse_pan(mouse: crossterm::event::MouseEvent) -> Option<i32> {
    use crossterm::event::{KeyModifiers, MouseEventKind};
    let shifted = mouse.modifiers.contains(KeyModifiers::SHIFT);
    match mouse.kind {
        MouseEventKind::ScrollLeft => Some(-MOUSE_PAN),
        MouseEventKind::ScrollRight => Some(MOUSE_PAN),
        MouseEventKind::ScrollUp if shifted => Some(-MOUSE_PAN),
        MouseEventKind::ScrollDown if shifted => Some(MOUSE_PAN),
        _ => None,
    }
}

/// A file's heading: caret, path, then its state and counts at the right edge.
fn heading(file: &WorktreeChange, open: bool, width: u16, style: Style) -> Line<'static> {
    let caret = if open { "▾" } else { "▸" };
    let left = format!("{caret} {}", file.path);
    let mut right: Vec<Span<'static>> = vec![Span::styled(file.state.to_uppercase(), DIM)];
    if file.added > 0 {
        right.push(Span::styled(format!(" +{}", file.added), ADDED));
    }
    if file.removed > 0 {
        right.push(Span::styled(format!(" -{}", file.removed), REMOVED));
    }
    let right_width: usize = right.iter().map(|span| span.content.chars().count()).sum();
    let room = usize::from(width).saturating_sub(left.chars().count() + right_width).max(1);
    let mut spans = vec![Span::styled(left, style.add_modifier(Modifier::BOLD)), Span::styled(" ".repeat(room), style)];
    spans.extend(right.into_iter().map(|span| span.patch_style(style)));
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, state: &str, patch: &str) -> WorktreeChange {
        let lines = diff_lines(patch);
        let count = |kind| lines.iter().filter(|line| line.kind == kind).count() as u32;
        WorktreeChange { path: path.into(), state: state.into(), added: count(DiffLineKind::Added), removed: count(DiffLineKind::Removed), patch: patch.into() }
    }

    const A: &str = "diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\n";
    const B: &str = "diff --git a/b.ts b/b.ts\n--- a/b.ts\n+++ b/b.ts\n@@ -1 +1,2 @@\n x\n+y\n";

    fn view() -> ChangesView {
        let mut view = ChangesView::new();
        view.replace(vec![file("a.ts", "unstaged", A), file("b.ts", "staged", B)]);
        view
    }

    fn text(view: &ChangesView, width: u16) -> Vec<String> {
        view.lines(width, false).iter().map(|(line, _)| line.to_string()).collect()
    }

    #[test]
    fn closed_files_are_one_line_each_with_state_and_counts_at_the_right() {
        let lines = text(&view(), 40);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("▸ a.ts") && lines[0].ends_with("UNSTAGED +1 -1"), "{:?}", lines[0]);
        assert!(lines[1].ends_with("STAGED +1"), "only what there is: {:?}", lines[1]);
        assert_eq!(lines[0].chars().count(), 40);
    }

    #[test]
    fn an_open_file_shows_its_diff_in_two_columns_under_it() {
        let mut view = view();
        view.toggle(0);
        let lines = text(&view, 60);
        assert!(lines[0].starts_with("▾ a.ts"));
        let pair = lines.iter().find(|line| line.contains("old")).expect("the change");
        assert!(pair.contains("new") && pair.contains('│'), "old and new side by side: {pair}");
        assert!(lines.iter().any(|line| line.contains("@@ -1,2 +1,2 @@")), "the hunk heading");
        assert!(!lines.iter().any(|line| line.contains("diff --git")), "git's header is not shown");
        assert!(lines.last().unwrap().starts_with("▸ b.ts"));
    }

    #[test]
    fn in_one_column_the_change_is_two_lines() {
        let mut view = view();
        view.split = false;
        view.toggle(0);
        let lines = text(&view, 60);
        assert!(lines.iter().any(|line| line.contains("-old")) && lines.iter().any(|line| line.contains("+new")));
    }

    #[test]
    fn a_line_found_elsewhere_opens_its_file_on_it() {
        for split in [true, false] {
            let mut view = view();
            view.split = split;
            let width = 60;
            // a.ts closed (0), b.ts's heading (1), its hunk (2), " x" (3), "+y" (4).
            assert_eq!(view.reveal(width, "b.ts", 2), Some(4), "split: {split}");
            assert_eq!(view.cursor, 1);
            assert_eq!(view.heading_at(width, 1), Some(1));
            assert_eq!(view.reveal(width, "b.ts", 40), None, "a line the diff does not show");
            assert_eq!(view.reveal(width, "c.ts", 1), None, "not a changed file");
        }
        let mut spotted = view();
        spotted.reveal(60, "b.ts", 2);
        spotted.spot = Some(("b.ts".into(), 2));
        assert_eq!(spotted.spot_line(60), Some(4));
        spotted.toggle(0);
        let b_heading = (0..20).find(|line| spotted.heading_at(60, *line) == Some(1)).unwrap();
        assert!(b_heading > 1, "a.ts opened above it");
        assert_eq!(spotted.spot_line(60), Some(b_heading + 3), "the spot follows: hunk, \" x\", then \"+y\"");
        spotted.toggle(1);
        assert_eq!(spotted.spot_line(60), None, "its file closed");
        let mut closed = view();
        assert_eq!(closed.reveal(60, "b.ts", 40), None);
        assert_eq!(closed.heading_at(60, 2), None, "b.ts stays closed: a.ts (0), b.ts (1) and nothing more");
    }

    #[test]
    fn only_a_file_s_heading_opens_and_closes_it() {
        let mut view = view();
        view.toggle(0);
        let width = 60;
        let last = view.lines(width, false).len() - 1;
        assert_eq!(view.heading_at(width, 0), Some(0));
        assert_eq!(view.heading_at(width, 2), None, "a line of code is not a heading");
        assert_eq!(view.heading_at(width, last), Some(1));
    }

    const LONG: &str = "diff --git a/l.ts b/l.ts\n--- a/l.ts\n+++ b/l.ts\n@@ -1 +1 @@\n-const first = 1; // and a comment long enough not to fit\n+const later = 2; // and a comment long enough not to fit\n";

    #[test]
    fn the_code_pans_sideways_until_the_longest_line_ends_on_screen() {
        let mut view = ChangesView::new();
        view.replace(vec![file("l.ts", "unstaged", LONG)]);
        view.toggle(0);
        let width = 60;
        view.pan(-4, width);
        assert_eq!(view.left, 0, "nothing left of the start");
        view.pan(6, width);
        let lines = text(&view, width);
        let pair = lines.iter().find(|line| line.contains("first")).expect("the change");
        assert!(pair.contains("-first = 1;") && pair.contains("+later = 2;"), "{pair}");
        // Two columns of 27, less the number and the sign: 20 of code show.
        assert_eq!(view.pan_max(width), 56 - 20);
        view.pan(999, width);
        assert_eq!(view.left, 36);
        view.split = false;
        assert_eq!(view.pan_max(width), 56 - (60 - 9), "one column shows more");
    }

    #[test]
    fn nothing_open_nothing_to_pan() {
        let mut view = ChangesView::new();
        view.replace(vec![file("l.ts", "unstaged", LONG)]);
        assert_eq!(view.pan_max(60), 0);
    }

    #[test]
    fn the_code_of_picked_lines_comes_without_numbers_or_signs() {
        let mut view = view();
        view.toggle(0);
        // Split: the hunk heading, `keep` beside `keep`, `old` beside `new`.
        assert_eq!(view.code_of(60, 1..=3, Side::New), ["keep", "new"]);
        assert_eq!(view.code_of(60, 0..=3, Side::Old), ["keep", "old"], "headings are not code");
        view.split = false;
        assert_eq!(view.code_of(60, 1..=9, Side::Whole), ["keep", "old", "new"], "and stops at the file's end");
    }

    #[test]
    fn shift_and_the_arrows_pan_while_the_bare_arrows_keep_their_jobs() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        assert_eq!(key_pan(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)), Some(KEY_PAN));
        assert_eq!(key_pan(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT)), Some(-KEY_PAN));
        assert_eq!(key_pan(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE)), None);
    }

    #[test]
    fn a_sideways_swipe_or_shift_and_the_wheel_pan() {
        use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
        let mouse = |kind, modifiers| MouseEvent { kind, column: 30, row: 5, modifiers };
        assert_eq!(mouse_pan(mouse(MouseEventKind::ScrollRight, KeyModifiers::NONE)), Some(MOUSE_PAN));
        assert_eq!(mouse_pan(mouse(MouseEventKind::ScrollLeft, KeyModifiers::NONE)), Some(-MOUSE_PAN));
        assert_eq!(mouse_pan(mouse(MouseEventKind::ScrollDown, KeyModifiers::SHIFT)), Some(MOUSE_PAN));
        assert_eq!(mouse_pan(mouse(MouseEventKind::ScrollDown, KeyModifiers::NONE)), None, "the plain wheel scrolls down");
    }

    #[test]
    fn every_line_knows_its_file() {
        let mut view = view();
        view.toggle(0);
        let width = 60;
        let last = view.lines(width, false).len() - 1;
        assert_eq!(view.file_at(width, 0), Some(0));
        assert_eq!(view.file_at(width, 2), Some(0), "a diff line is its file's");
        assert_eq!(view.file_at(width, last), Some(1));
        assert_eq!(view.file_at(width, last + 1), None);
    }

    #[test]
    fn the_cursor_walks_files_and_stays_inside() {
        let mut view = view();
        view.move_cursor(-1);
        assert_eq!(view.cursor, 0);
        view.move_cursor(1);
        view.move_cursor(1);
        assert_eq!(view.cursor, 1);
    }

    #[test]
    fn the_cursor_s_file_is_marked_only_when_focused() {
        let view = view();
        let marked = |focused| view.lines(40, focused)[0].0.spans[0].style.bg;
        assert_eq!(marked(true), CURSOR.bg);
        assert_eq!(marked(false), None);
    }

    #[test]
    fn a_refresh_keeps_open_files_open_and_the_cursor_on_its_file() {
        let mut view = view();
        view.toggle(1);
        view.cursor = 1;
        view.replace(vec![file("new.ts", "untracked", A), file("a.ts", "unstaged", A), file("b.ts", "staged", B)]);
        assert_eq!(view.cursor, 2, "still on b.ts");
        assert!(text(&view, 60).iter().any(|line| line.starts_with("▾ b.ts")));
    }

    #[test]
    fn a_task_without_changes_says_so() {
        let mut view = ChangesView::new();
        view.replace(vec![]);
        assert_eq!(text(&view, 40), ["Sin cambios"]);
    }

    #[test]
    fn an_open_file_is_painted_once_however_often_it_is_drawn() {
        let mut view = view();
        view.toggle(0);
        for _ in 0..5 {
            view.visible(60, true, 0, 40);
            view.file_at(60, 3);
            view.cursor_line(60);
        }
        assert_eq!(view.paints.get(), 1, "the diff is highlighted once, not per draw");
    }

    #[test]
    fn a_new_patch_or_width_paints_again_and_nothing_else_does() {
        let mut view = view();
        view.toggle(0);
        view.visible(60, false, 0, 40);
        view.replace(vec![file("a.ts", "unstaged", A), file("b.ts", "staged", B)]);
        view.visible(60, false, 0, 40);
        assert_eq!(view.paints.get(), 1, "the same patch after a refresh is reused");
        view.visible(80, false, 0, 40);
        assert_eq!(view.paints.get(), 2, "another width is another layout");
        view.replace(vec![file("a.ts", "unstaged", B), file("b.ts", "staged", B)]);
        view.visible(80, false, 0, 40);
        assert_eq!(view.paints.get(), 3, "a changed patch is painted anew");
    }

    #[test]
    fn the_window_is_the_same_lines_the_whole_view_has() {
        let mut view = view();
        view.toggle(0);
        view.toggle(1);
        let all: Vec<String> = view.lines(60, true).iter().map(|(line, _)| line.to_string()).collect();
        let window: Vec<String> = view.visible(60, true, 2, 3).iter().map(|line| line.to_string()).collect();
        assert_eq!(window, all[2..5]);
        assert_eq!(view.len(60), all.len());
        assert!(view.visible(60, true, all.len(), 5).is_empty());
    }
}
