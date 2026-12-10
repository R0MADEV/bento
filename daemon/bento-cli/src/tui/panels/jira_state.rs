//! The Jira tab's own state, laid out as the app's Jira panel: the accounts
//! down the rail, and the pane holding where the issues come from (a board,
//! mine, a JQL search), the person filtered by and the board itself, with an
//! issue opened over it. Every call to Jira runs off the panel's loop and
//! comes back as an `Arrival`. What the calls are, and the board's lanes, are
//! `bento_jira`'s.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use bento_jira::account::Account;
use bento_jira::board::{self, AgileBoard, AgileColumn, Assignee, BoardLane};
use bento_jira::client::{Client, NewIssue, MY_OPEN_ISSUES};
use bento_jira::detail::{Comment, IssueDetail};
use bento_jira::issue::Issue;
use bento_jira::relations::LinkedIssue;
use bento_jira::transition::{self, Transition};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::i18n::t;
use crate::tui::listing::jira_board::CardSpot;
use crate::tui::listing::{self, Entry};
use crate::tui::sidebar::{ItemStatus, SidebarItem};

/// Jira is someone else's server: read again on its own only this often.
const REFRESH_EVERY: Duration = Duration::from_secs(60);
/// Typing a board's name waits this long before asking Jira for it.
const SEARCH_PAUSE: Duration = Duration::from_millis(250);
/// The app searches boards on the server from this many letters on.
const SEARCH_FROM: usize = 2;

/// Where the board's issues come from.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::tui) enum Source {
    Mine,
    Jql(String),
    Board(AgileBoard),
}

/// What has the arrows: the accounts, the board, or the issue opened on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::tui) enum Focus {
    Accounts,
    Board,
    Issue,
}

/// An issue opened: its detail, comments and where it can be moved.
pub(in crate::tui) struct Opened {
    pub(in crate::tui) detail: IssueDetail,
    pub(in crate::tui) comments: Vec<Comment>,
    pub(in crate::tui) transitions: Vec<Transition>,
}

/// What comes back from Jira.
pub(in crate::tui) enum Arrival {
    Issues { turn: u64, result: Result<(Vec<Issue>, Vec<AgileColumn>), String> },
    Opened { key: String, result: Box<Result<Opened, String>> },
    /// Where the card can be moved, for its picker.
    Moves { key: String, result: Result<Vec<Transition>, String> },
    /// The boards whose name has `filter` (all for an empty one).
    Boards { filter: String, result: Result<Vec<AgileBoard>, String> },
    /// Who the account signs in as.
    Me(Result<bento_jira::client::Me, String>),
    /// Something done (moved, commented, created): the word to show, and
    /// whether the board changed with it.
    Done { result: Result<String, String>, reload: bool },
}

/// What a picker picks among.
pub(in crate::tui) enum Choices {
    /// None while Jira has not answered.
    Boards(Option<Vec<AgileBoard>>),
    /// None while Jira has not answered.
    Moves { key: String, transitions: Option<Vec<Transition>> },
    People(Vec<Assignee>),
    /// The issues related to the one shown, each with what it is to it.
    Related(Vec<(String, LinkedIssue)>),
}

/// A list filling the pane to pick one from, narrowed by what is typed.
pub(in crate::tui) struct Picker {
    pub(in crate::tui) choices: Choices,
    pub(in crate::tui) filter: String,
    pub(in crate::tui) selected: usize,
}

/// A one-line question at the rail's foot.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::tui) enum Ask {
    Jql,
    Estimate(String),
    Site,
    Email { site: String },
    Token { site: String, email: String },
    DeleteAccount(String),
}

/// Long text the panel's loop hands to the editor.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::tui) enum JiraEdit {
    Comment(String),
    Description(String),
    New,
    Bulk,
}

