//! Review tab: a persistent split-pane browser (sidebar: base/agent/compare
//! controls + projects/branches/PRs tabs; main: changed files with
//! per-file "reviewed" tracking) mirroring the desktop app's Tech Review
//! panel, plus full-screen drill-downs for a file's diff, a PR's
//! diff/comments, and a running/loaded review — all via the same
//! `review.*`/`projects.*` IPC commands the one-shot `bento review`

mod context;
mod draw;
mod file_diff;
mod filter_memo;
mod drawer_state;
mod format;
mod input;
mod mouse;
pub(in crate::tui) use mouse::ReviewMouse;
mod pr_acted;
mod pr_actions;
mod pr_review;
mod rail_header;
mod rail_lists;
mod rows;
mod saved_reviews;
pub(in crate::tui) mod syntax;
mod projects;
mod run_state;
mod terminal_dock;
mod run_groups;
mod runs;
mod visible;
pub(in crate::tui) mod clipboard;
use clipboard::{copy_to_clipboard, Copy};

pub(super) use draw::draw;
use format::FileFilter;

use serde_json::{json, Value};

use crate::review_stream::ReviewEvent;

/// `select!` needs a future to poll even with no review running;
/// `pending()` never resolves, so that arm simply stays disabled.
async fn recv_optional<T>(rx: &mut Option<tokio::sync::mpsc::UnboundedReceiver<T>>) -> Option<T> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

/// The agents the TUI offers. The list lives in `bento_review::agents`:
/// having it here again was asking for them to drift apart.
use bento_review::agents::AGENTS;
use crate::i18n::t;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum SidebarTab {
    Projects,
    Branches,
    Prs,
    /// The daemon's reviews of the project: running, waiting or recent.
    Reviews,
}

#[derive(Clone, Copy)]
pub(super) enum Focus {
    Sidebar,
    Files,
    /// The report drawer. Arrow keys scroll it instead of moving a selection,
    /// because there is nothing to select in a report.
    Drawer,
}

#[derive(Clone, Copy, PartialEq, Debug)]

enum InputPurpose {
    Ask,
    PrComment,
    /// Commenting on a diff line: the new file's line it's anchored to.
    InlineComment(u64),
    /// Commenting on the whole file, not one of its lines.
    FileComment,
    /// Replying to an already posted comment, by its id.
    CommentReply(u64),
    /// Editing one of yours, by its id.
    CommentEdit(u64),
    /// Submitting a PR review: "APPROVE" | "REQUEST_CHANGES" | "COMMENT".
    PrReview(&'static str),
    /// Editing the author context injected into the review prompt — purely
    /// local state, no request fires on Enter.
    Context,
    /// Filtering the rail: the branch list. Local — nothing is fetched.
    Search,
    /// Filtering the right side: the files and the diff lines.
    FileSearch,
}

/// What a background request came back with. Requests used to be awaited on
/// the event loop, which stopped the redraw and the keys for as long as the
/// daemon took — and `review.prs` shells out to `gh`, which can take a while.
/// Deciding what to ask is synchronous; asking happens off the loop and lands
/// back here.
/// Something the panel has to react to that did not come from the keyboard.
pub(super) enum ReviewUpdate {
    Stream(ReviewEvent),
    Work(Fetched),
    /// The review's terminal wrote something: only a redraw.
    Terminal,
}

pub(super) enum Fetched {
    Files { files: Vec<Value>, viewed: Vec<String> },
    /// What was last said about a branch before reviewing it.
    Context { of: context::ContextOf, text: String },
    Branches(Vec<String>),
    Prs(Vec<Value>),
    Checkpoints(Vec<Value>),
    /// The daemon's reviews, each time they change. Not a request: it does
    /// not count towards what is loading.
    Runs(Vec<Value>),
    /// Where a review was opened in terminals (its task, its terminal), or why not.
    Launched(Result<(String, String), String>),
    /// What a PR brings besides its diff, fetched off the loop (three `gh` calls).
    PrDetail {
        pr: u64,
        checks: String,
        /// How CI goes in a word, from the core's report of the checks.
        ci: String,
        inline: String,
        comments: String,
        raw: Vec<Value>,
        threads: Value,
    },
    /// The PR's saved review and whether its branch moved on, if it has one.
    PrReview { pr: u64, found: Option<(Value, bool)> },
    /// What a PR action came back with, and what it changed, read back.
    PrActed { pr: u64, status: String, comments: Option<Vec<Value>>, threads: Option<Value>, detail: bool },
    /// A review from the history, opened, with whether its branch moved on.
    SavedReview { opened: Option<(Value, bool)> },
    /// A review deleted from the history, or not.
    SavedReviewGone { base: String, run: Option<String>, gone: bool },
    /// A file's diff, for the comparison it was asked in.
    FileDiff { path: String, of: file_diff::DiffOf, diff: String },
    /// The daemon said no: shown, not drawn as an empty list ("there is nothing").
    Failed(String),
}

/// What was cached and what it was built from: if the fingerprint changes, it must be redone.
#[derive(Default)]
struct ParsedDiffs {
    mark: String,
    rows: std::collections::HashMap<String, Vec<format::DiffRow>>,
    /// How many rows come out in total, counted once.
    len: Option<usize>,
    /// How many times a diff has been split, so tests can see whether
    /// the cache is being reused.
    parses: usize,
}

pub(super) struct ReviewState {
    /// The project being reviewed. Starts as wherever `bento` was launched
    /// from; the sidebar's Proyectos tab lets you switch it to any other
    /// directory a currently-open terminal/agent is running in (the same
    /// "known projects" source `/api/projects` uses for the phone remote).
    cwd: String,
    base: String,
    /// The branch to review against `base`. Without it the working tree is
    /// reviewed, which is the usual case; with it you can review someone else's
    /// branch without switching to it.
    branch: Option<String>,
    agent: String,
    /// The extra passes desktop calls "Secundario" and "Terciario". Only used
    /// when `compare` is on; None is its "Ninguno".
    secondary: Option<String>,
    tertiary: Option<String>,
    /// When on, `start_run` reviews with the primary plus whichever extra
    /// passes are picked, and synthesizes their reports — desktop's "Comparar
    /// agentes" toggle.
    compare: bool,
    /// Author-supplied focus notes injected into the review prompt —
    /// mirrors desktop's "Contexto para la review" textarea.
    context: String,
    /// Whose `context` is, and whether what was kept of it has landed.
    context_of: Option<context::ContextOf>,
    context_known: bool,
    /// It as the daemon has it: anything else in `context` was typed here.
    context_kept: String,

    focus: Focus,
    sidebar_tab: SidebarTab,

    files: Vec<Value>,
    /// The panel's marked row, counting the files and the lines of the
    /// expanded diffs: navigation is over a single list, as on the desktop.
    files_selected: usize,
    /// The diffs already split into rows, per file. Splitting them is the expensive
    /// part and the drawing asks for them every frame, so they're cached until
    /// what's visible changes: what's expanded, the search or the two columns.
    parsed: std::cell::RefCell<ParsedDiffs>,
    /// The file filter's last answer, kept while what it reads stays the same.
    filter_memo: std::cell::RefCell<filter_memo::FilterMemo>,
    /// Where the visible part starts, as it was left by the last draw.
    /// The drawing records it —it's what knows how many rows there are and how
    /// many fit— and the mouse reads it to translate a screen row.
    files_offset: std::cell::Cell<usize>,
    /// The diff of each open file, by path. Several at once, which is
    /// what lets you compare two places of a change without going back and forth.
    expanded: std::collections::HashMap<String, String>,
    /// Split view: the old file on the left and the new one on the right,
    /// like the desktop's two-column button.
    split: bool,
    /// Grouped by folder. With sixty files, a flat list of long paths
    /// doesn't say which part of the project each change belongs to.
    tree: bool,
    /// Reread the list on its own, like the desktop's eye: while you work on
    /// the branch, files change and F5 gets forgotten.
    auto_refresh: bool,
    /// When it was last reread: each reread is git plus a new list,
    /// so it can't happen every frame.
    last_refresh: Option<std::time::Instant>,
    file_filter: FileFilter,
    reviewed: std::collections::HashSet<String>,

    output: String,
    scroll: u16,
    drawer_max: std::cell::Cell<u16>,
    hover: Option<rail_header::Tip>,
    help: bool,
    filed: Option<(String, Option<String>)>,
    running: bool,
    shows_review: bool,
    last_progress: String,
    stream_rx: Option<tokio::sync::mpsc::UnboundedReceiver<ReviewEvent>>,
    stream_task: Option<tokio::task::JoinHandle<()>>,
    /// The daemon's reviews, as last heard, and the row picked among the
    /// project's. Listened to from the first time the rail shows them.
    runs: Vec<run_groups::ProjectRuns>,
    runs_folded: std::collections::HashSet<String>,
    runs_selected: usize,
    runs_task: Option<tokio::task::JoinHandle<()>>,
    /// The projects shared with the app, as Tasks lists them, and whether the
    /// rail browses the disk instead for another folder.
    projects: Vec<String>,
    browsing_folders: bool,
    /// A review's terminal to go to: its task's and the terminal's.
    terminal_wanted: Option<(String, String)>,
    /// The review in a terminal on the right (its task and terminal): its
    /// report above, its agent's terminal below (`terminal_dock`).
    pub(in crate::tui) shown_terminal: Option<(String, String)>,
    pub(in crate::tui) dock: crate::tui::dock::Dock,
    report_folded: bool,
    /// The inside of the terminal as last drawn, to fit it when gone into.
    dock_size: std::cell::Cell<(u16, u16)>,
    /// The agent's settings shown whole, rather than as one line.
    pub(super) settings_open: bool,
    /// The review whose report is about to be deleted, waiting for y/n.
    pub(super) pending_forget: Option<String>,
    input_purpose: Option<InputPurpose>,
    input: String,
    /// `true` while the in-flight stream is a `review.run` (vs. a follow-up
    /// `review.ask`) — only a finished `run` gets checkpointed, since an
    /// `ask` either resumes that checkpoint's session or answers from it,
    /// it never needs to replace it.
    is_run_stream: bool,
    session_id: Option<String>,
    session_agent: Option<String>,

    /// Results of requests running off the event loop.
    work_tx: tokio::sync::mpsc::UnboundedSender<Fetched>,
    work_rx: tokio::sync::mpsc::UnboundedReceiver<Fetched>,
    /// How many requests are still out, so the header stops saying "loading"
    /// only when the last one lands.
    in_flight: usize,

    /// Identifies the review in flight, so its saves land on one entry and a
    /// later review of the same branch does not overwrite it.
    run_id: Option<String>,

    /// Whether the drawer is listing past reviews instead of showing one.
    /// The drawer is either "the report" or "which report", never a third
    /// place to look.
    pub(super) showing_history: bool,

    /// Whether the report drawer is on screen. An explicit flag rather than
    /// "is there output": a run that failed before writing anything used to
    /// take the drawer away along with the error inside it. Once open it
    /// stays until the user folds it.
    pub(super) drawer_open: bool,
    /// Width of the report drawer. Kept here rather than in the panel loop
    /// because it is this panel's third column, not a global.
    pub(super) drawer_width: u16,
    /// The width to come back to when it is unfolded.
    pub(super) restored_drawer_width: u16,

    /// True while a daemon call is in flight. The panel awaits those on its
    /// event loop, so it cannot redraw or take keys until one returns; saying
    /// so is the difference between "working" and "it froze".
    pub(super) loading: bool,

    /// Last failed daemon call, shown in the sidebar header. Without it an
    /// old daemon that doesn't know a `review.*`/`projects.*` command is
    /// indistinguishable from "this project has no branches".
    status: String,
    /// The folder being looked at when picking a project, and what's inside.
    /// The desktop opens the system dialog and the phone its browser; this one
    /// only showed projects with an open terminal, which isn't picking.
    browse_path: std::path::PathBuf,
    browse_dirs: Vec<String>,
    projects_selected: usize,
    /// What was typed with `/`. Filters the branch list and the lines of the
    /// diff you're looking at: in a thousand-line diff, searching is the
    /// difference between reviewing and giving up.
    search: String,
    /// And the right side's: files and diff lines. They're two different things
    /// —the desktop has "Filtrar…" over the branches and "Buscar archivos…"
    /// over the list—, and with just one, searching for a branch emptied the file
    /// list.
    file_search: String,
    branches: Vec<String>,
    branches_selected: usize,
    prs: Vec<Value>,
    prs_selected: usize,
    current_pr: Option<u64>,
    pr_detail: String,
    /// What goes in the band under the files: which PR it is and how its CI
    /// is doing. On the desktop it's the bar with the title and the `× CI`.
    pr_summary: String,
    /// The open PR's line comments, as GitHub returns them. They're
    /// read under the line they talk about, not in a separate list.
    inline_comments: Vec<Value>,
    /// Whether the tab has ever been opened.
    entered: bool,
    /// The review threads as GitHub gives them, with their resolved mark.
    /// The mark is GitHub's and the whole team sees it: resolving a conversation
    /// isn't a note each client keeps on its own.
    threads: Value,
    /// The row where a drag through the diff started: with it and the marked one
    /// comes the range being commented, as when dragging on GitHub.
    drag_anchor: Option<usize>,
    pr_status: String,
    checkpoints: Vec<Value>,
    checkpoints_selected: usize,
    /// Whether the running review already sent its document, so it's neither archived
    /// twice nor left unarchived with a daemon that doesn't send it yet.
    has_document: bool,

