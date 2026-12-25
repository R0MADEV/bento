//! The CLI's side of a pull request's CI passing or failing: it listens for
//! the daemon's `ci.turned` (decided by `bento_review::ci_turn`) and the bar
//! paints the latest for a while. Nothing is decided here; it is only worded.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use bento_review::ci_turn::{CiTurn, CiTurned};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::i18n::t;

/// How long the bar keeps the latest turn.
const SHOWN_FOR: Duration = Duration::from_secs(30);
/// How long to wait before asking again when the daemon is not there.
const RETRY_AFTER: Duration = Duration::from_secs(5);

fn latest() -> &'static Mutex<Option<(CiTurned, Instant)>> {
    static LATEST: std::sync::OnceLock<Mutex<Option<(CiTurned, Instant)>>> = std::sync::OnceLock::new();
    LATEST.get_or_init(Mutex::default)
}

/// Listens for CI turns for as long as the CLI runs, asking again after the
/// daemon restarts. Started once.
pub(super) fn follow() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        tokio::spawn(async {
            loop {
                let _ = listen().await;
                tokio::time::sleep(RETRY_AFTER).await;
            }
        });
    });
}

async fn listen() -> std::io::Result<()> {
    let stream = tokio::net::TcpStream::connect(crate::addr()).await?;
    let (read, mut write) = stream.into_split();
    let subscribe = serde_json::json!({ "id": "ci", "cmd": "ci.subscribe" });
    write.write_all(format!("{subscribe}\n").as_bytes()).await?;
    let mut lines = BufReader::new(read).lines();
    while let Some(line) = lines.next_line().await? {
        let Some(turned) = heard(&line) else { continue };
        keep(turned);
    }
    Ok(())
}

/// Wakes the screen on show, whatever it is waiting for: inside a terminal it
/// is only drawn again on a key or on output, so a turn would wait for those,
/// and so would its going away.
fn repaint() -> &'static tokio::sync::Notify {
    static REPAINT: std::sync::OnceLock<tokio::sync::Notify> = std::sync::OnceLock::new();
    REPAINT.get_or_init(tokio::sync::Notify::new)
}

/// Done when the bar has a turn to show or one to stop showing.
pub(super) async fn changed() {
    repaint().notified().await;
}

/// Keeps `turned` as just heard, as `listen` does, and has the screen drawn
/// now and again once it is no longer shown.
fn keep(turned: CiTurned) {
    if let Ok(mut latest) = latest().lock() {
        *latest = Some((turned, Instant::now()));
    }
    repaint().notify_one();
    let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
    runtime.spawn(async {
        tokio::time::sleep(SHOWN_FOR).await;
        repaint().notify_one();
    });
}

#[cfg(test)]
pub(super) fn heard_now(turned: CiTurned) {
    keep(turned);
}

/// The turn a line from the daemon tells, if it tells one.
fn heard(line: &str) -> Option<CiTurned> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let is_turn = value.get("event").and_then(serde_json::Value::as_str) == Some("ci.turned");
    if !is_turn {
        return None;
    }
    serde_json::from_value(value).ok()
}

fn still_shown(at: Instant, now: Instant) -> bool {
    now.saturating_duration_since(at) < SHOWN_FOR
}

fn words(turned: &CiTurned) -> String {
    let what = match turned.turn {
        CiTurn::Passed => t("el CI ha pasado"),
        CiTurn::Failed => t("el CI ha fallado"),
    };
    format!("PR #{}: {what} · {}", turned.number, turned.title)
}

/// What the bar shows now: the latest turn, worded, while it is recent.
pub(super) fn shown() -> Option<(String, CiTurn)> {
    let latest = latest().lock().ok()?;
    let (turned, at) = latest.as_ref()?;
    if !still_shown(*at, Instant::now()) {
        return None;
    }
    Some((words(turned), turned.turn))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(turn: CiTurn) -> CiTurned {
        CiTurned { path: "/r/task".into(), number: 402, title: "Rebranding".into(), url: "https://github.test/pr".into(), turn }
    }

    #[test]
    fn a_turn_is_heard_from_the_daemons_event_line() {
        let line = r#"{"event":"ci.turned","path":"/r/task","number":402,"title":"Rebranding","url":"https://github.test/pr","turn":"failed"}"#;
        assert_eq!(heard(line), Some(turned(CiTurn::Failed)));
    }

    #[test]
    fn other_lines_are_not_a_turn() {
        assert_eq!(heard(r#"{"id":"1","ok":true,"data":{}}"#), None);
        assert_eq!(heard(r#"{"event":"shared.changed","what":"task-repos"}"#), None);
        assert_eq!(heard("not json"), None);
    }

    #[test]
    fn a_turn_is_worded_by_its_number_and_title() {
        assert_eq!(words(&turned(CiTurn::Passed)), "PR #402: el CI ha pasado · Rebranding");
        assert_eq!(words(&turned(CiTurn::Failed)), "PR #402: el CI ha fallado · Rebranding");
    }

    #[test]
    fn a_turn_is_shown_for_a_while_and_then_not() {
        let at = Instant::now();
        assert!(still_shown(at, at + Duration::from_secs(5)));
        assert!(!still_shown(at, at + SHOWN_FOR + Duration::from_secs(1)));
    }
}