pub(in crate::tui) struct JiraState {
    pub(in crate::tui) accounts: Vec<Account>,
    pub(in crate::tui) account: usize,
    pub(in crate::tui) source: Source,
    pub(in crate::tui) columns: Vec<AgileColumn>,
    pub(in crate::tui) issues: Vec<Issue>,
    /// The person filtered by, by account id; empty is everyone.
    pub(in crate::tui) assignee: String,
    /// Who the account signs in as, by account id, once Jira said.
    pub(in crate::tui) me: Option<String>,
    pub(in crate::tui) focus: Focus,
    /// The card picked: (lane, card) on the board as drawn.
    pub(in crate::tui) cursor: (usize, usize),
    /// A card carried to another lane: the cursor follows it there once the
    /// board is read again.
    pub(in crate::tui) follow: Option<String>,
    /// Where each card was last drawn, for clicks.
    pub(in crate::tui) cards: RefCell<Vec<CardSpot>>,
    /// A related issue opened from the one shown (its epic, a sub-task…),
    /// which need not be on the board.
    pub(in crate::tui) viewing: Option<Issue>,
    /// The issue opened, by key, once Jira answered.
    pub(in crate::tui) opened: Option<(String, Box<Result<Opened, String>>)>,
    pub(in crate::tui) loading: bool,
    pub(in crate::tui) picker: Option<Picker>,
    pub(in crate::tui) ask: Option<(Ask, String)>,
    pub(in crate::tui) pending: Option<JiraEdit>,
    /// The last new issue's fields, to start the next form from.
    pub(in crate::tui) last_new: NewIssue,
    turn: u64,
    fetched_at: Option<Instant>,
    sender: UnboundedSender<Arrival>,
    receiver: UnboundedReceiver<Arrival>,
}

impl Picker {
    /// The rows shown: each with its index among the choices.
    pub(in crate::tui) fn rows(&self) -> Vec<(usize, String)> {
        let filter = self.filter.to_lowercase();
        let mut rows = Vec::new();
        for (index, label) in self.labels().into_iter().enumerate() {
            if !label.to_lowercase().contains(&filter) {
                continue;
            }
            rows.push((index, label));
        }
        rows
    }

    /// Every choice as worded on its row, filtered or not.
    fn labels(&self) -> Vec<String> {
        let mut labels = Vec::new();
        match &self.choices {
            Choices::Boards(boards) => {
                for board in boards.iter().flatten() {
                    labels.push(board.name.clone());
                }
            }
            Choices::Moves { transitions, .. } => {
                for transition in transitions.iter().flatten() {
                    labels.push(format!("{} → {}", transition.name, transition.to_name));
                }
            }
            Choices::People(people) => {
                labels.push(t("Todos").to_string());
                for person in people {
                    labels.push(person.name.clone());
                }
            }
            Choices::Related(related) => {
                for (relation, issue) in related {
                    labels.push(format!("{relation:<14} {}  {}", issue.key, issue.summary));
                }
            }
        }
        labels
    }

    /// Boards found by a search, added to those shown, each once.
    pub(in crate::tui) fn add_boards(&mut self, found: Vec<AgileBoard>) {
        let Choices::Boards(shown) = &mut self.choices else { return };
        let shown = shown.get_or_insert_with(Vec::new);
        for board in found {
            if !shown.iter().any(|b| b.id == board.id) {
                shown.push(board);
            }
        }
    }
}

/// The nearest lane past `from` towards `direction` (-1 or 1) that has cards.
fn next_lane_with_cards(lanes: &[BoardLane], from: usize, direction: isize) -> Option<usize> {
    let mut lane = from;
    loop {
        lane = lane.checked_add_signed(direction).filter(|&next| next < lanes.len())?;
        if !lanes[lane].issues.is_empty() {
            return Some(lane);
        }
    }
}