    /// The file whose diff is being looked at: an inline comment goes against
    /// it, not against whichever is selected in the list.
    current_file: Option<String>,
}

impl ReviewState {
    pub(super) fn new(cwd: String) -> Self {
        let base = bento_review::branches::review_base(&cwd);
        let browse_path = std::path::PathBuf::from(&cwd);
        let (work_tx, work_rx) = tokio::sync::mpsc::unbounded_channel();
        Self {
            cwd,
            base,
            branch: None,
            agent: AGENTS[0].id.to_string(),
            secondary: None,
            tertiary: None,
            compare: false,
            context: String::new(),
            context_of: None,
            context_known: false,
            context_kept: String::new(),
            focus: Focus::Files,
            sidebar_tab: SidebarTab::Branches,
            files: Vec::new(),
            files_selected: 0,
            parsed: std::cell::RefCell::new(ParsedDiffs::default()),
            filter_memo: std::cell::RefCell::new(filter_memo::FilterMemo::default()),
            files_offset: std::cell::Cell::new(0),
            expanded: std::collections::HashMap::new(),
            split: false,
            tree: false,
            auto_refresh: false,
            last_refresh: None,
            file_filter: FileFilter::All,
            reviewed: std::collections::HashSet::new(),
            output: String::new(),
            drawer_max: std::cell::Cell::new(0),
            hover: None,
            help: false,
            filed: None,
            scroll: 0,
            running: false,
            shows_review: false,
            last_progress: String::new(),
            stream_rx: None,
            stream_task: None,
            runs: Vec::new(),
            runs_folded: std::collections::HashSet::new(),
            runs_selected: 0,
            runs_task: None,
            projects: Vec::new(),
            browsing_folders: false,
            terminal_wanted: None,
            shown_terminal: None,
            dock: crate::tui::dock::Dock::new(),
            report_folded: false,
            dock_size: std::cell::Cell::new((0, 0)),
            settings_open: false,
            pending_forget: None,
            input_purpose: None,
            input: String::new(),
            is_run_stream: false,
            session_id: None,
            session_agent: None,
            work_tx,
            work_rx,
            in_flight: 0,
            showing_history: false,
            run_id: None,
            drawer_open: false,
            drawer_width: crate::tui::drawer::DEFAULT_WIDTH,
            restored_drawer_width: crate::tui::drawer::DEFAULT_WIDTH,
            loading: false,
            status: String::new(),
            browse_path,
            browse_dirs: Vec::new(),
            projects_selected: 0,
            search: String::new(),
            file_search: String::new(),
            branches: Vec::new(),
            branches_selected: 0,
            prs: Vec::new(),
            prs_selected: 0,
            current_pr: None,
            pr_detail: String::new(),
            pr_summary: String::new(),
            inline_comments: Vec::new(),
            entered: false,
            threads: Value::Null,
            drag_anchor: None,
            pr_status: String::new(),
            checkpoints: Vec::new(),
            checkpoints_selected: 0,
            has_document: false,
            current_file: None,
        }
    }

    /// Whatever arrives first: a chunk of a running review, or the result of
    /// a request made off the event loop. One method rather than two
    /// receivers, because `select!` in the panel's loop cannot borrow the
    /// state twice while it also has to draw it.
    pub(super) async fn next_update(&mut self) -> Option<ReviewUpdate> {
        let Self { stream_rx, work_rx, dock, .. } = self;
        tokio::select! {
            event = recv_optional(stream_rx) => event.map(ReviewUpdate::Stream),
            fetched = work_rx.recv() => fetched.map(ReviewUpdate::Work),
            _ = dock.changed() => Some(ReviewUpdate::Terminal),
        }
    }


    /// Records that a request went out. The indicator counts them, so two
    /// overlapping requests do not have the first one to land clear it.
    pub(super) fn begin_request(&mut self) {
        self.in_flight += 1;
        self.loading = true;
    }

    /// Applies a result that came back from off the loop.
    pub(super) fn apply_fetched(&mut self, fetched: Fetched) {
        let is_answer = !matches!(fetched, Fetched::Runs(_) | Fetched::Launched(_));
        if is_answer {
            self.in_flight = self.in_flight.saturating_sub(1);
            self.loading = self.in_flight > 0;
        }
        match fetched {
            Fetched::Runs(list) => self.apply_runs(list),
            Fetched::Launched(launched) => self.launched(launched),
            Fetched::Files { files, viewed } => {
                self.files = files;
                self.files_selected = 0;
                self.reviewed = viewed.into_iter().collect();
                self.status.clear();
            }
            Fetched::Context { of, text } => self.apply_context(of, text),
            Fetched::Branches(branches) => { self.branches = branches; self.branches_selected = 0; self.status.clear() }
            Fetched::Prs(prs) => { self.prs = prs; self.prs_selected = 0; self.status.clear() }
            Fetched::Checkpoints(checkpoints) => {
                self.checkpoints = checkpoints;
                self.checkpoints_selected = 0;
                self.status.clear()
            }
            Fetched::PrDetail { pr, checks, ci, inline, comments, raw, threads } => {
                self.threads = threads;
                // What just happened is only cleared when opening another PR:
                // approving refreshes when done, and when the response arrived the
                // error cleared itself, so it looked like it did nothing.
                let same = self.current_pr == Some(pr);
                let header = self.pr_header(pr);
                self.pr_detail = format!("{header}{checks}{inline}\n## {}\n\n{comments}", t("Comentarios"));
                self.pr_summary = self.pr_strip(pr, &ci);
                self.inline_comments = raw;
                self.current_pr = Some(pr);
                self.scroll = 0;
                if !same {
                    self.pr_status.clear();
                    self.look_for_pr_review(pr);
                }
            }
            Fetched::PrReview { pr, found } => self.pr_review_arrived(pr, found),
            Fetched::PrActed { pr, status, comments, threads, detail } => self.pr_acted(pr, status, (comments, threads), detail),
            Fetched::FileDiff { path, of, diff } => self.diff_arrived(path, of, diff),
            Fetched::SavedReview { opened } => self.saved_review_arrived(opened),
            Fetched::SavedReviewGone { base, run, gone } => self.saved_review_gone(&base, run.as_deref(), gone),
            Fetched::Failed(message) => self.status = format!("error: {message}"),
        }
    }

    /// Asks for the changed files off the loop. Two requests, one result:
    /// the list and the per-file "reviewed" marks are always shown together,
    /// so applying them separately would flash a list with no marks.
    pub(super) fn request_files(&mut self) {
        self.request_context();
        self.begin_request();
        let (tx, cwd, base, branch) = (self.work_tx.clone(), self.cwd.clone(), self.base.clone(), self.branch.clone());
        // The open diffs belong to the previous comparison: leaving them there
        // would show another branch's changes under this one's files.
        self.expanded.clear();
        let mut body = json!({ "id": "1", "cmd": "review.files", "cwd": cwd, "base": base });
        // With a branch picked, its files; without it, whatever you have uncommitted.
        if let Some(branch) = &self.branch {
            body["branch"] = json!(branch);
        }
        tokio::spawn(async move {
            let files = crate::request_data(body);
            let viewed = crate::request_data(json!({ "id": "1", "cmd": "review.viewed", "cwd": cwd, "branch": branch, "base": base }));
            let (files, viewed) = tokio::join!(files, viewed);
            let result = match files {
                Ok(files) => Fetched::Files {
                    files: files.as_array().cloned().unwrap_or_default(),
                    viewed: format::strings(&viewed.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default()),
                },
                Err(error) => Fetched::Failed(error.to_string()),
            };
            let _ = tx.send(result);
        });
    }

    pub(super) fn save_reviewed(&self) {
        let body = json!({
            "id": "1", "cmd": "review.viewed_set", "cwd": self.cwd, "branch": self.branch, "base": self.base,
            "paths": self.reviewed.iter().cloned().collect::<Vec<_>>(),
        });
        tokio::spawn(async move {
            let _ = crate::request_data(body).await;
        });
    }
}

impl ReviewState {
    /// Whether automatic rereading is on.
    pub(in crate::tui) fn auto_refresh(&self) -> bool {
        self.auto_refresh
    }

    /// Whether it's time to reread. Every five seconds, like the desktop.
    pub(in crate::tui) fn due_for_refresh(&mut self) -> bool {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(5);

        if !self.auto_refresh {
            return false;
        }
        let now = std::time::Instant::now();
        let due = self.last_refresh.is_none_or(|last| now.duration_since(last) >= EVERY);
        if due {
            self.last_refresh = Some(now);
        }
        due
    }

    /// Fills both halves the first time the tab is opened: the
    /// files and the rail list. Without this, the rail shows "Ramas" active and
    /// empty until you press `b`. It doesn't wait: the panel opens and fills
    /// in as answers arrive.
    ///
    /// Only the first time. It's entered on every Tab, so going to look at a
    /// terminal and coming back closed the open diffs, sent the rail back to Ramas
    /// and lost your place: you had to find the PR again. To reread
    /// there's F5.
    pub(super) fn enter(&mut self) {
        if self.entered {
            return;
        }
        self.entered = true;
        self.open_starting_project();
        self.request_files();
        // The branches are read for the picker; the rail shows the reviews.
        self.request_sidebar_tab(SidebarTab::Branches);
        self.open_runs();
    }

}

/// Identifies one review run. Only has to be unique among the runs of a
/// project, which the clock gives with room to spare.
#[cfg(test)]
mod tests {
    use super::*;
    use super::visible::PaneRow;
    use bento_review::stream::StreamLine;
    use crossterm::event::KeyCode;

    fn state_with(branches: &[&str], search: &str) -> ReviewState {
        let mut state = ReviewState::new("/repo".to_string());
        state.branches = branches.iter().map(|b| b.to_string()).collect();
        state.search = search.to_string();
        state
    }

    fn state_with_files(paths: &[&str]) -> ReviewState {
        let mut state = ReviewState::new("/repo".to_string());
        state.files = paths.iter().map(|p| serde_json::json!({"path": p, "status": "M"})).collect();
        state
    }

    /// A review is the daemon's, so `r` while one runs launches another
    /// (or, asked the same, follows the one running) instead of doing nothing.
    #[tokio::test]
    async fn r_launches_another_review_while_one_is_running() {
        let mut state = state_with(&["main"], "");
        state.running = true;
        state.handle_browse_key(KeyCode::Char('r')).await;
        assert!(state.status.contains("terminal"), "no review was launched: {}", state.status);
    }

    #[test]
    fn a_closed_file_is_one_row_and_an_open_one_carries_its_diff_below() {
        // The desktop expands the diff under the file's row; opening it doesn't
        // cover the list, which is what lets you have two open and compare.
        let mut state = state_with_files(&["a.rs", "b.rs"]);
        assert_eq!(state.pane_rows().len(), 2, "cerrados, un fichero es una fila");

        state.expanded.insert("a.rs".to_string(), "@@ -1 +1 @@\n+uno\n dos".to_string());

        let rows = state.pane_rows();
        assert_eq!(rows.len(), 5, "las tres líneas del diff van bajo a.rs");
        assert!(matches!(rows[0], PaneRow::File(_)));
        assert!(matches!(&rows[1], PaneRow::Diff { path, .. } if path == "a.rs"));
        assert!(matches!(rows[4], PaneRow::File(_)), "b.rs sigue debajo, no desaparece");
    }

    #[test]
    fn the_cursor_over_a_diff_line_knows_its_file_and_its_line() {
        // Commenting on a line needs both things, and with the diff expanded
        // under its file the marked row no longer says on its own which one it is.
        let mut state = state_with_files(&["a.rs"]);
        state.expanded.insert("a.rs".to_string(), "@@ -1,0 +7,1 @@\n+uno".to_string());

        state.files_selected = 2; // la fila del "+uno"

        assert_eq!(state.selected_path().as_deref(), Some("a.rs"));
        assert_eq!(state.selected_diff_line(), Some(7));
    }

    #[test]
    fn the_cursor_over_a_file_row_has_no_line_to_comment() {
        let state = state_with_files(&["a.rs"]);

        assert_eq!(state.selected_path().as_deref(), Some("a.rs"));
        assert_eq!(state.selected_diff_line(), None, "la fila del fichero no es una línea del diff");
    }

    #[tokio::test]
    async fn enter_closes_a_file_that_was_open_instead_of_reloading_it() {
        // An expander closes with the same key that opens it; if Enter
        // fetched the diff again, there'd be no way to close an open
        // file.
        let mut state = state_with_files(&["a.rs"]);
        state.focus = Focus::Files;
        state.expanded.insert("a.rs".to_string(), "@@ -1 +1 @@\n+uno".to_string());

        state.handle_event(press(KeyCode::Enter)).await;

        assert!(state.expanded.is_empty(), "Enter sobre un fichero abierto lo cierra");
        assert!(state.expanded.is_empty(), "y no se va a otra pantalla: sigue siendo la lista");
    }

    #[tokio::test]
    async fn z_collapses_every_open_diff_and_puts_the_cursor_back_on_a_file() {
        // With several diffs open the file list goes off screen;
        // the cursor stayed on a diff line that no longer exists.
        let mut state = state_with_files(&["a.rs", "b.rs"]);
        state.focus = Focus::Files;
        state.expanded.insert("a.rs".to_string(), "@@ -1 +1 @@\n+uno".to_string());
        state.files_selected = 2;

        state.handle_event(press(KeyCode::Char('z'))).await;

        assert!(state.expanded.is_empty());
        assert_eq!(state.files_selected, 0, "el cursor vuelve a una fila que existe");
    }

    #[tokio::test]
    async fn c_over_a_diff_line_comments_it_instead_of_opening_the_review_context() {
        // `c` is the review context throughout the panel; over a diff
        // line it has to be that line's comment, which is what the
        // desktop does with its button on the line.
        let mut state = state_with_files(&["a.rs"]);
        state.focus = Focus::Files;
        state.current_pr = Some(7);
        state.expanded.insert("a.rs".to_string(), "@@ -1,0 +7,1 @@\n+uno".to_string());
        state.files_selected = 2;

        state.handle_event(press(KeyCode::Char('c'))).await;

        assert!(matches!(state.input_purpose, Some(InputPurpose::InlineComment(7))));
    }

    #[tokio::test]
    async fn page_down_moves_the_list_you_are_looking_at_not_the_report() {
        // The TUI captures the mouse, so the terminal's wheel doesn't scroll
        // anything: PgUp/PgDn are the only way to walk a long diff, and
        // they moved the report wherever you were.
        let mut state = state_with_files(&["a.rs"]);
        state.focus = Focus::Files;
        let diff = format!("@@ -1,0 +1,40 @@\n{}", (0..40).map(|n| format!("+{n}")).collect::<Vec<_>>().join("\n"));
        state.expanded.insert("a.rs".to_string(), diff);

        state.handle_event(press(KeyCode::PageDown)).await;

        assert_eq!(state.files_selected, 10);
        assert_eq!(state.scroll, 0, "el informe se queda donde estaba");
    }

    #[test]
    fn the_wheel_carries_the_marked_row_with_it() {
        // Scrolling moves the marked line: it's the one that gets commented and the one
        // that says where you are, so staying still at the top while the
        // text passes underneath is useless.
        let mut state = state_with_files(&["a.rs", "b.rs", "c.rs", "d.rs"]);

        state.scroll_wheel(40, 20, 100, 2);

        assert_eq!(state.files_selected, 2);
    }

    #[test]
    fn the_marked_row_does_not_run_past_the_last_one() {
        let mut state = state_with_files(&["a.rs", "b.rs"]);

        for _ in 0..50 {
            state.scroll_wheel(40, 20, 100, 1);
        }

        assert_eq!(state.files_selected, 1, "no se va más allá de lo que hay");
    }