impl JiraState {
    pub(in crate::tui) fn new(accounts: Vec<Account>) -> Self {
        let (sender, receiver) = unbounded_channel();
        JiraState {
            accounts,
            account: 0,
            source: Source::Mine,
            columns: Vec::new(),
            issues: Vec::new(),
            assignee: String::new(),
            me: None,
            focus: Focus::Board,
            cursor: (0, 0),
            follow: None,
            cards: RefCell::new(Vec::new()),
            viewing: None,
            opened: None,
            loading: false,
            picker: None,
            ask: None,
            pending: None,
            last_new: NewIssue::default(),
            turn: 0,
            fetched_at: None,
            sender,
            receiver,
        }
    }

    pub(in crate::tui) fn active(&self) -> Option<&Account> {
        self.accounts.get(self.account)
    }

    fn client(&self) -> Option<Client> {
        self.active().cloned().map(Client::new)
    }

    /// Whether the board should be read: asked for, never read, or stale.
    pub(in crate::tui) fn due(&self, force: bool) -> bool {
        force || self.fetched_at.is_none_or(|at| at.elapsed() >= REFRESH_EVERY)
    }

    /// Reads the source's issues (and a board's columns) in the background.
    pub(in crate::tui) fn fetch(&mut self) {
        let Some(client) = self.client() else { return };
        self.turn += 1;
        self.loading = true;
        self.fetched_at = Some(Instant::now());
        let (turn, source, sender) = (self.turn, self.source.clone(), self.sender.clone());
        tokio::spawn(async move {
            let result = match source {
                Source::Mine => client.search(MY_OPEN_ISSUES).await.map(|issues| (issues, Vec::new())),
                Source::Jql(jql) => client.search(&jql).await.map(|issues| (issues, Vec::new())),
                Source::Board(board) => {
                    let (columns, issues) = tokio::join!(client.board_columns(board.id), client.board_issues(board.id));
                    issues.map(|issues| (issues, columns.unwrap_or_default()))
                }
            };
            let _ = sender.send(Arrival::Issues { turn, result });
        });
    }

    /// The issues read for the latest fetch; an older answer is dropped.
    /// The error, if Jira gave one.
    pub(in crate::tui) fn issues_arrived(&mut self, turn: u64, result: Result<(Vec<Issue>, Vec<AgileColumn>), String>) -> Option<String> {
        if turn != self.turn {
            return None;
        }
        self.loading = false;
        let (issues, columns) = match result {
            Ok(read) => read,
            Err(error) => return Some(error),
        };
        self.issues = issues;
        self.columns = columns;
        let is_still_there = self.issues.iter().any(|i| i.assignee_id == self.assignee);
        if !is_still_there {
            self.assignee.clear();
        }
        self.follow_card();
        self.keep_cursor();
        None
    }

    /// Puts the cursor on the card being followed, if the board has it.
    fn follow_card(&mut self) {
        let Some(key) = self.follow.take() else { return };
        let lanes = self.lanes();
        for (lane, l) in lanes.iter().enumerate() {
            let Some(card) = l.issues.iter().position(|i| i.key == key) else { continue };
            self.cursor = (lane, card);
            return;
        }
    }

    /// Opens the issue: detail, comments and transitions, in the background.
    pub(in crate::tui) fn open(&mut self, issue: &Issue) {
        let Some(client) = self.client() else { return };
        let (key, status, sender) = (issue.key.clone(), issue.status.clone(), self.sender.clone());
        tokio::spawn(async move {
            let (detail, comments, transitions) = tokio::join!(client.detail(&key), client.comments(&key), client.transitions(&key));
            let result = detail.map(|detail| Opened {
                detail,
                comments: comments.unwrap_or_default(),
                transitions: transition::offered(&transitions.unwrap_or_default(), &status),
            });
            let _ = sender.send(Arrival::Opened { key, result: Box::new(result) });
        });
    }

    /// Asks Jira who the account is, once.
    pub(in crate::tui) fn fetch_me(&self) {
        let Some(client) = self.client().filter(|_| self.me.is_none()) else { return };
        let sender = self.sender.clone();
        tokio::spawn(async move {
            let _ = sender.send(Arrival::Me(client.me().await));
        });
    }