    #[test]
    fn scrolling_keeps_the_marked_row_in_the_middle() {
        // And the view follows it: what matters when reading a diff is what's
        // around the line you're on.
        let names: Vec<String> = (0..60).map(|n| format!("f{n}.rs")).collect();
        let paths: Vec<&str> = names.iter().map(String::as_str).collect();
        let state = state_with_files(&paths);

        // Height twenty, thirtieth marked: row twenty is at the top.
        assert_eq!(state.scroll_offset(30, 20, 60), 20);
    }

    #[test]
    fn the_wheel_over_the_drawer_still_moves_the_report() {
        let mut state = state_with_files(&["a.rs"]);
        state.drawer_width = 30;
        state.drawer_open = true;
        state.drawer_max.set(40); // what the last draw measured

        state.scroll_wheel(80, 20, 100, 1);

        assert_eq!(state.scroll, 1);
    }

    #[test]
    fn a_comment_in_two_columns_still_lands_on_the_new_line() {
        // The left is the old file; GitHub anchors comments to the
        // new one's numbering, which is the right column.
        let mut state = state_with_files(&["a.rs"]);
        state.split = true;
        state.expanded.insert("a.rs".to_string(), "@@ -1,1 +7,1 @@\n-antes\n+después".to_string());
        state.files_selected = 2;

        assert_eq!(state.selected_diff_line(), Some(7));
    }

    #[test]
    fn the_filters_say_how_many_files_are_of_each_kind() {
        // The desktop always shows them with their count; here `f`
        // switched filters blindly, without saying how many you'd find.
        let mut state = ReviewState::new("/repo".to_string());
        state.files = [("A", "uno.rs"), ("A", "dos.rs"), ("M", "tres.rs"), ("R", "cuatro.rs")]
            .iter()
            .map(|(status, path)| serde_json::json!({"status": status, "path": path}))
            .collect();

        let counts = state.filter_counts();

        assert_eq!(counts[0], (FileFilter::All, 4));
        assert_eq!(counts[1], (FileFilter::Added, 2));
        assert_eq!(counts[2], (FileFilter::Modified, 2), "un renombrado cuenta como modificado");
        assert_eq!(counts[3], (FileFilter::Deleted, 0));
    }

    #[test]
    fn the_counts_follow_the_search_so_they_match_the_list_below() {
        let mut state = ReviewState::new("/repo".to_string());
        state.files = [("A", "uno.rs"), ("A", "dos.rs"), ("M", "tres.rs")]
            .iter()
            .map(|(status, path)| serde_json::json!({"status": status, "path": path}))
            .collect();
        state.file_search = "os".to_string();

        assert_eq!(state.filter_counts()[0], (FileFilter::All, 1), "sólo dos.rs pasa la búsqueda");
        assert_eq!(state.filter_counts()[1], (FileFilter::Added, 1));
    }

    #[test]
    fn the_filter_in_use_is_the_one_highlighted_in_the_bar() {
        // All four are visible at once, so the text doesn't say which is acting:
        // without the highlight there's no way to know.
        let mut state = ReviewState::new("/repo".to_string());
        state.file_filter = FileFilter::Modified;

        let bar = super::rows::filter_bar(&state);
        let mut highlighted: Vec<&str> = Vec::new();
        for span in &bar.spans {
            if !span.style.add_modifier.contains(ratatui::style::Modifier::REVERSED) {
                continue;
            }
            highlighted.push(span.content.as_ref());
        }

        assert_eq!(highlighted, vec![" ~0 modificados "]);
    }

    #[test]
    fn clicking_a_chip_puts_that_filter_and_clicking_a_row_picks_it() {
        // The desktop is mouse-driven: here only the rail and the
        // drawer responded, and the files and their filters did nothing.
        use super::mouse::{file_click, FileClick};
        let state = ReviewState::new("/repo".to_string());
        let area = ratatui::layout::Rect::new(20, 0, 60, 20);
        // "Buscar (F3): todos  ·  " takes 23 columns before the first chip.
        let first_chip = area.x + 1 + 23;

        assert_eq!(file_click(&state, first_chip, 1, area), Some(FileClick::Chip(0)));
        assert_eq!(file_click(&state, 1, 1, area), None, "eso es el raíl, no el panel");
        assert_eq!(file_click(&state, 30, 2, area), Some(FileClick::Row(0)), "la lista empieza debajo");
        assert_eq!(file_click(&state, 30, 5, area), Some(FileClick::Row(3)));
        assert_eq!(file_click(&state, 30, 19, area), None, "el borde de abajo no es una fila");
    }

    #[tokio::test]
    async fn clicking_far_down_a_long_list_picks_the_row_you_see_not_the_one_underneath() {
        // With the list scrolled, the top row isn't the first in the
        // listing: the click has to count from the visible one.
        let names: Vec<String> = (0..40).map(|n| format!("f{n}.rs")).collect();
        let paths: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut state = state_with_files(&paths);
        state.files_selected = 25;
        let area = state.files_area(100, 20, 24);
        let painted = super::draw::tests::screen(&state, 100, 20);
        let shown = painted.lines().nth(4).expect("la fila").to_string();

        state.handle_files_mouse(click(40, 4), area).await;

        let picked = state.selected_path().unwrap_or_default();
        assert!(shown.contains(&picked), "se marcó {picked} y ahí pone:\n{shown}");
    }

    fn click(column: u16, row: u16) -> crossterm::event::MouseEvent {
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column,
            row,
            modifiers: crossterm::event::KeyModifiers::NONE,
        }
    }

    /// What's written on a screen row after drawing the panel.
    fn painted(state: &ReviewState, width: u16, height: u16, row: u16) -> String {
        let backend = ratatui::backend::TestBackend::new(width, height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| super::draw::draw(f, f.area(), state, 24, false)).unwrap();
        let buf = terminal.backend().buffer();
        (0..width).map(|c| buf[(c, row)].symbol()).collect()
    }

    #[tokio::test]
    async fn question_mark_shows_every_key_in_the_files_pane_until_closed() {
        let mut state = state_with_files(&["uno.rs"]);
        assert!(painted(&state, 120, 20, 0).contains("? atajos"), "the way to them on the edge");
        let key = |code| crossterm::event::Event::Key(KeyCode::Char(code).into());
        state.handle_event(key('?')).await;
        let shown: String = (0..30).map(|row| painted(&state, 120, 30, row)).collect();
        assert!(shown.contains("AI Review") && shown.contains("historial"), "{shown}");
        state.handle_event(key('l')).await;
        assert!(!state.tree, "keys wait while it shows");
        state.handle_event(crossterm::event::Event::Key(KeyCode::Esc.into())).await;
        let shown: String = (0..30).map(|row| painted(&state, 120, 30, row)).collect();
        assert!(shown.contains("uno.rs") && !shown.contains("historial"), "{shown}");
    }

    #[test]
    fn resting_on_a_rail_button_names_it_by_it_and_a_click_hides_it() {
        // The desktop's buttons say what they do on hover; a glyph alone
        // does not.
        let mut state = ReviewState::new("/x/deitu".to_string());
        let moved = |column, row| crossterm::event::MouseEvent { kind: crossterm::event::MouseEventKind::Moved, ..click(column, row) };
        state.hover(moved(2, 2), 24, 30);
        assert!(painted(&state, 100, 30, 4).contains("Abrir repo… (o)"), "under the head's buttons");
        state.hover(moved(14, 2), 24, 30);
        assert!(painted(&state, 100, 30, 4).contains("Historial (h)"));
        state.hover(moved(2, 26), 24, 30);
        assert!(painted(&state, 100, 30, 24).contains("Expandir / colapsar todo (z)"), "over the foot's buttons");
        state.hover(moved(30, 2), 24, 30);
        assert!(!painted(&state, 100, 30, 4).contains("Abrir repo"), "off the buttons, no name");
        state.hover(moved(2, 2), 24, 30);
        state.hover(click(2, 2), 24, 30);
        assert!(!painted(&state, 100, 30, 4).contains("Abrir repo"), "a click hides it");
    }

    #[tokio::test]
    async fn clicking_a_file_row_picks_the_file_that_is_painted_there() {
        // A geometry pointing at another row is worse than not being able to click:
        // a different file gets marked than the one you're pointing at.
        let mut state = state_with_files(&["uno.rs", "dos.rs", "tres.rs", "cuatro.rs"]);
        let area = state.files_area(100, 20, 24);
        let row = 4;
        assert!(painted(&state, 100, 20, row).contains("tres.rs"), "la fila 4 es la de tres.rs");

        state.handle_files_mouse(click(40, row), area).await;

        assert_eq!(state.selected_path().as_deref(), Some("tres.rs"));
        assert!(matches!(state.focus, Focus::Files), "y el panel se queda con el foco");
    }

    #[tokio::test]
    async fn clicking_a_file_opens_its_diff_and_clicking_again_closes_it() {
        // Like the desktop's expander: you click the file and it opens.
        let mut state = state_with_files(&["uno.rs"]);
        let area = state.files_area(100, 20, 24);

        state.handle_files_mouse(click(40, 2), area).await;
        assert!(state.is_expanded("uno.rs"));

        state.handle_files_mouse(click(40, 2), area).await;
        assert!(!state.is_expanded("uno.rs"));
    }

    #[tokio::test]
    async fn clicking_a_chip_switches_to_that_filter() {
        let mut state = state_with_files(&["uno.rs"]);
        let area = state.files_area(100, 20, 24);
        let chip = area.x + 1 + super::rows::chip_ranges(&state)[3].0;

        state.handle_files_mouse(click(chip, 1), area).await;

        assert_eq!(state.file_filter, FileFilter::Deleted);
    }

    #[test]
    fn clicking_an_option_in_the_rail_runs_its_key() {
        // The header announces each option's key; the click sends that same
        // key, so the two paths can't diverge.
        let mut state = ReviewState::new("/repo".to_string());
        state.settings_open = true;
        let header = super::rail_header::header(&state, 22);
        let agent_line = header.iter().position(|l| l.to_string().starts_with("Agente:")).unwrap();

        let key = state.header_key_at(click(3, agent_line as u16 + 1), 24);

        assert_eq!(key, Some(KeyCode::Char('g')));
        assert_eq!(
            state.header_key_at(click(23, agent_line as u16 + 1), 24),
            None,
            "esa columna es el divisor: arrastrarlo no cambia de agente",
        );
    }

    #[tokio::test]
    async fn asking_for_another_project_empties_the_list_before_it_answers() {
        // If the request fails, the list kept the previous project's:
        // the rail said "PRs (1)" for one repository and showed another's
        // PR.
        let mut state = ReviewState::new("/repo".to_string());
        state.prs = vec![serde_json::json!({"number": 10, "title": "de otro proyecto"})];

        state.request_sidebar_tab(SidebarTab::Prs);

        assert!(state.prs.is_empty(), "lo que se ve es siempre de la petición en curso");

        state.apply_fetched(Fetched::Failed("gh no encuentra el repo".into()));

        assert!(state.prs.is_empty(), "y un error no resucita la anterior");
        assert!(state.status.contains("gh no encuentra"));
    }

    #[test]
    fn a_pr_is_read_in_the_file_list_not_in_a_screen_of_its_own() {
        // The desktop doesn't open another screen: it sets the review on the PR's
        // branch and you read it in the same file list, with its expandable diff
        // and its two columns. A raw diff dump isn't that.
        let mut state = ReviewState::new("/repo".to_string());
        state.pr_detail = "# #291 rebranding\n\n## Checks\n- ✗ jenkins (ERROR)".into();
        state.current_pr = Some(291);

        assert_eq!(state.drawer_body(), state.pr_detail, "el PR va al cajón, donde va el informe");
        assert!(state.drawer_title().contains("291"), "y el cajón dice de qué PR es");
    }

    #[test]
    fn running_a_review_takes_the_drawer_back() {
        // There's one drawer: while a review runs it shows the review, which is
        // what you're waiting to see.
        let mut state = ReviewState::new("/repo".to_string());
        state.pr_detail = "lo del PR".into();
        state.output = "lo de la review".into();
        state.running = true;

        assert_eq!(state.drawer_body(), "lo de la review");
    }

    #[test]
    fn the_open_pr_is_a_strip_under_the_files_not_a_panel_of_its_own() {
        // On the desktop the PR goes under the list —title, CI status and
        // the buttons—, not in a separate column covering the files.
        let mut state = state_with_files(&["a.rs"]);
        state.current_pr = Some(291);
        state.pr_summary = "PR #291: rebranding deitu · ✗ CI (2 fallan)".into();

        let text = super::draw::tests::screen(&state, 100, 20);

        assert!(text.contains("PR #291"), "{text}");
        assert!(text.contains("✗ CI"), "y cómo va la CI: {text}");
        assert!(!state.drawer_open, "elegir un PR no abre el cajón encima de nada");

        // And while commenting it stays visible: the box was drawn on top and covered
        // exactly the band of the PR you were writing about.
        state.input_purpose = Some(InputPurpose::PrComment);
        let text = super::draw::tests::screen(&state, 100, 20);

        assert!(text.contains("PR #291"), "el cuadro no la tapa: {text}");
        assert!(text.contains("Comentario en el PR"), "{text}");
    }

    #[test]
    fn a_pr_whose_branch_you_do_not_have_says_to_fetch() {
        // A PR opened after your last fetch has no branch to compare:
        // the list comes out empty and it looks like the PR changes nothing.
        let mut state = ReviewState::new("/repo".to_string());
        state.branches = vec!["main".into(), "origin/main".into()];
        state.prs = vec![serde_json::json!({"number": 9, "title": "recién abierto"})];

        state.branch = Some(state.pr_branch("DEITU-9999-recien-abierta"));

        assert_eq!(state.branch.as_deref(), Some("origin/DEITU-9999-recien-abierta"));
        let strip = state.pr_strip_for_test(9, "");
        assert!(strip.contains("git fetch"), "avisa de qué hacer: {strip}");
    }

    #[test]
    fn the_comment_box_of_an_open_pr_is_there_before_you_press_anything() {
        // On the desktop the box and its buttons are there from the moment
        // you open the PR. Here they only appeared on pressing `a`, so there was
        // no way to know you could comment.
        let mut state = state_with_files(&["a.rs"]);
        state.current_pr = Some(291);
        state.pr_summary = "PR #291: rebranding · ✗ CI (2 fallan)".into();

        let text = super::draw::tests::screen(&state, 100, 20);

        assert!(text.contains("Deja un comentario"), "{text}");
        assert!(text.contains("Aprobar (y)"), "y los botones que lo mandan: {text}");
    }

    #[test]
    fn the_pr_has_the_same_three_buttons_as_the_desktop() {
        // Send comment, Approve and Request changes: on the desktop they're
        // buttons under the box, not a list of keys in a title.
        let state = ReviewState::new("/repo".to_string());

        let labels: Vec<String> = super::rows::pr_buttons()
            .into_iter()
            .map(|(label, key, _)| format!("{label} ({key})"))
            .collect();

        assert_eq!(labels, vec!["Enviar comentario (a)", "Aprobar (y)", "Pedir cambios (n)"]);
        assert_eq!(super::rows::pr_buttons().len(), super::rows::button_ranges().len());
        let _ = state;
    }

    #[test]
    fn clicking_a_button_does_what_its_key_does() {
        // Buttons are measured as drawn, same as the chips: otherwise a
        // click sends the neighbour's action, and one of them is approving a PR.
        let mut state = state_with_files(&["a.rs"]);
        state.current_pr = Some(291);
        let ranges = super::rows::button_ranges();
        let approve = ranges[1].0;

        let key = state.button_key_at(click(approve, 19), 100, 20);

        assert_eq!(key, Some('y'), "el segundo botón es Aprobar");
        assert_eq!(state.button_key_at(click(approve, 5), 100, 20), None, "arriba no hay botones");
    }

    #[test]
    fn the_line_comment_box_opens_under_its_line() {
        // On the desktop the box appears under the line you're commenting on.
        // At the very bottom you can't see which one you're writing about, which is
        // exactly what you need in front of you while writing.
        let mut state = state_with_files(&["a.rs"]);
        state.current_pr = Some(291);
        state.expanded.insert("a.rs".into(), "@@ -1,0 +43,1 @@\n+  const x = 1;".into());
        state.files_selected = 2;
        state.input_purpose = Some(InputPurpose::InlineComment(43));
        state.input = "esto sobra".into();

        let text = super::draw::tests::screen(&state, 90, 16);
        let lines: Vec<&str> = text.lines().collect();
        let line_row = lines.iter().position(|l| l.contains("const x = 1;")).expect("la línea");

        assert!(lines[line_row + 1].contains("línea 43"), "{text}");
        assert!(!text.contains("Comentario en la línea (Enter"), "y no por duplicado abajo: {text}");
        assert!(lines[line_row + 2].contains("esto sobra"), "y lo que llevas escrito: {text}");
    }

    #[test]
    fn a_commentable_line_says_so_while_you_are_on_it() {
        // The desktop shows a `+` on hover. With nothing, there's no
        // way to know that line accepts a comment.
        let mut state = state_with_files(&["a.rs"]);
        state.current_pr = Some(291);
        state.expanded.insert("a.rs".into(), "@@ -1,0 +43,1 @@\n+  const x = 1;".into());
        state.files_selected = 2;

        let text = super::draw::tests::screen(&state, 90, 16);
        let marked = text.lines().find(|l| l.contains("const x = 1;")).expect("la línea");

        assert!(marked.contains('+'), "el signo de comentar: {marked}");
    }