    /// The board shows only my cards, or everyone's again: the app's own
    /// avatar. False while who I am is not known.
    pub(in crate::tui) fn toggle_mine(&mut self) -> bool {
        let Some(me) = self.me.clone() else { return false };
        self.assignee = if self.assignee == me { String::new() } else { me };
        self.keep_cursor();
        true
    }

    /// Where the issue can be moved from the status it is in.
    pub(in crate::tui) fn fetch_moves(&self, issue: &Issue) {
        let Some(client) = self.client() else { return };
        let (key, status, sender) = (issue.key.clone(), issue.status.clone(), self.sender.clone());
        tokio::spawn(async move {
            let result = client.transitions(&key).await.map(|all| transition::offered(&all, &status));
            let _ = sender.send(Arrival::Moves { key, result });
        });
    }

    /// The boards whose name has `filter`, after a pause when one is typed:
    /// the app searches them on the server, there being more than one page.
    pub(in crate::tui) fn fetch_boards(&self, filter: &str) {
        let Some(client) = self.client() else { return };
        let is_search = filter.chars().count() >= SEARCH_FROM;
        if !filter.is_empty() && !is_search {
            return;
        }
        let (filter, sender) = (filter.to_string(), self.sender.clone());
        tokio::spawn(async move {
            if !filter.is_empty() {
                tokio::time::sleep(SEARCH_PAUSE).await;
            }
            let result = client.boards(&filter).await;
            let _ = sender.send(Arrival::Boards { filter, result });
        });
    }

    /// Runs `work` with the active account's client; its word, or its error,
    /// comes back as `Done`.
    pub(in crate::tui) fn run<W, F>(&self, reload: bool, work: W)
    where
        W: FnOnce(Client) -> F + Send + 'static,
        F: std::future::Future<Output = Result<String, String>> + Send + 'static,
    {
        let Some(client) = self.client() else { return };
        let sender = self.sender.clone();
        tokio::spawn(async move {
            let result = work(client).await;
            let _ = sender.send(Arrival::Done { result, reload });
        });
    }

    pub(in crate::tui) async fn arrival(&mut self) -> Arrival {
        // This state holds a sender, so the channel never closes.
        match self.receiver.recv().await {
            Some(arrival) => arrival,
            None => std::future::pending().await,
        }
    }

    /// The board as drawn: the person's issues in its lanes.
    pub(in crate::tui) fn lanes(&self) -> Vec<BoardLane> {
        board::board_view(&self.issues, &self.columns, &self.assignee)
    }

    /// The card picked, if the board has one there.
    pub(in crate::tui) fn picked(&self) -> Option<Issue> {
        let lanes = self.lanes();
        lanes.get(self.cursor.0)?.issues.get(self.cursor.1).cloned()
    }

    /// The issue in the pane: a related one opened from it, or the card picked.
    pub(in crate::tui) fn shown(&self) -> Option<Issue> {
        self.viewing.clone().or_else(|| self.picked())
    }

    /// What the issue opened is related to, each with what it is to it: its
    /// epic or parent, sub-tasks, linked issues and, for an epic, its issues.
    pub(in crate::tui) fn related(&self) -> Vec<(String, LinkedIssue)> {
        let Some((_, opened)) = &self.opened else { return Vec::new() };
        let Ok(opened) = opened.as_ref() else { return Vec::new() };
        let relations = &opened.detail.relations;
        let mut related = Vec::new();
        if let Some(parent) = &relations.parent {
            related.push((t("pertenece a").to_string(), parent.clone()));
        }
        for issue in &relations.subtasks {
            related.push((t("subtarea").to_string(), issue.clone()));
        }
        for link in &relations.links {
            related.push((link.relation.clone(), link.issue.clone()));
        }
        for issue in &relations.children {
            related.push((t("en la épica").to_string(), issue.clone()));
        }
        related
    }

    /// Keeps the cursor on a card that exists after the board changed: in
    /// its lane if that one still has cards, else in the first that has.
    pub(in crate::tui) fn keep_cursor(&mut self) {
        let lanes = self.lanes();
        let has_cards = |lane: usize| lanes.get(lane).is_some_and(|l| !l.issues.is_empty());
        let lane = if has_cards(self.cursor.0) { self.cursor.0 } else { (0..lanes.len()).find(|&lane| has_cards(lane)).unwrap_or(0) };
        let cards = lanes.get(lane).map_or(0, |l| l.issues.len());
        self.cursor = (lane, self.cursor.1.min(cards.saturating_sub(1)));
    }

    /// Moves the cursor by lanes and cards, landing on a card: an empty lane
    /// is passed over, and past the last card it stays where it was.
    pub(in crate::tui) fn move_cursor(&mut self, lanes_by: isize, cards_by: isize) {
        let lanes = self.lanes();
        let mut lane = self.cursor.0;
        for _ in 0..lanes_by.unsigned_abs() {
            lane = next_lane_with_cards(&lanes, lane, lanes_by.signum()).unwrap_or(lane);
        }
        let cards = lanes.get(lane).map_or(0, |l| l.issues.len());
        let card = self.cursor.1.saturating_add_signed(cards_by).min(cards.saturating_sub(1));
        self.cursor = (lane, card);
    }

    /// The rail's rows: one per account.
    pub(in crate::tui) fn rail(&self) -> Vec<Entry> {
        self.accounts
            .iter()
            .map(|account| Entry { key: account.id.clone(), item: SidebarItem::new(account.email.clone(), account.id.clone(), ItemStatus::Idle), body: None })
            .collect()
    }