    fn drag(column: u16, row: u16) -> crossterm::event::MouseEvent {
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
            column,
            row,
            modifiers: crossterm::event::KeyModifiers::NONE,
        }
    }

    fn state_with_diff() -> ReviewState {
        let mut state = state_with_files(&["a.rs"]);
        state.current_pr = Some(291);
        state.expanded.insert(
            "a.rs".into(),
            "@@ -1,0 +43,3 @@\n+  uno\n+  dos\n+  tres".into(),
        );
        state
    }

    #[tokio::test]
    async fn dragging_over_the_diff_selects_a_range_of_lines() {
        // Like on GitHub: you drag over the lines you want and comment
        // on all of them. A single line isn't always what needs pointing out.
        let mut state = state_with_diff();
        let area = state.files_area(100, 20, 24);

        state.handle_files_mouse(click(40, 4), area).await; // line 43
        state.handle_files_mouse(drag(40, 6), area).await; // through 45

        assert_eq!(state.comment_range(), Some((43, 45)));
    }

    #[tokio::test]
    async fn dragging_upwards_still_gives_the_range_in_order() {
        // GitHub wants start_line < line: reversed, it rejects it.
        let mut state = state_with_diff();
        let area = state.files_area(100, 20, 24);

        state.handle_files_mouse(click(40, 6), area).await;
        state.handle_files_mouse(drag(40, 4), area).await;

        assert_eq!(state.comment_range(), Some((43, 45)));
    }

    #[tokio::test]
    async fn a_click_on_a_single_line_is_not_a_range() {
        let mut state = state_with_diff();
        let area = state.files_area(100, 20, 24);

        state.handle_files_mouse(click(40, 4), area).await;

        assert_eq!(state.comment_range(), None, "una sola línea se comenta como siempre");
        assert_eq!(state.selected_diff_line(), Some(43));
    }

    #[tokio::test]
    async fn the_selected_block_is_marked_down_the_margin() {
        // Without seeing it, you can't tell how far what you're commenting on reaches.
        let mut state = state_with_diff();
        let area = state.files_area(100, 20, 24);
        state.handle_files_mouse(click(40, 4), area).await;
        state.handle_files_mouse(drag(40, 6), area).await;

        let text = super::draw::tests::screen(&state, 90, 16);
        let marked = text.lines().filter(|l| l.contains('┃')).count();

        assert_eq!(marked, 3, "las tres líneas del bloque: {text}");
    }

    fn release(column: u16, row: u16) -> crossterm::event::MouseEvent {
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
            column,
            row,
            modifiers: crossterm::event::KeyModifiers::NONE,
        }
    }

    #[tokio::test]
    async fn letting_go_of_a_selection_opens_the_comment() {
        // On GitHub you release and the box opens: selecting and then hunting for
        // the key that opens it isn't selecting to comment.
        let mut state = state_with_diff();
        let area = state.files_area(100, 20, 24);
        state.handle_files_mouse(click(40, 4), area).await;
        state.handle_files_mouse(drag(40, 6), area).await;

        state.handle_files_mouse(release(40, 6), area).await;

        assert!(matches!(state.input_purpose, Some(InputPurpose::InlineComment(45))));
    }

    #[tokio::test]
    async fn clicking_the_plus_comments_that_single_line() {
        // The margin `+` is GitHub's button: clicking it opens the box for
        // that line without dragging anything.
        let mut state = state_with_diff();
        let area = state.files_area(100, 20, 24);

        state.handle_files_mouse(click(area.x + 1, 4), area).await;

        assert!(matches!(state.input_purpose, Some(InputPurpose::InlineComment(43))), "un solo clic");
    }

    #[tokio::test]
    async fn letting_go_without_having_selected_anything_opens_nothing() {
        // A lone click in the diff is moving, not commenting.
        let mut state = state_with_diff();
        let area = state.files_area(100, 20, 24);
        state.handle_files_mouse(click(40, 4), area).await;

        state.handle_files_mouse(release(40, 4), area).await;

        assert!(state.input_purpose.is_none());
    }

    #[tokio::test]
    async fn selecting_with_the_mouse_works_through_the_real_event_path() {
        // The tests called the panel by hand; the app goes in through
        // ReviewMouse, which first checks the wheel, the drawer and the rail. If any of them
        // eats the event, dragging selects nothing.
        let mut state = state_with_diff();
        let mut width = 24u16;
        let mut restored = 24u16;
        let mut rail_drag = false;
        let mut drawer_drag = false;

        macro_rules! send {
            ($event:expr) => {
                super::ReviewMouse {
                    width: &mut width,
                    restored: &mut restored,
                    dragging_rail: &mut rail_drag,
                    dragging_drawer: &mut drawer_drag,
                    total: 100,
                    height: 20,
                }
                .handle(&mut state, $event)
                .await
            };
        }

        send!(click(40, 4));
        send!(drag(40, 6));
        assert_eq!(state.comment_range(), Some((43, 45)), "el arrastre selecciona");

        send!(release(40, 6));
        assert!(matches!(state.input_purpose, Some(InputPurpose::InlineComment(45))), "y soltar comenta");
    }

    #[tokio::test]
    async fn a_fast_drag_of_the_rail_s_edge_keeps_resizing_over_the_files() {
        // Dragged slowly, the edge stays under the pointer. Fast, the pointer
        // is already over the files when the move arrives, and the files took
        // it as a code selection: the rail stopped growing.
        let mut state = state_with_diff();
        let mut width = 24u16;
        let mut restored = 24u16;
        let mut rail_drag = false;
        let mut drawer_drag = false;
        macro_rules! send {
            ($event:expr) => {
                super::ReviewMouse {
                    width: &mut width,
                    restored: &mut restored,
                    dragging_rail: &mut rail_drag,
                    dragging_drawer: &mut drawer_drag,
                    total: 100,
                    height: 20,
                }
                .handle(&mut state, $event)
                .await
            };
        }

        send!(click(23, 4)); // the rail's edge
        send!(drag(50, 6)); // one jump, landing on the diff
        send!(release(50, 6));

        assert!(width > 40, "the rail followed the pointer: {width}");
        assert_eq!(state.comment_range(), None, "and no code got selected on the way");
        assert!(state.input_purpose.is_none(), "nor a comment opened on release");
    }

    #[test]
    fn a_closed_drawer_does_not_take_the_wheel_that_belongs_to_the_files() {
        // The closed drawer isn't on screen: the wheel over the right of the
        // panel belongs to the file list.
        let mut state = state_with_files(&["a.rs", "b.rs", "c.rs", "d.rs"]);
        state.drawer_width = 30;
        state.drawer_open = false;

        state.scroll_wheel(90, 20, 100, 3);

        assert_eq!(state.scroll, 0, "el informe no se mueve");
        assert_eq!(state.files_selected, 3, "la lista sí");
    }

    #[tokio::test]
    async fn the_plus_and_the_buttons_also_work_through_the_real_event_path() {
        // Same as the selection: tested by hand they worked, and through the
        // app's path the closed drawer ate them.
        let mut state = state_with_diff();
        let mut width = 24u16;
        let mut restored = 24u16;
        let mut rail_drag = false;
        let mut drawer_drag = false;
        macro_rules! send {
            ($event:expr) => {
                super::ReviewMouse {
                    width: &mut width,
                    restored: &mut restored,
                    dragging_rail: &mut rail_drag,
                    dragging_drawer: &mut drawer_drag,
                    total: 100,
                    height: 20,
                }
                .handle(&mut state, $event)
                .await
            };
        }

        send!(click(25, 4)); // the `+` on line 43
        assert!(matches!(state.input_purpose, Some(InputPurpose::InlineComment(43))), "el +");

        state.input_purpose = None;
        let approve = super::rows::button_ranges()[1].0;
        send!(click(approve, 19)); // the Approve button, on the last row

        assert!(matches!(state.input_purpose, Some(InputPurpose::PrReview("APPROVE"))), "el botón");
    }

    #[test]
    fn painting_a_frame_does_not_reparse_the_diffs_once_per_line() {
        // Each row asked for the selected range, and each question
        // rebuilt every row: with five diffs open, a frame
        // took six hundred milliseconds and dragging was impossible.
        let mut state = ReviewState::new("/repo".to_string());
        state.files = (0..66)
            .map(|n| serde_json::json!({"status": "M", "path": format!("src/file{n}.tsx"), "added": 3, "deleted": 1}))
            .collect();
        state.current_pr = Some(291);
        // Lines like those of a real diff, not `const x = 1;`: the cost of
        // highlighting depends on what's in the line.
        let sample = [
            "+pub async fn git_current_branch(path: String) -> Result<String, String> {",
            "+    tauri::async_runtime::spawn_blocking(move || current_branch(&path))",
            "+        .map_err(|e| format!(\"no se pudo: {e}\"))? // y aquí un comentario",
            "-    let previous: HashMap<String, Vec<u64>> = HashMap::new();",
            " impl<'a> Iterator for Rows<'a> where T: Clone + Send + 'static {",
        ];
        let mut diff_lines = vec!["@@ -1,400 +1,400 @@".to_string()];
        for n in 0..400 {
            diff_lines.push(sample[n % sample.len()].to_string());
        }
        let diff = diff_lines.join("\n");
        for n in 0..5 {
            state.expanded.insert(format!("src/file{n}.tsx"), diff.clone());
        }
        state.files_selected = 40;
        state.drag_anchor = Some(10);

        let start = std::time::Instant::now();
        for _ in 0..10 {
            let _ = super::draw::tests::screen(&state, 120, 40);
        }

        // Loose on purpose: what's watched is the order of magnitude, not
        // one particular machine's milliseconds.
        let spent = start.elapsed();
        println!("diez frames: {spent:?}");
        assert!(spent.as_millis() < 1000, "diez frames tardaron {spent:?}");
    }

    #[tokio::test]
    async fn choosing_a_branch_asks_for_its_files_without_blocking_the_panel() {
        // The list and the marks were fetched one after the other, awaited in the
        // event loop: until the daemon answered, the panel neither
        // redrew nor responded to a key.
        let mut state = ReviewState::new("/repo".to_string());
        state.branch = Some("origin/una-rama".into());
        state.expanded.insert("a.rs".into(), "@@ -1 +1 @@\n+uno".into());

        state.request_files();

        assert!(state.loading, "la petición queda en marcha, no esperada");
        assert!(state.expanded.is_empty(), "y los diffs de la comparación anterior se cierran");
    }

    fn comment(id: u64, path: &str, line: u64, who: &str, body: &str) -> Value {
        serde_json::json!({
            "id": id, "path": path, "line": line, "body": body,
            "user": {"login": who},
        })
    }

    #[test]
    fn a_comment_is_read_under_the_line_it_is_about() {
        // They were listed as loose text in the drawer, without seeing which line they belong to:
        // reviewing someone else's PR is reading what's already been said about each spot.
        let mut state = state_with_diff();
        state.inline_comments = vec![comment(1, "a.rs", 44, "R0MANDEV", "esto sobra")];

        let text = super::draw::tests::screen(&state, 100, 20);
        let lines: Vec<&str> = text.lines().collect();
        let at = lines.iter().position(|l| l.contains("+  dos")).expect("la línea 44");

        assert!(lines[at + 1].contains("R0MANDEV"), "{text}");
        assert!(lines[at + 1].contains("esto sobra"), "{text}");
    }

    #[test]
    fn a_comment_of_another_file_does_not_leak_into_this_one() {
        let mut state = state_with_diff();
        state.inline_comments = vec![comment(1, "otro.rs", 44, "R0MANDEV", "de otro fichero")];

        let text = super::draw::tests::screen(&state, 100, 20);

        assert!(!text.contains("de otro fichero"), "{text}");
    }

    #[test]
    fn the_marked_comment_is_the_one_that_gets_answered() {
        // With several on the same line, you need to know which one you're replying to.
        let mut state = state_with_diff();
        state.inline_comments = vec![
            comment(7, "a.rs", 43, "uno", "primero"),
            comment(9, "a.rs", 43, "dos", "segundo"),
        ];
        // Row 2 is line 43, and its comments below in order.
        state.files_selected = 3;
        assert_eq!(state.selected_comment(), Some(7));

        state.files_selected = 4;
        assert_eq!(state.selected_comment(), Some(9));
    }

    #[tokio::test]
    async fn enter_on_a_comment_answers_it_instead_of_folding_the_file() {
        // Enter expands files; over a comment it has to reply to it,
        // which is what you do with someone else's comment.
        let mut state = state_with_diff();
        state.focus = Focus::Files;
        state.inline_comments = vec![comment(7, "a.rs", 43, "R0MANDEV", "esto sobra")];
        state.files_selected = 3;

        state.handle_event(press(KeyCode::Enter)).await;

        assert!(matches!(state.input_purpose, Some(InputPurpose::CommentReply(7))));
        let text = super::draw::tests::screen(&state, 100, 20);
        assert!(text.contains("Responder al comentario"), "y su cuadro lo dice: {text}");
    }

    #[tokio::test]
    async fn opening_a_pr_does_not_wait_for_github_before_painting() {
        // The PR stuff is three network calls; in series and awaited in the
        // loop it was six seconds without redrawing or responding, and without seeing
        // the files that had already arrived.
        let mut state = ReviewState::new("/repo".to_string());
        state.prs = vec![serde_json::json!({"number": 291, "title": "rebranding"})];

        state.request_pr_detail(291);

        assert!(state.loading, "queda pedido, no esperado");
        assert!(state.pr_detail.is_empty(), "y el panel no se bloquea a la espera");
    }

    #[test]
    fn a_comment_says_when_it_was_written() {
        // A comment from a month ago doesn't weigh the same as this
        // morning's, and on the desktop the date goes next to the name.
        let mut state = state_with_diff();
        let mut c = comment(7, "a.rs", 43, "R0MADEV", "jelllo");
        c["created_at"] = serde_json::json!("2026-08-02T10:15:00Z");
        state.inline_comments = vec![c];

        let text = super::draw::tests::screen(&state, 100, 20);

        assert!(text.contains("02/08 10:15"), "{text}");
    }

    #[test]
    fn over_a_comment_the_footer_offers_its_actions() {
        // On the desktop they're buttons next to the comment; here, the
        // keys that work over it.
        let mut state = state_with_diff();
        state.inline_comments = vec![comment(7, "a.rs", 43, "R0MADEV", "jelllo")];
        state.files_selected = 3;

        let text = super::draw::tests::screen(&state, 120, 20);

        assert!(text.contains("Enter responder"), "{text}");
        assert!(text.contains("e editar"), "{text}");
        assert!(text.contains("d borrar"), "{text}");
    }

    #[test]
    fn what_happened_to_a_comment_is_said_where_the_pr_is() {
        // The result of replying, editing or deleting was stored and not
        // drawn anywhere: sending and seeing nothing means not knowing whether it
        // went out, and that's how a 404 went weeks without anyone noticing.
        let mut state = state_with_files(&["a.rs"]);
        state.current_pr = Some(291);
        state.pr_summary = "PR #291: rebranding · ✗ CI".into();
        state.pr_status = "no se pudo responder: gh: Not Found (HTTP 404)".into();

        let text = super::draw::tests::screen(&state, 110, 20);

        assert!(text.contains("no se pudo responder"), "{text}");
    }

    #[test]
    fn the_code_in_a_diff_is_coloured_by_what_it_says() {
        // Green and red say what happened to the line; the highlighting, what it
        // says. That's how it reads on the desktop and here it was all one color.
        let mut state = state_with_files(&["src/git.rs"]);
        state.expanded.insert(
            "src/git.rs".into(),
            "@@ -1,0 +307,1 @@\n+pub async fn git_current_branch(path: String) {".into(),
        );

        let backend = ratatui::backend::TestBackend::new(100, 12);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| super::draw::draw(f, f.area(), &state, 24, false)).unwrap();
        let buf = terminal.backend().buffer();
        let row = (0..12)
            .find(|r| (0..100).any(|c| buf[(c, *r)].symbol() == "p" && buf[(c + 1, *r)].symbol() == "u"))
            .expect("la línea del diff");
        let colours: std::collections::HashSet<_> = (0..100).map(|c| buf[(c, row)].fg).collect();

        assert!(colours.len() > 2, "más de un color en la línea: {colours:?}");
    }

    #[test]
    fn the_marked_row_rides_in_the_middle_of_the_list() {
        // Reading a diff, what matters is what's around the marked
        // line: stuck to the bottom edge you only see what came before.
        let state = state_with_files(&["a.rs"]);

        // Height ten: the marked one stays at mid-height.
        assert_eq!(state.scroll_offset(20, 10, 40), 15);
        assert_eq!(state.scroll_offset(25, 10, 40), 20);
    }

    #[test]
    fn at_the_ends_it_goes_as_far_as_there_is_something_to_read() {
        // At the start and end there's nothing to centre it with, and leaving half
        // the screen blank to centre it would be worse.
        let state = state_with_files(&["a.rs"]);

        assert_eq!(state.scroll_offset(2, 10, 40), 0, "arriba del todo");
        assert_eq!(state.scroll_offset(39, 10, 40), 30, "y abajo, hasta la última");
    }

    #[test]
    fn a_list_that_fits_never_scrolls() {
        let state = state_with_files(&["a.rs"]);

        assert_eq!(state.scroll_offset(4, 40, 6), 0);
    }

    #[test]
    fn the_diff_of_a_file_is_parsed_once_and_reused() {
        // Building the rows splits every open diff, and the drawing asks for them
        // every frame: the same lines were split sixty times per
        // second to change nothing.
        let mut state = state_with_files(&["a.rs"]);
        state.expanded.insert("a.rs".into(), "@@ -1,0 +1,2 @@\n+uno\n+dos".into());

        let first = state.pane_rows().len();
        let parsed = state.diffs_parsed();
        let second = state.pane_rows().len();

        assert_eq!(first, second);
        assert_eq!(state.diffs_parsed(), parsed, "la segunda vez sale de lo ya partido");
    }

    #[test]
    fn changing_what_is_shown_parses_again() {
        // The cache expires with what built it: when searching in the diff and when
        // expanding another file.
        let mut state = state_with_files(&["a.rs", "b.rs"]);
        state.expanded.insert("a.rs".into(), "@@ -1,0 +1,2 @@\n+uno\n+dos".into());
        let _ = state.pane_rows();
        let parsed = state.diffs_parsed();

        state.file_search = "a".into();
        let _ = state.pane_rows();
        assert!(state.diffs_parsed() > parsed, "la búsqueda cambia lo que se ve");

        let parsed = state.diffs_parsed();
        state.expanded.insert("b.rs".into(), "@@ -1,0 +1,1 @@\n+tres".into());
        let _ = state.pane_rows();

        assert!(state.diffs_parsed() > parsed, "lo desplegado también");
    }

    #[tokio::test]
    async fn opening_them_all_stops_at_a_sensible_number() {
        // Each file is a request to the daemon: with sixteen hundred, `z`
        // sat for twenty seconds requesting diffs that don't fit on screen
        // and won't be read in one sitting.
        let names: Vec<String> = (0..300).map(|n| format!("f{n}.rs")).collect();
        let paths: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut state = state_with_files(&paths);
        state.focus = Focus::Files;

        state.handle_event(press(KeyCode::Char('z'))).await;

        assert_eq!(state.expanded.len(), 100, "los cien primeros");
        assert!(state.status.contains("100 de 300"), "y lo dice: {}", state.status);
    }

    #[tokio::test]
    async fn scrolling_after_a_click_does_not_start_selecting_lines() {
        // The drag anchor stayed set from the previous click, so
        // scrolling kept marking everything in between as
        // if you were picking lines to comment on. Reviewing code isn't
        // selecting as you go.
        let mut state = state_with_diff();
        let area = state.files_area(100, 20, 24);
        state.handle_files_mouse(click(40, 4), area).await;

        state.scroll_wheel(40, 20, 100, 2);

        assert_eq!(state.comment_range(), None, "desplazarse no selecciona");
    }

    #[tokio::test]
    async fn moving_with_the_keyboard_does_not_select_either() {
        let mut state = state_with_diff();
        state.focus = Focus::Files;
        let area = state.files_area(100, 20, 24);
        state.handle_files_mouse(click(40, 4), area).await;

        state.handle_event(press(KeyCode::Down)).await;

        assert_eq!(state.comment_range(), None);
    }

    #[tokio::test]
    async fn but_dragging_still_selects() {
        let mut state = state_with_diff();
        let area = state.files_area(100, 20, 24);

        state.handle_files_mouse(click(40, 4), area).await;
        state.handle_files_mouse(drag(40, 6), area).await;

        assert_eq!(state.comment_range(), Some((43, 45)), "arrastrar sí");
    }

    #[test]
    fn counting_the_rows_does_not_build_them() {
        // Moving the cursor only needs to know how many rows there are, and building them
        // copies every line of every open diff: with a trackpad gesture that's
        // thirty copies of everything to go down fifteen rows.
        let mut state = state_with_files(&["a.rs", "b.rs"]);
        state.expanded.insert("a.rs".into(), "@@ -1,0 +1,3 @@\n+uno\n+dos\n+tres".into());
        state.inline_comments = vec![comment(7, "a.rs", 2, "R0MADEV", "algo")];

        assert_eq!(state.pane_rows_len(), state.pane_rows().len());
    }

    fn state_with_two_open() -> ReviewState {
        let mut state = state_with_files(&["a.rs", "b.rs", "c.rs"]);
        state.current_pr = Some(1);
        state.expanded.insert("a.rs".into(), "@@ -1,0 +1,4 @@\n+uno\n+dos\n+tres\n+cuatro".into());
        state.expanded.insert("c.rs".into(), "@@ -1,0 +10,2 @@\n+diez\n+once".into());
        state.inline_comments = vec![comment(7, "a.rs", 2, "R0MADEV", "algo")];
        state
    }

    #[test]
    fn a_window_of_rows_is_the_same_as_cutting_the_whole_list() {
        // The drawing builds only what fits on screen: if the window doesn't
        // match the whole list, one row is drawn and another is marked.
        let state = state_with_two_open();
        let all = state.pane_rows();

        for first in 0..all.len() {
            let window = state.pane_rows_window(first, 3);
            let expected = &all[first..(first + 3).min(all.len())];
            assert_eq!(window.len(), expected.len(), "en la fila {first}");
            for (a, b) in window.iter().zip(expected) {
                assert_eq!(row_label(a), row_label(b), "en la fila {first}");
            }
        }
    }

    /// What a row looks like, to compare two lists without requiring them to be equal.
    fn row_label(row: &super::visible::PaneRow<'_>) -> String {
        use super::visible::PaneRow;
        match row {
            PaneRow::File(f) => format!("file:{}", f.get("path").and_then(Value::as_str).unwrap_or("")),
            PaneRow::Diff { path, row } => format!("diff:{path}:{}", row.text),
            PaneRow::Split { path, row } => {
                format!("split:{path}:{:?}", row.right.as_ref().map(|r| r.text.clone()))
            }
            PaneRow::Comment(c) => format!("comment:{}", c.get("id").and_then(Value::as_u64).unwrap_or(0)),
            PaneRow::Dir(dir) => format!("dir:{dir}"),
        }
    }

    #[test]
    fn the_window_also_matches_in_two_columns() {
        let mut state = state_with_two_open();
        state.split = true;
        let all = state.pane_rows();

        let window = state.pane_rows_window(1, all.len());

        assert_eq!(window.len(), all.len() - 1);
        assert_eq!(row_label(&window[0]), row_label(&all[1]));
    }

    #[test]
    fn the_row_count_follows_the_filter_and_the_comments() {
        // The total is cached to avoid walking the lines every frame, so
        // it has to expire with everything that changes it: the status
        // filter, the two columns and incoming comments.
        let mut state = state_with_files(&["a.rs"]);
        state.files = vec![
            serde_json::json!({"status": "A", "path": "nuevo.rs"}),
            serde_json::json!({"status": "M", "path": "viejo.rs"}),
        ];
        assert_eq!(state.pane_rows_len(), 2);

        state.file_filter = FileFilter::Added;
        assert_eq!(state.pane_rows_len(), 1, "el filtro cambia el total");

        state.file_filter = FileFilter::All;
        state.expanded.insert("nuevo.rs".into(), "@@ -1,0 +1,2 @@\n+uno\n+dos".into());
        assert_eq!(state.pane_rows_len(), 5, "y el diff desplegado");

        state.inline_comments = vec![comment(7, "nuevo.rs", 1, "x", "y")];
        assert_eq!(state.pane_rows_len(), 6, "y un comentario que llega");
    }

    #[test]
    fn counting_comments_does_not_walk_every_line_for_each_one() {
        // Each line was asked whether it had comments: with twenty-eight
        // thousand lines and seven comments that was two hundred thousand comparisons
        // to count a few rows, and a trackpad gesture took a quarter of a
        // second.
        let mut state = state_with_files(&["a.rs", "b.rs"]);
        let mut long_lines = vec!["@@ -1,4000 +1,4000 @@".to_string()];
        for n in 0..4000 {
            long_lines.push(format!("+  linea {n}"));
        }
        let long = long_lines.join("\n");
        state.expanded.insert("a.rs".into(), long.clone());
        state.expanded.insert("b.rs".into(), long);
        state.inline_comments = (0..7).map(|n| comment(n, "a.rs", n + 1, "x", "y")).collect();

        let start = std::time::Instant::now();
        for _ in 0..50 {
            state.parsed.borrow_mut().len = None;
            let _ = state.pane_rows_len();
        }

        assert!(start.elapsed().as_millis() < 500, "cincuenta recuentos: {:?}", start.elapsed());
    }

    #[test]
    fn an_added_line_is_tinted_not_painted_over() {
        // The desktop puts that green at eight percent and the code reads on
        // top with its colors; solid, it swallows the highlighting and the whole
        // line turns green.
        let mut state = state_with_files(&["src/panel.ts"]);
        state.expanded.insert(
            "src/panel.ts".into(),
            "@@ -1,0 +23,1 @@\n+const toolbar = document.createElement('div')".into(),
        );

        let backend = ratatui::backend::TestBackend::new(92, 8);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| super::draw::draw(f, f.area(), &state, 20, false)).unwrap();
        let buf = terminal.backend().buffer();
        let row = (0..8)
            .find(|r| crate::tui::test_screen::row(buf, *r, 20..92).contains("toolbar"))
            .expect("la línea añadida");

        let tint = (20..92)
            .find(|c| buf[(*c, row)].bg != ratatui::style::Color::Reset)
            .map(|c| buf[(c, row)].bg)
            .expect("el tinte de añadido");
        let ratatui::style::Color::Rgb(r, g, b) = tint else { panic!("un tinte, no un color de paleta") };
        assert!(u32::from(r) + u32::from(g) + u32::from(b) < 120, "el fondo tiene que ser tenue: {tint:?}");

        let letters: std::collections::BTreeSet<String> =
            (20..92).map(|c| format!("{:?}", buf[(c, row)].fg)).collect();
        assert!(letters.len() >= 3, "y el código encima con sus colores: {letters:?}");

        // The added green, only on the sign: with green text too,
        // a new file —where every line is added— reads in a single
        // color top to bottom.
        let green = ratatui::style::Color::Rgb(158, 206, 106);
        let mut painted: Vec<u16> = Vec::new();
        let mut signs: Vec<u16> = Vec::new();
        for c in 20..92 {
            if buf[(c, row)].fg != green {
                continue;
            }
            painted.push(c);
            if buf[(c, row)].symbol() == "+" {
                signs.push(c);
            }
        }
        assert_eq!(painted, signs, "sólo el + va en verde");
    }

    #[tokio::test]
    async fn a_long_drag_selects_every_line_it_crosses() {
        // Between one event and the next the app redraws, and the redraw
        // centred the marked row: the list moved under the mouse while
        // you dragged, so the block came out cut or not at all.
        let mut state = state_with_files(&["a.rs"]);
        // Quite a few more than fit: that's when the view moves.
        let lines: Vec<String> = (0..200).map(|n| format!("+  linea {n}")).collect();
        state.expanded.insert("a.rs".into(), format!("@@ -1,0 +1,200 @@\n{}", lines.join("\n")));
        state.current_pr = Some(1);
        state.files_selected = 100;
        let area = state.files_area(100, 30, 24);
        let _ = super::draw::tests::screen(&state, 100, 30);

        // Press on a line and drag ten rows down, redrawing
        // in between as the app does.
        state.handle_files_mouse(click(40, 4), area).await;
        let from = state.selected_diff_line().expect("la línea de partida");
        for row in 5..=14 {
            let _ = super::draw::tests::screen(&state, 100, 30);
            state.handle_files_mouse(drag(40, row), area).await;
        }

        assert_eq!(state.comment_range(), Some((from, from + 10)), "las once líneas del gesto");

        // And they show as marked: the status said "comentando las líneas X-Y" and
        // nothing was highlighted on screen.
        let text = super::draw::tests::screen(&state, 100, 30);
        let marked = text.lines().filter(|l| l.contains('┃')).count();
        assert_eq!(marked, 11, "las mismas once, marcadas:\n{text}");
    }

    #[tokio::test]
    async fn opening_another_file_drops_a_selection_from_the_one_before() {
        // Expanding moves every row, so the marked block is no
        // longer the one it was: a selection from another file was
        // left, with its line numbers, over the one you just opened.
        let mut state = state_with_diff();
        state.focus = Focus::Files;
        let area = state.files_area(100, 20, 24);
        state.handle_files_mouse(click(40, 4), area).await;
        state.handle_files_mouse(drag(40, 6), area).await;
        assert!(state.comment_range().is_some());

        state.toggle_file("b.rs".to_string());

        assert_eq!(state.comment_range(), None, "abrir otro fichero retira la selección");
    }

    #[test]
    fn only_a_failure_is_painted_as_a_failure() {
        // "comentando las líneas 12-20" came out red, as if something had
        // gone wrong: red is for what fails.
        use super::draw::status_is_failure;

        assert!(status_is_failure("no se pudo comentar: gh: Not Found"));
        assert!(status_is_failure("error: algo"));
        assert!(!status_is_failure("comentando las líneas 12-20"));
        assert!(!status_is_failure("comentario puesto en la línea 12"));
    }

    /// As on the desktop, Review opens on the reviews of every project.
    #[tokio::test]
    async fn entering_review_opens_on_the_reviews_list() {
        let mut state = ReviewState::new("/repo".to_string());
        state.enter();
        assert!(matches!(state.sidebar_tab, SidebarTab::Reviews));
    }

    /// "Delete the report" asks first, and leaves the conversation.
    #[tokio::test]
    async fn the_report_is_deleted_only_once_confirmed() {
        let mut state = state_with_files(&["a.rs"]);
        state.run_id = Some("r7".into());
        state.output = "# Informe".into();
        state.handle_browse_key(KeyCode::Char('D')).await;
        assert_eq!(state.pending_forget.as_deref(), Some("r7"));
        state.handle_event(press(KeyCode::Char('n'))).await;
        assert_eq!(state.pending_forget, None);
        assert_eq!(state.output, "# Informe", "kept when not confirmed");

        state.handle_browse_key(KeyCode::Char('D')).await;
        state.handle_event(press(KeyCode::Char('y'))).await;
        assert!(state.output.is_empty(), "gone once confirmed");
        assert_eq!(state.pending_forget, None);
    }

    #[tokio::test]
    async fn shift_s_shows_and_hides_the_agent_settings() {
        let mut state = state_with_files(&["a.rs"]);
        state.handle_browse_key(KeyCode::Char('S')).await;
        assert!(state.settings_open);
        state.handle_browse_key(KeyCode::Char('S')).await;
        assert!(!state.settings_open);
    }

    #[tokio::test]
    async fn coming_back_from_the_terminals_finds_the_panel_as_you_left_it() {
        // Entering refilled the panel, and it was entered on every Tab: going to look at a
        // terminal and coming back closed the open diffs, sent the rail back to
        // Ramas and lost your place. You had to find the PR again.
        let mut state = state_with_files(&["a.rs"]);
        state.enter();
        state.sidebar_tab = SidebarTab::Prs;
        state.prs = vec![serde_json::json!({"number": 10, "title": "algo"})];
        state.expanded.insert("a.rs".into(), "@@ -1,0 +1,1 @@\n+uno".into());
        state.files_selected = 2;

        state.enter();

        assert!(state.expanded.contains_key("a.rs"), "los diffs abiertos siguen abiertos");
        assert!(matches!(state.sidebar_tab, SidebarTab::Prs), "y la pestaña donde estabas");
        assert_eq!(state.prs.len(), 1, "con su lista");
        assert_eq!(state.files_selected, 2, "y por donde ibas");
    }

    #[test]
    fn what_went_wrong_survives_the_refresh_that_comes_after() {
        // Approving or requesting changes refreshes the PR when done, and when the
        // response arrived the status was cleared: the error appeared and vanished
        // a second later, so it looked like the key did nothing.
        let mut state = ReviewState::new("/repo".to_string());
        state.current_pr = Some(10);
        state.pr_status = "error: no se pudo aprobar".into();

        state.apply_fetched(Fetched::PrDetail {
            pr: 10,
            checks: String::new(),
            ci: String::new(),
            inline: String::new(),
            comments: String::new(),
            raw: Vec::new(),
            threads: Value::Null,
        });

        assert_eq!(state.pr_status, "error: no se pudo aprobar", "sigue dicho");
    }

    #[test]
    fn opening_a_different_pr_starts_with_a_clean_slate() {
        let mut state = ReviewState::new("/repo".to_string());
        state.current_pr = Some(10);
        state.pr_status = "comentario puesto en la línea 3".into();

        state.apply_fetched(Fetched::PrDetail {
            pr: 11,
            checks: String::new(),
            ci: String::new(),
            inline: String::new(),
            comments: String::new(),
            raw: Vec::new(),
            threads: Value::Null,
        });

        assert!(state.pr_status.is_empty(), "lo del PR anterior no se queda");
    }

    #[test]
    fn a_thread_that_github_has_resolved_shows_as_resolved() {
        // The mark is GitHub's and the whole team sees it, not a note each
        // client keeps on its own.
        let mut state = state_with_diff();
        state.inline_comments = vec![comment(7, "a.rs", 43, "R0MADEV", "esto sobra")];
        state.threads = serde_json::json!([
            {"id": "PRRT_uno", "isResolved": true, "comments": {"nodes": [{"databaseId": 7}]}},
        ]);

        assert!(state.is_resolved(7));

        state.threads = serde_json::json!([
            {"id": "PRRT_uno", "isResolved": false, "comments": {"nodes": [{"databaseId": 7}]}},
        ]);

        assert!(!state.is_resolved(7), "y reabierto vuelve a estar abierto");
    }

    #[tokio::test]
    async fn space_over_a_comment_resolves_its_thread_in_github() {
        // It used to be recorded in Bento's store; now it goes to GitHub.
        let mut state = state_with_diff();
        state.focus = Focus::Files;
        state.inline_comments = vec![comment(7, "a.rs", 43, "R0MADEV", "esto sobra")];
        state.threads = serde_json::json!([
            {"id": "PRRT_uno", "isResolved": false, "comments": {"nodes": [{"databaseId": 7}]}},
        ]);
        state.files_selected = 3;

        state.handle_event(press(KeyCode::Char(' '))).await;

        assert!(
            state.pr_status.contains("resolviendo") || state.pr_status.contains("no se pudo"),
            "lo dice mientras va: {}",
            state.pr_status,
        );
    }

    #[tokio::test]
    async fn dot_jumps_to_the_next_comment_and_comma_to_the_previous() {
        // In a sixty-file PR, finding comments by going down
        // line by line isn't finding them. The desktop has its arrows.
        let mut state = state_with_files(&["a.rs"]);
        state.focus = Focus::Files;
        state.current_pr = Some(1);
        let lines = (1..=40).map(|n| format!("+linea {n}")).collect::<Vec<_>>().join("\n");
        state.expanded.insert("a.rs".into(), format!("@@ -1,0 +1,40 @@\n{lines}"));
        state.inline_comments = vec![
            comment(7, "a.rs", 3, "x", "primero"),
            comment(9, "a.rs", 30, "x", "segundo"),
        ];

        state.handle_event(press(KeyCode::Char('.'))).await;
        assert_eq!(state.selected_comment(), Some(7), "al primero");

        state.handle_event(press(KeyCode::Char('.'))).await;
        assert_eq!(state.selected_comment(), Some(9), "y al siguiente");

        state.handle_event(press(KeyCode::Char('.'))).await;
        assert_eq!(state.selected_comment(), Some(7), "y vuelve a empezar");

        state.handle_event(press(KeyCode::Char(','))).await;
        assert_eq!(state.selected_comment(), Some(9), "hacia atrás, el último");
    }

    #[tokio::test]
    async fn jumping_to_a_comment_opens_the_file_it_is_in() {
        // If its file is collapsed, the comment isn't a row to jump
        // to: it has to be opened first.
        let mut state = state_with_files(&["a.rs"]);
        state.focus = Focus::Files;
        state.current_pr = Some(1);
        state.inline_comments = vec![comment(7, "a.rs", 3, "x", "algo")];

        state.handle_event(press(KeyCode::Char('.'))).await;

        assert!(state.is_expanded("a.rs"), "abre el fichero del comentario");
    }

    #[tokio::test]
    async fn l_groups_the_files_by_folder() {
        // With sixty files, a flat list of long paths doesn't say which
        // part of the project each change belongs to. The desktop groups them.
        let mut state = state_with_files(&[
            "src/panels/a.ts", "src/panels/b.ts", "src/core/c.ts", "README.md",
        ]);
        state.focus = Focus::Files;

        state.handle_event(press(KeyCode::Char('l'))).await;

        let text = super::draw::tests::screen(&state, 100, 20);
        let lines: Vec<&str> = text.lines().collect();
        let mut dirs: Vec<&str> = Vec::new();
        for line in &lines {
            let is_a_folder = line.contains("src/panels/") || line.contains("src/core/");
            if is_a_folder {
                dirs.push(line);
            }
        }

        assert!(dirs.iter().any(|l| l.contains("src/core/") && !l.contains(".ts")), "la carpeta como cabecera: {text}");
        // And the file, without repeating the folder that's already above.
        assert!(lines.iter().any(|l| l.contains("  c.ts") && !l.contains("src/core/c.ts")), "{text}");
    }

    #[test]
    fn the_tree_puts_the_files_of_a_folder_together() {
        let state = state_with_files(&["b/2.ts", "a/1.ts", "b/1.ts"]);

        let rows = super::rows::grouped(&state.visible_files());

        let mut labels: Vec<String> = Vec::new();
        for row in &rows {
            let label = match row {
                super::rows::TreeRow::Dir(d) => format!("dir:{d}"),
                super::rows::TreeRow::File(f) => format!("file:{}", f.get("path").and_then(Value::as_str).unwrap_or("")),
            };
            labels.push(label);
        }

        assert_eq!(labels, vec![
            "dir:a", "file:a/1.ts", "dir:b", "file:b/2.ts", "file:b/1.ts",
        ], "las carpetas en orden y sus ficheros debajo");
    }

    #[tokio::test]
    async fn shift_u_turns_the_auto_refresh_on_and_off() {
        // The desktop's eye: reread the list on its own while you work on the
        // branch, without pressing F5 all the time.
        let mut state = state_with_files(&["a.rs"]);
        state.focus = Focus::Files;

        state.handle_event(press(KeyCode::Char('U'))).await;
        assert!(state.auto_refresh, "encendido");

        state.handle_event(press(KeyCode::Char('U'))).await;
        assert!(!state.auto_refresh, "y apagado");
    }

    /// `u` rereads in every other tab; here it switched a mode on instead.
    #[tokio::test]
    async fn u_rereads_as_in_every_other_tab() {
        let mut state = state_with_files(&["a.rs"]);
        state.focus = Focus::Files;

        state.handle_event(press(KeyCode::Char('u'))).await;

        assert!(state.loading, "asked for the files again");
        assert!(!state.auto_refresh, "and left the auto refresh alone");
    }

    /// `n` is "new" in every tab: over a PR it asked for changes instead.
    #[tokio::test]
    async fn changes_are_asked_for_with_shift_x_and_n_is_not_it() {
        let mut state = state_with_files(&["a.rs"]);
        state.current_pr = Some(7);
        state.running = true;

        state.handle_browse_key(KeyCode::Char('n')).await;
        assert!(state.input_purpose.is_none(), "n asked for changes");

        state.handle_browse_key(KeyCode::Char('X')).await;
        assert!(matches!(state.input_purpose, Some(InputPurpose::PrReview("REQUEST_CHANGES"))));
    }

    #[test]
    fn the_auto_refresh_waits_its_turn_between_readings() {
        // Each reread is git plus a new list: every frame would mean rereading
        // sixty times per second.
        let mut state = state_with_files(&["a.rs"]);
        assert!(!state.due_for_refresh(), "apagado no relee nunca");

        state.auto_refresh = true;
        assert!(state.due_for_refresh(), "la primera, en cuanto se enciende");
        assert!(!state.due_for_refresh(), "y la siguiente espera su turno");
    }

    #[tokio::test]
    async fn a_comments_the_whole_file_when_no_line_fits_the_remark() {
        // Some things don't belong to a line —"this file shouldn't be here"—; the
        // desktop has its button in the file header.
        let mut state = state_with_files(&["src/panel.ts"]);
        state.focus = Focus::Files;
        state.current_pr = Some(7);

        state.handle_event(press(KeyCode::Char('A'))).await;

        assert!(matches!(state.input_purpose, Some(InputPurpose::FileComment)));
        assert_eq!(state.current_file.as_deref(), Some("src/panel.ts"));
        assert!(state.pr_status.contains("src/panel.ts"), "dice de qué fichero: {}", state.pr_status);
    }

    #[tokio::test]
    async fn a_file_comment_without_an_open_pr_says_so_instead_of_going_nowhere() {
        let mut state = state_with_files(&["src/panel.ts"]);
        state.focus = Focus::Files;

        state.handle_event(press(KeyCode::Char('A'))).await;

        assert!(state.input_purpose.is_none());
        assert!(state.pr_status.contains("PR"), "{}", state.pr_status);
    }

    #[tokio::test]
    async fn c_and_r_copy_the_diff_and_the_path_of_the_marked_file() {
        let mut state = state_with_files(&["src/panel.ts"]);
        state.focus = Focus::Files;
        state.expanded.insert("src/panel.ts".into(), "@@ -1,0 +1,1 @@\n+uno".into());

        state.handle_event(press(KeyCode::Char('C'))).await;
        assert!(state.pr_status.contains("diff"), "dice qué ha copiado: {}", state.pr_status);

        state.handle_event(press(KeyCode::Char('R'))).await;
        assert!(state.pr_status.contains("src/panel.ts"), "{}", state.pr_status);
    }

    #[tokio::test]
    async fn copying_a_file_with_no_diff_open_says_so() {
        // Without expanding there's no diff to copy, and staying silent looks like
        // the key does nothing.
        let mut state = state_with_files(&["a.rs"]);
        state.focus = Focus::Files;

        state.handle_event(press(KeyCode::Char('C'))).await;

        assert!(state.pr_status.contains("despliega"), "{}", state.pr_status);
    }

    #[test]
    fn the_rail_action_cancels_while_running_instead_of_starting_another() {
        // The button reads "■ Parar" while running; firing another run there
        // would duplicate the work, the billing and the output.
        let mut state = ReviewState::new("/repo".to_string());
        state.running = true;

        state.toggle_run();

        assert!(!state.running, "la acción tenía que parar la review en curso");
        assert!(state.output.contains("cancelado"));
    }

    // start_run() asks the daemon off the loop, so this one needs a runtime.
    #[tokio::test]
    async fn the_rail_action_opens_a_review_in_a_terminal_when_nothing_is_running() {
        let mut state = ReviewState::new("/repo".to_string());

        state.toggle_run();

        assert!(state.status.contains("terminal"), "{}", state.status);
    }

    #[test]
    fn a_single_agent_run_sends_only_that_agent() {
        let mut state = ReviewState::new("/repo".to_string());
        state.agent = "claude".into();
        state.secondary = Some("codex".into());
        state.compare = false;

        assert_eq!(state.review_agents(), "claude", "sin comparar, los secundarios no corren");
    }

    #[test]
    fn comparing_sends_the_primary_and_every_extra_pass_in_order() {
        let mut state = ReviewState::new("/repo".to_string());
        state.agent = "claude".into();
        state.secondary = Some("codex".into());
        state.tertiary = Some("gemini".into());
        state.compare = true;

        assert_eq!(state.review_agents(), "claude,codex,gemini");
    }

    #[test]
    fn an_unset_secondary_does_not_leave_a_hole_in_the_list() {
        let mut state = ReviewState::new("/repo".to_string());
        state.agent = "claude".into();
        state.secondary = None;
        state.tertiary = Some("gemini".into());
        state.compare = true;

        assert_eq!(state.review_agents(), "claude,gemini");
    }

    #[test]
    fn comparing_with_nothing_extra_still_runs_the_primary() {
        let mut state = ReviewState::new("/repo".to_string());
        state.agent = "claude".into();
        state.compare = true;

        assert_eq!(state.review_agents(), "claude", "nunca una lista vacía");
    }

    #[test]
    fn the_same_agent_picked_twice_runs_twice() {
        // Deliberately picking one agent for several passes is a real way to
        // use this — the reports differ run to run. Deduplicating silently
        // turned three chosen passes into one, and the engine then split the
        // diff instead, which looks the same on screen but is not.
        let mut state = ReviewState::new("/repo".to_string());
        state.agent = "opencode".into();
        state.secondary = Some("opencode".into());
        state.tertiary = Some("opencode".into());
        state.compare = true;

        assert_eq!(state.review_agents(), "opencode,opencode,opencode");
    }

    #[test]
    fn each_agents_report_is_labelled_in_the_output() {
        // Three passes concatenated with no heading are indistinguishable —
        // you cannot tell whose verdict you are reading, or whether an agent
        // ran at all.
        let mut state = ReviewState::new("/repo".to_string());

        state.handle_stream_event(ReviewEvent::Marker(StreamLine::Batch { index: 1, total: 3, agent: "claude".into(), label: "Agente 1/3 (claude)".into() }));
        state.handle_stream_event(ReviewEvent::Content("veredicto uno".into()));
        state.handle_stream_event(ReviewEvent::Marker(StreamLine::Batch { index: 2, total: 3, agent: "codex".into(), label: "Agente 2/3 (codex)".into() }));
        state.handle_stream_event(ReviewEvent::Content("veredicto dos".into()));

        assert!(state.output.contains("claude"), "falta quién escribió el primero:\n{}", state.output);
        assert!(state.output.contains("codex"), "falta quién escribió el segundo");
        assert!(state.output.find("claude") < state.output.find("veredicto uno"));
        assert!(state.output.find("veredicto uno") < state.output.find("codex"));
    }

    #[test]
    fn a_split_diff_is_not_dressed_up_as_several_agents() {
        // One agent reading a big diff in three slices must not read as three
        // agents having run — that is exactly the claim that cannot be made
        // from the screen otherwise.
        let mut state = ReviewState::new("/repo".to_string());
        state.handle_stream_event(ReviewEvent::Marker(StreamLine::Batch { index: 1, total: 3, agent: "claude".into(), label: "Batch 1/3".into() }));

        assert!(state.output.contains("Batch 1/3"));
        assert!(!state.output.to_lowercase().contains("agente"), "no hubo tres agentes:\n{}", state.output);
    }

    #[test]
    fn the_synthesis_says_it_is_the_synthesis() {
        let mut state = ReviewState::new("/repo".to_string());
        state.handle_stream_event(ReviewEvent::Marker(StreamLine::Synthesis));

        assert!(state.output.to_lowercase().contains("síntesis") || state.output.to_lowercase().contains("sintesis"));
    }

    #[test]
    fn a_single_pass_run_is_not_cluttered_with_a_heading() {
        // With one agent there is nothing to tell apart.
        let mut state = ReviewState::new("/repo".to_string());
        state.handle_stream_event(ReviewEvent::Marker(StreamLine::Batch { index: 1, total: 1, agent: "claude".into(), label: "Agente 1/1 (claude)".into() }));

        assert!(state.output.is_empty(), "una sola pasada no necesita cabecera");
    }

    #[tokio::test]
    async fn switching_tab_does_not_wait_for_the_daemon() {
        // The whole point: the call is out, the panel is already usable. It
        // used to sit on the event loop, so a slow `gh` froze the tab.
        let mut state = ReviewState::new("/repo".to_string());

        state.request_sidebar_tab(SidebarTab::Prs);

        assert!(matches!(state.sidebar_tab, SidebarTab::Prs), "la pestaña cambia ya");
        assert!(state.loading, "y dice que está pidiendo");
    }

    #[tokio::test]
    async fn opening_another_project_asks_for_its_branches_and_files_again() {
        // The first entry had already loaded: choosing a project from the
        // picker changed the title but kept the old repo's files and rail.
        let mut state = ReviewState::new("/aps".to_string());
        state.enter();
        state.apply_fetched(Fetched::Branches(vec!["aps-branch".into()]));
        state.apply_fetched(Fetched::Files { files: vec![json!({ "path": "app/Aps.php" })], viewed: vec![] });
        state.branch = Some("aps-branch".into());
        state.sidebar_tab = SidebarTab::Projects;

        state.open_project("/isbc".to_string());

        assert_eq!(state.cwd, "/isbc");
        assert_eq!(state.branch, None);
        assert!(state.files.is_empty(), "no files of the old project under the new title");
        assert!(state.branches.is_empty(), "no branches of the old project");
        assert!(matches!(state.sidebar_tab, SidebarTab::Branches));
        assert!(state.loading, "its files and its branches are asked for");
    }

    #[test]
    fn a_result_lands_in_the_tab_it_belongs_to() {
        let mut state = ReviewState::new("/repo".to_string());
        state.sidebar_tab = SidebarTab::Branches;
        state.begin_request();

        state.apply_fetched(Fetched::Branches(vec!["main".into(), "feat/x".into()]));

        assert_eq!(state.branches, vec!["main".to_string(), "feat/x".to_string()]);
        assert!(!state.loading, "la última respuesta apaga el indicador");
    }

    #[test]
    fn the_indicator_waits_for_every_request_not_just_the_first() {
        let mut state = ReviewState::new("/repo".to_string());
        state.begin_request();
        state.begin_request();

        state.apply_fetched(Fetched::Branches(vec![]));
        assert!(state.loading, "queda una petición fuera");

        state.apply_fetched(Fetched::Prs(vec![]));
        assert!(!state.loading);
    }

    #[test]
    fn a_failed_request_says_why_instead_of_showing_an_empty_list() {
        let mut state = ReviewState::new("/repo".to_string());
        state.begin_request();

        state.apply_fetched(Fetched::Failed("daemon caído".into()));

        assert!(state.status.contains("daemon caído"));
        assert!(!state.loading);
    }

    /// The point of all this: asking does not stop the panel. If the request
    /// were still awaited inline, this would sit here until the daemon
    /// answered — and there is no daemon in a test.
    #[tokio::test]
    async fn the_panel_stays_responsive_while_a_request_is_out() {
        let mut state = ReviewState::new("/repo".to_string());
        state.request_sidebar_tab(SidebarTab::Prs);

        // Keys still work with the request in flight.
        state.branches = vec!["main".into(), "feat/x".into()];
        state.sidebar_tab = SidebarTab::Branches;
        state.select_sidebar(1);

        assert_eq!(state.branches_selected, 1);
        assert!(state.loading, "y la petición sigue fuera");
    }

    #[tokio::test]
    async fn a_finished_review_stays_in_the_drawer_until_a_pr_is_opened_again() {
        // It used to show while running only: once done, the open PR's
        // description took the drawer back and the result was nowhere.
        let mut state = ReviewState::new("/repo".to_string());
        state.pr_detail = "lo del PR".into();
        state.current_pr = Some(291);

        state.follow_run("r", ("main".into(), None));
        state.handle_stream_event(ReviewEvent::Content("el informe".into()));
        state.handle_stream_event(ReviewEvent::Done);

        assert_eq!(state.drawer_body(), "el informe");
        assert!(state.drawer_title().starts_with("REVIEW"), "{}", state.drawer_title());

        state.request_pr_detail(291);
        assert_eq!(state.drawer_body(), "lo del PR", "asking for the PR shows it again");
    }

    #[tokio::test]
    async fn a_asks_the_review_the_drawer_shows_and_comments_on_the_pr_it_shows() {
        // With a PR open, `a` always opened a PR comment, so a finished
        // review could not be asked anything: it acts on what the drawer shows.
        let mut state = ReviewState::new("/repo".to_string());
        state.pr_detail = "lo del PR".into();
        state.current_pr = Some(291);
        state.follow_run("r", ("main".into(), None));
        state.handle_stream_event(ReviewEvent::Content("el informe".into()));
        state.handle_stream_event(ReviewEvent::Done);

        state.handle_event(crossterm::event::Event::Key(KeyCode::Char('a').into())).await;
        assert!(matches!(state.input_purpose, Some(InputPurpose::Ask)), "{:?}", state.input_purpose);

        state.input_purpose = None;
        state.request_pr_detail(291);
        state.handle_event(crossterm::event::Event::Key(KeyCode::Char('a').into())).await;
        assert!(matches!(state.input_purpose, Some(InputPurpose::PrComment)), "{:?}", state.input_purpose);
    }

    #[tokio::test]
    async fn the_send_comment_button_comments_on_the_pr_even_over_a_review() {
        // The button says what it does; only the key follows the drawer.
        let mut state = state_with_diff();
        state.pr_detail = "lo del PR".into();
        state.current_pr = Some(291);
        state.output = "el informe".into();
        state.shows_review = true;
        let (mut width, mut restored, mut rail_drag, mut drawer_drag) = (24u16, 24u16, false, false);
        let send = super::rows::button_ranges()[0].0;
        super::ReviewMouse {
            width: &mut width,
            restored: &mut restored,
            dragging_rail: &mut rail_drag,
            dragging_drawer: &mut drawer_drag,
            total: 100,
            height: 20,
        }
        .handle(&mut state, click(send, 19))
        .await;
        assert!(matches!(state.input_purpose, Some(InputPurpose::PrComment)), "{:?}", state.input_purpose);
    }

    #[tokio::test]
    async fn a_question_names_the_review_on_screen_and_asking_keeps_it() {
        // Without it the daemon answered from an old review's file, in a new
        // session, not the one that did this review.
        let mut state = ReviewState::new("/repo".to_string());
        state.show_checkpoint(&json!({ "content": "informe", "run_id": "r7", "session_id": "s" }), false);
        assert_eq!(state.ask_body("¿y esto?")["run_id"], "r7", "a saved review, opened");

        state.follow_run("r", ("main".into(), None));
        state.handle_stream_event(ReviewEvent::Marker(StreamLine::Run("r8".into())));
        let ran = state.run_id.clone().expect("a run has its id");
        state.input = "¿y esto?".into();
        state.start_ask();
        assert_eq!(state.run_id.as_deref(), Some(ran.as_str()), "a question is not a new review");
        assert_eq!(state.ask_body("¿y lo otro?")["run_id"], json!(ran), "so the next one goes to it too");
    }

    #[tokio::test]
    async fn a_paste_goes_into_the_open_box_whole_and_is_not_sent() {
        let mut state = ReviewState::new("/repo".to_string());
        state.input_purpose = Some(InputPurpose::Ask);
        state.input = "mira: ".into();
        state.handle_event(crossterm::event::Event::Paste("App móvil 1/28\nDescripción".into())).await;
        assert_eq!(state.input, "mira: App móvil 1/28 Descripción");
        assert!(matches!(state.input_purpose, Some(InputPurpose::Ask)), "still open: Enter sends it");
    }

    #[tokio::test]
    async fn a_paste_with_no_box_open_presses_nothing() {
        let mut state = ReviewState::new("/repo".to_string());
        let quit = state.handle_event(crossterm::event::Event::Paste("q r x".into())).await;
        assert!(!quit && !state.running && !state.compare && state.input_purpose.is_none());
    }

    #[test]
    fn a_question_is_typed_in_the_drawer_not_across_the_bottom() {
        let mut state = ReviewState::new("/repo".to_string());
        state.output = "el informe".into();
        state.input_purpose = Some(InputPurpose::Ask);
        assert_eq!(super::draw::input_height(&state), 0, "no box across the bottom for it");
    }

    #[tokio::test]
    async fn a_click_on_the_drawer_s_ask_box_opens_the_question() {
        let mut state = ReviewState::new("/repo".to_string());
        state.output = "el informe".into();
        state.shows_review = true;
        state.drawer_open = true;
        state.drawer_width = 30;
        let (mut width, mut restored, mut rail_drag, mut drawer_drag) = (24u16, 24u16, false, false);
        // Drawer from column 70 over 20 rows: its box is three rows over the
        // hint and the bottom border, 15 to 17.
        super::ReviewMouse {
            width: &mut width,
            restored: &mut restored,
            dragging_rail: &mut rail_drag,
            dragging_drawer: &mut drawer_drag,
            total: 100,
            height: 20,
        }
        .handle(&mut state, click(85, 16))
        .await;
        assert!(matches!(state.input_purpose, Some(InputPurpose::Ask)), "{:?}", state.input_purpose);
    }

    #[test]
    fn the_drawer_scrolls_to_its_end_and_no_further() {
        let mut state = ReviewState::new("/repo".to_string());
        state.drawer_max.set(5);
        state.scroll_drawer(100);
        assert_eq!(state.scroll, crate::tui::drawer::FOLLOW, "at the end, it follows what comes");
        state.scroll_drawer(-1);
        assert_eq!(state.scroll, 4, "one up from the end, not from u16::MAX");
        state.scroll_drawer(1);
        assert_eq!(state.scroll, crate::tui::drawer::FOLLOW, "back at the end, following again");
    }

    #[tokio::test]
    async fn a_question_shows_the_end_of_the_conversation_not_its_start() {
        let mut state = ReviewState::new("/repo".to_string());
        state.output = "un informe largo".into();
        state.scroll = 3;
        state.input = "¿y esto?".into();
        state.start_ask();
        assert_eq!(state.scroll, crate::tui::drawer::FOLLOW, "the question and its answer as they come");
    }

    #[tokio::test]
    async fn a_question_names_its_review_and_the_daemon_files_the_answer() {
        // The daemon keeps the conversation under the review (`review.ask`),
        // for every client: the screen only shows it and asks about its run.
        let mut state = ReviewState::new("/repo".to_string());
        let saved = json!({ "content": "informe", "run_id": "r7", "base": "feat/a", "branch": "feat/a", "session_id": "s" });
        state.show_checkpoint(&saved, false);
        state.base = "origin/main".into(); // what the screen compares against now
        state.branch = None;
        let body = state.ask_body("¿y esto?");
        assert_eq!((body["run_id"].as_str(), body["base"].as_str()), (Some("r7"), Some("feat/a")), "its run, and the branch it reviewed");
        state.input = "¿y esto?".into();
        state.start_ask();
        state.handle_stream_event(ReviewEvent::Content("la respuesta".into()));
        state.running = false;
        state.stream_rx = None;

        assert_eq!(state.output, bento_review::checkpoints::with_answer("informe", "¿y esto?", "la respuesta"), "shown as it is kept");
    }

    #[test]
    fn a_review_with_a_conversation_opens_on_its_last_answer() {
        let mut state = ReviewState::new("/repo".to_string());
        state.show_checkpoint(&json!({ "content": "informe" }), false);
        assert_eq!(state.scroll, 0, "a report is read from its top");
        state.show_checkpoint(&json!({ "content": "informe\n\n---\n\n**Pregunta:** ¿y esto?\n\nrespuesta" }), false);
        assert_eq!(state.scroll, crate::tui::drawer::FOLLOW, "a conversation, from its end");
    }

    #[tokio::test]
    async fn running_a_review_keeps_you_in_the_panel() {
        // It used to switch to a full-screen view, so the rail and the file
        // list vanished for as long as the review lasted.
        let mut state = ReviewState::new("/repo".to_string());
        state.follow_run("r", ("main".into(), None));

        assert!(state.drawer_width > crate::tui::drawer::COLLAPSED_WIDTH, "el cajón se abre");
        assert_eq!(state.drawer_body(), state.output, "y enseña la review, sin tapar el panel");
    }

    #[tokio::test]
    async fn a_report_never_lands_in_a_folded_drawer() {
        let mut state = ReviewState::new("/repo".to_string());
        // Open it, then fold it — the first toggle on a closed drawer opens it.
        state.open_drawer();
        state.toggle_drawer();
        assert_eq!(state.drawer_width, crate::tui::drawer::COLLAPSED_WIDTH);

        state.follow_run("r", ("main".into(), None));

        assert!(state.drawer_width > crate::tui::drawer::COLLAPSED_WIDTH);
    }

    #[tokio::test]
    async fn a_review_that_failed_says_why_after_it_stops() {
        // The daemon reports failures as progress, and progress was only shown
        // while running — so a run that died left an empty drawer and no
        // reason anywhere.
        let mut state = ReviewState::new("/repo".to_string());
        state.follow_run("r", ("main".into(), None));

        state.handle_stream_event(ReviewEvent::Marker(StreamLine::Error("claude no encontrado".into())));
        state.handle_stream_event(ReviewEvent::Done);

        assert!(state.output.contains("claude no encontrado"), "el motivo se queda a la vista:\n{}", state.output);
    }

    #[tokio::test]
    async fn ordinary_progress_does_not_end_up_in_the_report() {
        // Tool lines are noise once the report is written.
        let mut state = ReviewState::new("/repo".to_string());
        state.follow_run("r", ("main".into(), None));

        state.handle_stream_event(ReviewEvent::Marker(StreamLine::Tool("Read engine.rs".into())));
        state.handle_stream_event(ReviewEvent::Done);

        assert!(!state.output.contains("Read engine.rs"));
    }

    #[tokio::test]
    async fn the_drawer_does_not_vanish_when_a_review_ends_with_nothing() {
        // Deriving its visibility from "is there output" meant a run that
        // failed before writing anything took the drawer — and the error
        // message inside it — off the screen at the exact moment it mattered.
        let mut state = ReviewState::new("/repo".to_string());
        state.follow_run("r", ("main".into(), None));

        state.handle_stream_event(ReviewEvent::Done);

        assert!(state.drawer_open, "el cajón se queda hasta que lo cierres tú");
    }

    #[tokio::test]
    async fn a_run_is_named_by_the_daemon_that_files_it() {
        let mut state = ReviewState::new("/repo".to_string());
        state.run_id = Some("la-anterior".into());
        state.follow_run("r", ("main".into(), None));
        assert_eq!(state.run_id, None, "not the previous review's");
        state.handle_stream_event(ReviewEvent::Marker(StreamLine::Run("1796".into())));
        state.handle_stream_event(ReviewEvent::Marker(StreamLine::Session { agent: "claude".into(), id: "s-1".into() }));
        assert_eq!((state.run_id.as_deref(), state.session_id.as_deref()), (Some("1796"), Some("s-1")));
    }

    #[tokio::test]
    async fn a_finished_review_keeps_its_report_on_screen() {
        let mut state = ReviewState::new("/repo".to_string());
        state.follow_run("r", ("main".into(), None));
        state.handle_stream_event(ReviewEvent::Content("veredicto".into()));
        state.handle_stream_event(ReviewEvent::Done);

        assert!(state.drawer_open);
        assert!(!state.running);
    }

    #[test]
    fn folding_the_drawer_remembers_how_wide_it_was() {
        let mut state = ReviewState::new("/repo".to_string());
        state.open_drawer();
        state.drawer_width = 90;

        state.toggle_drawer();
        state.toggle_drawer();

        assert_eq!(state.drawer_width, 90, "vuelve a 90, no al ancho por defecto");
    }

    #[tokio::test]
    async fn right_from_the_files_reaches_the_drawer_when_it_is_open() {
        let mut state = ReviewState::new("/repo".to_string());
        state.open_drawer();
        state.focus = Focus::Files;

        state.focus_right();

        assert!(matches!(state.focus, Focus::Drawer));
    }

    #[test]
    fn right_stays_on_the_files_when_the_drawer_is_closed() {
        // Otherwise the keys would land somewhere invisible.
        let mut state = ReviewState::new("/repo".to_string());
        state.focus = Focus::Files;

        state.focus_right();

        assert!(matches!(state.focus, Focus::Files));
    }

    #[test]
    fn left_from_the_drawer_goes_back_to_the_files() {
        let mut state = ReviewState::new("/repo".to_string());
        state.open_drawer();
        state.focus = Focus::Drawer;

        state.focus_left();

        assert!(matches!(state.focus, Focus::Files));
    }

    #[test]
    fn the_arrows_scroll_the_report_while_it_has_the_focus() {
        let mut state = ReviewState::new("/repo".to_string());
        state.open_drawer();
        state.focus = Focus::Drawer;
        state.scroll = 5;
        state.drawer_max.set(40); // what the last draw measured

        state.scroll_drawer(3);
        assert_eq!(state.scroll, 8);

        state.scroll_drawer(-10);
        assert_eq!(state.scroll, 0, "no se sube más allá del principio");
    }

    #[test]
    fn the_first_press_on_a_closed_drawer_opens_it() {
        // Otherwise the key would appear to do nothing the first time.
        let mut state = ReviewState::new("/repo".to_string());
        assert!(!state.drawer_open);

        state.toggle_drawer();

        assert!(state.drawer_open);
        assert!(state.drawer_width > crate::tui::drawer::COLLAPSED_WIDTH);
    }

    #[test]
    fn the_click_geometry_matches_what_the_rail_actually_paints() {
        // These two drifting apart is the whole bug: the rail painted nine or
        // ten header lines while hit-testing assumed zero, so every click in
        // Review landed on the wrong row.
        let mut state = ReviewState::new("/repo".to_string());
        assert_eq!(state.header_lines() as usize, super::rail_header::header(&state, 22).len());

        // A status line appears and disappears, and the count has to follow.
        state.status = "error: lo que sea".into();
        assert_eq!(state.header_lines() as usize, super::rail_header::header(&state, 22).len());

        // So does the loading line, which is the newest way to shift the rows.
        state.loading = true;
        assert_eq!(state.header_lines() as usize, super::rail_header::header(&state, 22).len());
    }

    #[test]
    fn the_rail_reports_the_length_of_whichever_tab_is_open() {
        // The click handler needs this to know which rows exist; reporting the
        // wrong tab's length would let clicks land on rows that are not there.
        let mut state = state_with(&["main", "feat/a", "fix/b"], "");
        state.sidebar_tab = SidebarTab::Branches;
        assert_eq!(state.sidebar_len(), 3);

        state.sidebar_tab = SidebarTab::Prs;
        assert_eq!(state.sidebar_len(), 0);
    }

    #[test]
    fn selecting_from_the_rail_moves_the_open_tab_only() {
        let mut state = state_with(&["main", "feat/a", "fix/b"], "");
        state.sidebar_tab = SidebarTab::Branches;

        state.select_sidebar(2);

        assert_eq!(state.branches_selected, 2);
        assert_eq!(state.prs_selected, 0, "las otras pestañas no se mueven");
    }

    #[test]
    fn a_selection_past_the_end_is_ignored_rather_than_stored() {
        let mut state = state_with(&["main"], "");
        state.sidebar_tab = SidebarTab::Branches;

        state.select_sidebar(7);

        assert_eq!(state.branches_selected, 0);
    }

    #[test]
    fn without_a_search_every_branch_is_visible() {
        let state = state_with(&["main", "feat/a"], "");
        assert_eq!(state.visible_branches().len(), 2);
    }

    #[test]
    fn the_search_filters_branches_ignoring_case() {
        let state = state_with(&["main", "feat/Cache", "fix/cachear"], "CACHE");
        assert_eq!(state.visible_branches().len(), 2);
    }

    #[test]
    fn a_search_with_no_matches_leaves_the_list_empty() {
        let state = state_with(&["main"], "no-existe");
        assert!(state.visible_branches().is_empty());
    }

    #[test]
    fn the_diff_keeps_only_the_matching_lines() {
        // The diff goes with the right side's search, the file one: filtering
        // branches in the rail mustn't touch what you're reading.
        let mut state = state_with(&[], "");
        state.file_search = "todo".into();
        let diff = "+ hecho\n+ TODO: esto no\n- otra cosa\n";
        assert_eq!(state.filtered(diff), "+ TODO: esto no");
    }

    #[test]
    fn without_a_search_the_diff_is_untouched() {
        let state = state_with(&[], "");
        let diff = "+ a\n- b";
        assert_eq!(state.filtered(diff), diff);
    }

    #[tokio::test]
    async fn a_letter_typed_into_a_box_is_a_letter_and_not_a_shortcut() {
        // Size mode looks at keys before the panel; while typing, it
        // mustn't, or "s" could never be typed.
        let mut state = ReviewState::new("/repo".into());
        state.handle_event(press(KeyCode::Char('c'))).await;
        assert!(state.is_typing(), "la 'c' abre el cuadro de contexto");

        state.handle_event(press(KeyCode::Char('s'))).await;

        assert_eq!(state.input, "s");
    }

    #[tokio::test]
    async fn with_no_box_open_the_keys_are_the_panels() {
        let state = ReviewState::new("/repo".into());

        assert!(!state.is_typing());
    }

    fn press(code: KeyCode) -> crossterm::event::Event {
        crossterm::event::Event::Key(crossterm::event::KeyEvent::new(
            code,
            crossterm::event::KeyModifiers::NONE,
        ))
    }

    #[test]
    fn the_marked_branch_is_the_one_you_see_not_the_one_underneath() {
        // With a filter, row 0 of what you see is another branch in the whole list:
        // you pressed Enter on one and another got reviewed.
        let mut state = state_with(&["main", "feat/uno", "feat/dos"], "dos");
        state.branches_selected = 0;

        assert_eq!(state.selected_branch().as_deref(), Some("feat/dos"));
    }

    #[test]
    fn with_nothing_matching_there_is_no_branch_to_mark() {
        let state = state_with(&["main"], "no-existe");

        assert_eq!(state.selected_branch(), None);
    }
}