    /// The lines over the board: where the issues come from, and whose.
    pub(in crate::tui) fn pane_header(&self) -> Vec<Line<'static>> {
        let dim = Style::new().fg(Color::DarkGray);
        let source = match (&self.ask, &self.source) {
            (Some((Ask::Jql, typed)), _) => crate::tui::rail_filter::line(typed, true, ""),
            (_, Source::Mine) => Line::from(vec![Span::raw(t("◉ Mis issues abiertas")), Span::styled(t("   B elegir tablero · / JQL"), dim)]),
            (_, Source::Jql(jql)) => Line::from(vec![Span::raw(format!("⌕ {jql}")), Span::styled(t("   B tablero · i mías"), dim)]),
            (_, Source::Board(board)) => Line::from(vec![Span::styled(format!("▦ {}", board.name), Style::new().add_modifier(Modifier::BOLD)), Span::styled(t("   B cambiar · i las mías · / JQL"), dim)]),
        };
        vec![source, self.people_line(), Line::raw("")]
    }

    /// The people on the board, the one filtered by marked: the app's avatars.
    fn people_line(&self) -> Line<'static> {
        let dim = Style::new().fg(Color::DarkGray);
        let marked = Style::new().fg(Color::Black).bg(Color::Indexed(4));
        let people = board::assignees(&self.issues);
        let everyone = if self.assignee.is_empty() { marked } else { dim };
        let mut spans = vec![Span::styled(format!(" {} ", t("Todos")), everyone)];
        for person in people {
            let style = if person.id == self.assignee { marked } else { dim };
            spans.extend([Span::raw(" "), Span::styled(format!(" {} ", person.name), style)]);
        }
        spans.push(Span::styled(t("   f filtrar"), dim));
        Line::from(spans)
    }

    /// Each lane's heading as this tab names it.
    pub(in crate::tui) fn lane_titles(lanes: &[BoardLane]) -> Vec<String> {
        lanes.iter().map(listing::jira::lane_name).collect()
    }

    /// A picker or a question has the keys.
    pub(in crate::tui) fn busy(&self) -> bool {
        self.picker.is_some() || self.ask.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(key: &str, status_id: &str, assignee: &str) -> Issue {
        Issue { key: key.into(), summary: key.into(), status_id: status_id.into(), assignee_id: assignee.into(), assignee: assignee.into(), ..Issue::default() }
    }

    fn account(id: &str) -> Account {
        Account { id: id.into(), site: format!("https://{id}"), email: "me@x".into(), token: "t".into() }
    }

    fn state() -> JiraState {
        let mut state = JiraState::new(vec![account("a.atlassian.net")]);
        state.columns = vec![AgileColumn { name: "To Do".into(), status_ids: vec!["1".into()] }, AgileColumn { name: "Done".into(), status_ids: vec!["3".into()] }];
        state.issues = vec![issue("A-1", "1", "u1"), issue("A-2", "3", "u2"), issue("A-3", "1", "u2")];
        state
    }

    #[tokio::test]
    async fn the_cursor_walks_the_board_and_stays_on_cards() {
        let mut state = state();
        assert_eq!(state.picked().map(|i| i.key), Some("A-1".into()));
        state.move_cursor(0, 1);
        assert_eq!(state.picked().map(|i| i.key), Some("A-3".into()));
        state.move_cursor(1, 0);
        assert_eq!(state.cursor, (1, 0), "Done has one card: the cursor lands on it");
        state.move_cursor(5, 5);
        assert_eq!(state.cursor, (1, 0), "no lane or card past the last");
        state.assignee = "u1".into();
        state.cursor = (0, 1);
        state.keep_cursor();
        assert_eq!(state.picked().map(|i| i.key), Some("A-1".into()), "filtered, the lane has one card");
    }

    #[tokio::test]
    async fn a_related_issue_opened_is_the_one_shown_until_back_on_the_board() {
        use bento_jira::relations::{IssueLink, LinkedIssue, Relations};
        let mut state = state();
        let linked = |key: &str| LinkedIssue { key: key.into(), summary: key.into(), ..LinkedIssue::default() };
        let relations = Relations {
            parent: Some(linked("EPIC-1")),
            subtasks: vec![linked("SUB-1")],
            links: vec![IssueLink { relation: "blocks".into(), issue: linked("L-1") }],
            children: vec![linked("CH-1")],
            is_epic: true,
        };
        let opened = Opened { detail: IssueDetail { relations, ..IssueDetail::default() }, comments: Vec::new(), transitions: Vec::new() };
        state.opened = Some(("A-1".into(), Box::new(Ok(opened))));
        let related: Vec<(String, String)> = state.related().into_iter().map(|(relation, issue)| (relation, issue.key)).collect();
        assert_eq!(related, [
            ("pertenece a".to_string(), "EPIC-1".to_string()),
            ("subtarea".to_string(), "SUB-1".to_string()),
            ("blocks".to_string(), "L-1".to_string()),
            ("en la épica".to_string(), "CH-1".to_string()),
        ]);
        assert_eq!(state.shown().map(|i| i.key), Some("A-1".into()), "the card picked");
        state.viewing = Some(Issue { key: "EPIC-1".into(), ..Issue::default() });
        assert_eq!(state.shown().map(|i| i.key), Some("EPIC-1".into()), "the related one opened");
    }

    #[tokio::test]
    async fn mine_on_a_board_filters_it_by_me_keeping_its_lanes() {
        let mut state = state();
        assert!(!state.toggle_mine(), "who I am is not known yet");
        state.me = Some("u2".into());
        assert!(state.toggle_mine());
        let lanes = state.lanes();
        assert_eq!(lanes.len(), 2, "the board's own lanes stay");
        let mut keys: Vec<&str> = Vec::new();
        for lane in &lanes {
            for issue in &lane.issues {
                keys.push(issue.key.as_str());
            }
        }
        assert_eq!(keys, ["A-3", "A-2"], "only mine");
        assert!(state.toggle_mine());
        assert!(state.assignee.is_empty(), "again, everyone");
    }

    #[tokio::test]
    async fn the_cursor_skips_empty_lanes_and_starts_on_a_card() {
        let mut state = JiraState::new(vec![account("a.atlassian.net")]);
        state.columns = Vec::new();
        for (n, name) in ["Backlog", "To Do", "Review", "Done"].iter().enumerate() {
            state.columns.push(AgileColumn { name: name.to_string(), status_ids: vec![n.to_string()] });
        }
        state.issues = vec![issue("A-1", "1", ""), issue("A-2", "3", "")];
        state.keep_cursor();
        assert_eq!(state.cursor, (1, 0), "Backlog is empty: the first card is in To Do");
        state.move_cursor(1, 0);
        assert_eq!(state.cursor, (3, 0), "Review is empty: on to Done");
        state.move_cursor(-1, 0);
        assert_eq!(state.cursor, (1, 0));
        state.move_cursor(-1, 0);
        assert_eq!(state.cursor, (1, 0), "nothing to the left with cards: it stays");
    }

    #[tokio::test]
    async fn a_carried_card_is_followed_to_its_new_lane() {
        let mut state = state();
        state.turn = 1;
        state.follow = Some("A-1".into());
        let moved = vec![issue("A-1", "3", "u1"), issue("A-2", "3", "u2"), issue("A-3", "1", "u2")];
        state.issues_arrived(1, Ok((moved, state.columns.clone())));
        assert_eq!(state.picked().map(|i| i.key), Some("A-1".into()));
        assert_eq!(state.cursor.0, 1, "in Done now");
        assert!(state.follow.is_none());
    }

    #[tokio::test]
    async fn an_older_answer_is_dropped_and_a_gone_person_stops_filtering() {
        let mut state = JiraState::new(vec![account("a.atlassian.net")]);
        state.turn = 2;
        state.assignee = "u9".into();
        assert_eq!(state.issues_arrived(1, Ok((vec![issue("OLD-1", "", "")], Vec::new()))), None);
        assert!(state.issues.is_empty(), "turn 1 is stale");
        state.issues_arrived(2, Ok((vec![issue("A-1", "", "u1")], Vec::new())));
        assert_eq!(state.issues.len(), 1);
        assert!(state.assignee.is_empty(), "nobody left with u9's issues");
        assert_eq!(state.issues_arrived(2, Err("HTTP 401".into())).as_deref(), Some("HTTP 401"));
    }

    #[tokio::test]
    async fn it_reads_again_when_asked_never_read_or_stale() {
        let mut state = JiraState::new(Vec::new());
        assert!(state.due(false), "never read");
        state.fetched_at = Some(Instant::now());
        assert!(!state.due(false));
        assert!(state.due(true));
        state.fetched_at = Instant::now().checked_sub(REFRESH_EVERY);
        assert!(state.due(false), "stale");
    }

    #[tokio::test]
    async fn boards_found_by_a_search_join_those_shown_each_once() {
        let mut picker = Picker { choices: Choices::Boards(None), filter: String::new(), selected: 0 };
        picker.add_boards(vec![AgileBoard { id: 1, name: "Bento".into() }]);
        picker.add_boards(vec![AgileBoard { id: 1, name: "Bento".into() }, AgileBoard { id: 2, name: "COMMS DEV".into() }]);
        assert_eq!(picker.rows().len(), 2);
        picker.filter = "comms".into();
        assert_eq!(picker.rows(), [(1, "COMMS DEV".to_string())]);
    }

    #[tokio::test]
    async fn the_rail_is_the_accounts() {
        let rail = state().rail();
        assert_eq!(rail.len(), 1);
        assert_eq!((rail[0].item.label.as_str(), rail[0].key.as_str()), ("me@x", "a.atlassian.net"));
    }
}
