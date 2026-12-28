//! Where a finished review is kept so it can be reopened, resumed with a
//! follow-up question, or listed as history. One store on disk for the
//! desktop app, the phone and the CLI: they used to keep separate ones — the
//! desktop in the browser's localStorage — so a review run in one was
//! invisible to the others.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Checkpoint {
    pub cwd: String,
    /// The ref this review is filed under: the base branch when reviewing the
    /// working tree (daemon, CLI, phone), the reviewed branch when reviewing
    /// a branch (desktop). It is the key, together with `cwd`.
    pub base: String,
    pub content: String,
    pub saved_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_agent: Option<String>,
    /// The branch that was reviewed, when it isn't the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The commit the review was made against, so a stale one can be spotted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Which run this is. Stable across the saves one review makes as it goes,
    /// and different between runs — without it a second review of the same
    /// branch overwrote the first, taking its report and its resumable
    /// session with it. Absent on checkpoints written before this existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// Which project it reviewed (`store::place`), so it is still this
    /// project's after the repo is moved or cloned again somewhere else, where
    /// `cwd` no longer is. Absent on checkpoints written before this existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

/// Whether `cp` is a review of the folder `cwd`, whose place is `here`: by
/// the project it was filed for, else, saved before that, by its folder.
fn is_of(cp: &Checkpoint, cwd: &str, here: &str) -> bool {
    match cp.project.as_deref() {
        Some(project) => project == here,
        None => cp.cwd == cwd,
    }
}

/// `cp` as found from `cwd`: in the folder it is in now, so what is done
/// with it next — counting whether it moved on, filing an answer — happens there.
fn found_in(cp: Checkpoint, cwd: &str) -> Checkpoint {
    Checkpoint { cwd: cwd.to_string(), ..cp }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CheckpointMeta {
    pub base: String,
    pub saved_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Which run this entry is, so a client can ask for this one rather than
    /// "the latest for this branch". None on entries saved before runs were
    /// told apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// Whether it can still be asked a follow-up question — the verifier's
    /// session. Listing an entry that cannot be resumed as if it could is
    /// worse than saying so.
    pub resumable: bool,
    /// Whether the ref moved on since the review was made. The commit is
    /// stamped on every checkpoint for exactly this; comparing it here means
    /// the three clients say it the same way instead of each deciding.
    #[serde(default)]
    pub stale: bool,
    /// What it is about (`about_of`), as every client names it.
    #[serde(default)]
    pub about: String,
}

fn checkpoints_dir() -> Option<PathBuf> {
    let dir = crate::store::store_dir("review-checkpoints")?;
    static FILED: std::sync::Once = std::sync::Once::new();
    FILED.call_once(|| file_by_project_in(&dir));
    Some(dir)
}

/// Files every review saved before they were filed by project under its
/// project, while its folder is still there to say which one that is: so
/// moving the repo afterwards loses none of them.
fn file_by_project_in(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        let Ok(cp) = serde_json::from_str::<Checkpoint>(&raw) else { continue };
        let is_to_file = cp.project.is_none() && std::path::Path::new(&cp.cwd).is_dir();
        if !is_to_file {
            continue;
        }
        let cp = Checkpoint { project: Some(crate::store::place(&cp.cwd)), ..cp };
        let Some(filed) = path_in(dir, &cp) else { continue };
        let Ok(raw) = serde_json::to_string(&cp) else { continue };
        let is_written = std::fs::write(&filed, raw).is_ok();
        if is_written && filed != path {
            let _ = std::fs::remove_file(&path);
        }
    }
}

pub fn checkpoint_path(cwd: &str, base: &str) -> Option<PathBuf> {
    checkpoints_dir().map(|dir| crate::store::entry_path(&dir, cwd, base))
}

/// Where a checkpoint belongs. Runs get their own file; one without a
/// `run_id` keeps the old `cwd:base` location so it stays findable.
pub fn checkpoint_path_for(cp: &Checkpoint) -> Option<PathBuf> {
    path_in(&checkpoints_dir()?, cp)
}

fn path_in(dir: &std::path::Path, cp: &Checkpoint) -> Option<PathBuf> {
    let key = match &cp.run_id {
        Some(run) => format!("{}:{run}", cp.base),
        None => cp.base.clone(),
    };
    Some(crate::store::entry_path(dir, &cp.cwd, &key))
}

/// All saved checkpoints for `cwd` (one per base branch reviewed), newest
/// first — shared by the HTTP list handler and the daemon's IPC socket
/// (`review.checkpoints`, for the TUI's history view).
pub fn list_checkpoint_metas(cwd: &str) -> Vec<CheckpointMeta> {
    let Some(dir) = checkpoints_dir() else { return Vec::new() };
    if !dir.exists() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    // One `rev-parse` per branch, not per review: a project with twenty reviews
    // of the same branch resolves them all with one call.
    let mut heads: std::collections::HashMap<String, Option<String>> = std::collections::HashMap::new();
    let mut metas: Vec<CheckpointMeta> = Vec::new();
    let here = crate::store::place(cwd);
    for cp in checkpoints_in(entries) {
        if !is_of(&cp, cwd, &here) {
            continue;
        }
        let reference = about_of(&cp);
        let head = heads
            .entry(reference.clone())
            .or_insert_with(|| head_of(cwd, &reference))
            .clone();
        metas.push(CheckpointMeta {
            stale: is_stale(cp.commit.as_deref(), head.as_deref()),
            about: reference,
            base: cp.base,
            saved_at: cp.saved_at,
            branch: cp.branch,
            resumable: cp.session_id.is_some(),
            run_id: cp.run_id,
        });
    }
    metas.sort_by(|a, b| time_key(&b.saved_at).cmp(&time_key(&a.saved_at)));
    metas
}

/// Whether the branch `cp` reviewed moved on since: what the listing says
/// of each, for a client that opened one review.
pub fn moved_on(cp: &Checkpoint) -> bool {
    moved_on_since(&cp.cwd, &about_of(cp), cp.commit.as_deref())
}

/// Whether `reference` in `cwd` moved on from the `commit` a review was made
/// against: `moved_on` for a client that holds only those.
pub fn moved_on_since(cwd: &str, reference: &str, commit: Option<&str>) -> bool {
    is_stale(commit, head_of(cwd, reference).as_deref())
}

/// What a saved review is about: the branch it reviewed, else the ref it is
/// filed under. What every client names it by.
pub fn about_of(cp: &Checkpoint) -> String {
    let branch = cp.branch.as_deref().filter(|branch| !branch.is_empty());
    branch.unwrap_or(&cp.base).to_string()
}

/// Where a branch is now, or `None` if it can't be known.
fn head_of(cwd: &str, reference: &str) -> Option<String> {
    crate::vcs::git_cmd(cwd, &["rev-parse", reference])
        .ok()
        .map(|sha| sha.trim().to_string())
        .filter(|sha| !sha.is_empty())
}

/// Whether the code moved since the review was made. Without both shas nothing
/// is claimed: failing to read one is no proof that something changed.
fn is_stale(saved: Option<&str>, head: Option<&str>) -> bool {
    matches!((saved, head), (Some(saved), Some(head)) if saved != head)
}

/// A `saved_at` that sorts by time rather than by byte. The daemon stamps
/// whole seconds (`…:51Z`), the phone milliseconds (`…:51.123Z`), and as plain
/// text the millisecond one loses because `.` sits below `Z` — so the older
/// review came out on top.
fn time_key(saved_at: &str) -> String {
    match saved_at.strip_suffix('Z') {
        Some(rest) if !rest.contains('.') => format!("{rest}.000Z"),
        _ => saved_at.to_string(),
    }
}

/// The newest checkpoint about `ref_name` in `dir`, whichever run it belongs
/// to. Every file has to be read: the name is a hash of the run, so the run
/// ids of a branch cannot be worked out from the directory listing.
///
/// A review is about the ref it is filed under *and* the branch it names: the
/// desktop files a review of `feat/x` under `feat/x`, while the CLI and the
/// phone file the same review under the base it was compared against and put
/// `feat/x` in `branch`. Matching only the key is what kept each client from
/// ever seeing the other's reviews.
/// Whether `cp` is a review of `branch`: by the branch it reviewed, through
/// its remote too; only one saved before that was stamped goes by its key.
/// By the key alone, a review of `feat/x` against `main` answered for `main`.
fn reviews(cp: &Checkpoint, branch: &str) -> bool {
    match cp.branch.as_deref() {
        Some(reviewed) => crate::branches::same_branch(reviewed, branch),
        None => cp.base == branch,
    }
}

fn latest_in(dir: &std::path::Path, cwd: &str, ref_name: &str) -> Option<Checkpoint> {
    // On a tie the later one wins, as `max_by_key` did.
    let mut latest: Option<(String, Checkpoint)> = None;
    let here = crate::store::place(cwd);
    for cp in saved_in(dir) {
        let is_this_review = is_of(&cp, cwd, &here) && reviews(&cp, ref_name);
        if !is_this_review {
            continue;
        }
        let key = time_key(&cp.saved_at);
        let is_older = latest.as_ref().is_some_and(|(best, _)| key < *best);
        if is_older {
            continue;
        }
        latest = Some((key, cp));
    }
    latest.map(|(_, cp)| found_in(cp, cwd))
}

/// The saved checkpoint to reopen for `(cwd, base)`: the one filed under that
/// pair, or else the most recent run of it.
///
/// The fallback is the whole point. Every client now stamps a run id, so
/// nothing is written to the plain `cwd:base` path any more — and the desktop,
/// which has no history view to pick a run from, could no longer find a single
/// review it had saved.
pub fn get_checkpoint(cwd: &str, base: &str) -> Option<Checkpoint> {
    let path = checkpoint_path(cwd, base)?;
    if let Some(cp) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Checkpoint>(&raw).ok())
    {
        return Some(found_in(cp, cwd));
    }
    latest_in(&checkpoints_dir()?, cwd, base)
}

/// A new run's id: the time in milliseconds, as every client named runs.
pub fn new_run_id() -> String {
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("{millis}")
}

/// What starts a question in the conversation kept under a review.
pub const QUESTION: &str = "**Pregunta:** ";

/// A review's text with a question and its answer after it: the
/// conversation every client shows under the report.
pub fn with_answer(content: &str, question: &str, answer: &str) -> String {
    format!("{content}\n\n---\n\n{QUESTION}{question}\n\n{answer}")
}

/// Whether a review was asked about, so a client opens it on its last
/// answer rather than at the top of the report.
pub fn has_conversation(content: &str) -> bool {
    content.contains(QUESTION)
}

/// Files a question and its answer under the review they are about, so
/// reopening it, on any client, brings the conversation back.
pub fn file_answer(cp: &Checkpoint, question: &str, answer: &str) -> Result<(), String> {
    let answered = Checkpoint { content: with_answer(&cp.content, question, answer), saved_at: now_iso8601(), ..cp.clone() };
    save_checkpoint(&answered)
}

/// The newest review of `branch` (none: the checked-out one, the working
/// tree), for a client that has no run to name.
pub fn of_branch(cwd: &str, branch: Option<&str>) -> Option<Checkpoint> {
    get_checkpoint(cwd, &crate::branches::reviewed(cwd, branch)?)
}

/// The review a question is about: the run on screen, or with none named
/// the newest of `base`.
pub fn for_question(cwd: &str, branch: Option<&str>, run_id: Option<&str>) -> Option<Checkpoint> {
    match run_id {
        Some(_) => for_question_in(&checkpoints_dir()?, cwd, "", run_id),
        None => of_branch(cwd, branch),
    }
}

fn for_question_in(dir: &std::path::Path, cwd: &str, base: &str, run_id: Option<&str>) -> Option<Checkpoint> {
    let Some(run) = run_id else { return latest_in(dir, cwd, base) };
    let here = crate::store::place(cwd);
    let found = saved_in(dir).into_iter().find(|cp| is_of(cp, cwd, &here) && cp.run_id.as_deref() == Some(run));
    found.map(|cp| found_in(cp, cwd))
}

/// Every checkpoint readable in `dir`.
fn saved_in(dir: &std::path::Path) -> Vec<Checkpoint> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    checkpoints_in(entries)
}

/// The `.json` entries that read and parse as a checkpoint; the rest are
/// skipped.
fn checkpoints_in(entries: std::fs::ReadDir) -> Vec<Checkpoint> {
    let mut checkpoints = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_json = path.extension().and_then(|x| x.to_str()) == Some("json");
        if !is_json {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        let Ok(cp) = serde_json::from_str::<Checkpoint>(&raw) else { continue };
        checkpoints.push(cp);
    }
    checkpoints
}

/// One specific run, for a client picking from the history rather than
/// reopening whatever was last.
pub fn get_run(cwd: &str, base: &str, run_id: &str) -> Option<Checkpoint> {
    let dir = checkpoints_dir()?;
    let path = crate::store::entry_path(&dir, cwd, &format!("{base}:{run_id}"));
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<Checkpoint>(&raw).ok().map(|cp| found_in(cp, cwd))
}

/// Writes `cp` to its checkpoint file — shared by the HTTP `PUT
/// /api/review/checkpoint` handler (the web panel saves incrementally as
/// batches complete) and the daemon's IPC socket (`review.checkpoint_save`,
/// called once after a `review.run` finishes so `review.ask` has something
/// to resume).
///
/// Both of those clients save without saying which branch or which commit they
/// reviewed — a browser and a socket message have no git to ask. Stamping it
/// here, where the cwd is known, is what keeps a reopened review able to say
/// whether the code moved under it. What the caller already knew wins.
pub fn save_checkpoint(cp: &Checkpoint) -> Result<(), String> {
    let dir = checkpoints_dir().ok_or_else(|| "no home dir".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let cp = stamped(cp);
    let path = checkpoint_path_for(&cp).ok_or_else(|| "bad checkpoint path".to_string())?;
    let raw = serde_json::to_string(&cp).map_err(|e| e.to_string())?;
    std::fs::write(path, raw).map_err(|e| e.to_string())
}

/// `cp` with whatever metadata it is missing filled in from its repo.
/// Filed under the branch it reviewed, whatever it was compared against:
/// every client files it so, and finds it by that branch.
fn stamped(cp: &Checkpoint) -> Checkpoint {
    let is_already_stamped = cp.branch.is_some() && cp.commit.is_some();
    let (branch, commit) = match is_already_stamped {
        true => (cp.branch.clone(), cp.commit.clone()),
        false => reviewed_at(&cp.cwd, cp.branch.clone()),
    };
    let base = branch.clone().unwrap_or_else(|| cp.base.clone());
    let project = Some(crate::store::place(&cp.cwd));
    Checkpoint { base, branch, commit: cp.commit.clone().or(commit), project, ..cp.clone() }
}

pub use crate::timestamp::now_iso8601;

/// What a review was made against: the branch reviewed and the sha at that
/// moment. The desktop already sends both; the daemon's clients (CLI, phone,
/// web) don't, and a checkpoint saved without them reopens with no way to tell
/// whether the code moved under it.
///
/// Best effort by design: a directory that isn't a repo, or a detached HEAD,
/// stamps nothing rather than losing the review over metadata.
pub fn reviewed_at(cwd: &str, branch: Option<String>) -> (Option<String>, Option<String>) {
    let branch = branch.or_else(|| crate::vcs::current_branch(cwd).ok());
    let commit = crate::vcs::git_cmd(cwd, &["rev-parse", "HEAD"])
        .ok()
        .map(|sha| sha.trim().to_string())
        .filter(|sha| !sha.is_empty());
    (branch, commit)
}

/// Deletes the report filed for review `run_id` of `cwd`, under whatever ref
/// it was filed. True when there was one.
pub fn delete_run(cwd: &str, run_id: &str) -> Result<bool, String> {
    let dir = checkpoints_dir().ok_or_else(|| "bad checkpoint path".to_string())?;
    delete_run_in(&dir, cwd, run_id)
}

fn delete_run_in(dir: &std::path::Path, cwd: &str, run_id: &str) -> Result<bool, String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Ok(false) };
    let here = crate::store::place(cwd);
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        let Ok(cp) = serde_json::from_str::<Checkpoint>(&raw) else { continue };
        let is_it = is_of(&cp, cwd, &here) && cp.run_id.as_deref() == Some(run_id);
        if !is_it {
            continue;
        }
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        return Ok(true);
    }
    Ok(false)
}

/// Removes one saved review: the run named, or the runless entry when none is.
///
/// The run id is what makes this reach anything at all today. Without it only
/// the old `cwd:base` path was ever removed, so deleting a review from the
/// history left its file exactly where it was and the entry came back on the
/// next listing.
///
/// Shared by the HTTP delete handler and the daemon's IPC socket
/// (`review.checkpoint_delete`).
pub fn delete_checkpoint(cwd: &str, base: &str, run_id: Option<&str>) -> Result<(), String> {
    let key = match run_id {
        Some(run) => format!("{base}:{run}"),
        None => base.to_string(),
    };
    let dir = checkpoints_dir().ok_or_else(|| "bad checkpoint path".to_string())?;
    std::fs::remove_file(crate::store::entry_path(&dir, cwd, &key)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_review_is_about_the_branch_it_reviewed_else_the_ref_it_is_filed_under() {
        let cp = |branch: Option<&str>| Checkpoint {
            cwd: "/r".into(), base: "main".into(), content: String::new(), saved_at: String::new(),
            session_id: None, session_agent: None, branch: branch.map(Into::into), commit: None, run_id: None, project: None,
        };
        assert_eq!(about_of(&cp(Some("feat/x"))), "feat/x");
        assert_eq!(about_of(&cp(None)), "main");
        assert_eq!(about_of(&cp(Some(""))), "main", "an empty branch names nothing");
    }

    /// "Delete the report" of a review in a terminal: only its own filed
    /// report goes, whatever ref it was filed under; the others stay.
    #[test]
    fn a_review_s_report_is_deleted_by_its_run_and_only_it() {
        let dir = std::env::temp_dir().join(format!("bento-cp-delete-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cp = |run: &str| serde_json::json!({ "cwd": "/r", "base": "main", "content": "x", "saved_at": "", "run_id": run }).to_string();
        std::fs::write(dir.join("a.json"), cp("7")).unwrap();
        std::fs::write(dir.join("b.json"), cp("8")).unwrap();

        assert!(delete_run_in(&dir, "/r", "7").unwrap());
        assert!(!dir.join("a.json").exists());
        assert!(dir.join("b.json").exists(), "another review's report stays");
        assert!(!delete_run_in(&dir, "/r", "7").unwrap(), "nothing left to delete");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_checkpoint_written_before_branch_and_commit_existed_still_loads() {
        let old = r#"{"cwd":"/repo","base":"main","content":"informe","saved_at":"2026-08-21T21:29:52Z"}"#;
        let cp: Checkpoint = serde_json::from_str(old).expect("debe leer el formato anterior");
        assert_eq!(cp.base, "main");
        assert!(cp.branch.is_none());
        assert!(cp.commit.is_none());
    }

    #[test]
    fn the_key_is_stable_for_the_same_cwd_and_ref() {
        assert_eq!(checkpoint_path("/repo", "main"), checkpoint_path("/repo", "main"));
        assert_ne!(checkpoint_path("/repo", "main"), checkpoint_path("/repo", "feat/x"));
        assert_ne!(checkpoint_path("/repo", "main"), checkpoint_path("/otro", "main"));
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;

    fn checkpoint(base: &str, run: Option<&str>, saved: &str) -> Checkpoint {
        Checkpoint {
            cwd: "/repo".into(),
            base: base.into(),
            content: format!("informe {saved}"),
            saved_at: saved.into(),
            session_id: Some(format!("sess-{saved}")),
            session_agent: Some("opencode".into()),
            branch: None,
            commit: None,
            run_id: run.map(String::from),
            project: None,
        }
    }

    #[test]
    fn two_reviews_of_the_same_branch_do_not_overwrite_each_other() {
        // Filed under cwd+base alone, a second review of `main` replaced the
        // first — its report and, worse, the session you could still ask.
        let first = checkpoint_path_for(&checkpoint("main", Some("run-1"), "2026-08-27T09:00:00Z"));
        let second = checkpoint_path_for(&checkpoint("main", Some("run-2"), "2026-08-27T10:00:00Z"));

        assert_ne!(first, second);
    }

    #[test]
    fn saving_the_same_review_twice_keeps_one_file() {
        // The web panel saves after every stage; those are the same review and
        // must land on the same file, or a run would leave one entry per stage.
        let early = checkpoint_path_for(&checkpoint("main", Some("run-1"), "2026-08-27T09:00:00Z"));
        let late = checkpoint_path_for(&checkpoint("main", Some("run-1"), "2026-08-27T09:05:00Z"));

        assert_eq!(early, late);
    }

    #[test]
    fn a_checkpoint_without_a_run_id_keeps_its_old_location() {
        // Saved by an older client, or by one that does not track runs: it
        // still has to be found where it has always been.
        let legacy = checkpoint_path_for(&checkpoint("main", None, "2026-08-27T09:00:00Z"));

        assert_eq!(legacy, checkpoint_path("/repo", "main"));
    }
}

#[cfg(test)]
mod reopen_tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("bento-reopen-{name}-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &std::path::Path, cwd: &str, base: &str, run: Option<&str>, saved: &str) {
        let cp = Checkpoint {
            cwd: cwd.into(),
            base: base.into(),
            content: format!("report {saved}"),
            saved_at: saved.into(),
            session_id: None,
            session_agent: None,
            branch: None,
            commit: None,
            run_id: run.map(String::from),
            project: None,
        };
        let key = match run {
            Some(run) => format!("{base}:{run}"),
            None => base.to_string(),
        };
        let path = crate::store::entry_path(dir, cwd, &key);
        std::fs::write(path, serde_json::to_string(&cp).unwrap()).unwrap();
    }

    #[test]
    fn reopening_finds_the_newest_run_when_there_is_no_legacy_file() {
        // The desktop always sends a run id, so it never writes the legacy
        // path — and asking for `(cwd, base)` found nothing at all. It saved
        // reviews it could not reopen.
        let dir = temp_dir("newest");
        write(&dir, "/repo", "main", Some("run-1"), "2026-08-27T09:00:00Z");
        write(&dir, "/repo", "main", Some("run-2"), "2026-08-27T11:00:00Z");
        write(&dir, "/repo", "main", Some("run-0"), "2026-08-27T08:00:00Z");

        let found = latest_in(&dir, "/repo", "main").expect("some run of that branch");
        assert_eq!(found.run_id.as_deref(), Some("run-2"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn milliseconds_and_whole_seconds_still_order_by_time() {
        // The daemon stamps whole seconds, the phone milliseconds. Compared as
        // plain text `…:20Z` beats `…:20.500Z`, because `.` sorts below `Z` —
        // so the older one won.
        let dir = temp_dir("mixed");
        write(&dir, "/repo", "main", Some("segundos"), "2026-08-27T09:00:20Z");
        write(&dir, "/repo", "main", Some("milis"), "2026-08-27T09:00:20.500Z");

        assert_eq!(latest_in(&dir, "/repo", "main").unwrap().run_id.as_deref(), Some("milis"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_question_goes_to_the_review_it_is_about() {
        // It read the plain `cwd:base` file: one left by an old client months
        // ago, not the review on screen, whose session was never resumed.
        let dir = temp_dir("question");
        write(&dir, "/repo", "main", None, "2026-08-21T21:48:38Z");
        write(&dir, "/repo", "main", Some("run-1"), "2026-12-04T19:53:39Z");
        write(&dir, "/repo", "main", Some("run-2"), "2026-12-04T20:32:40Z");

        let asked = |base: &str, run: Option<&str>| for_question_in(&dir, "/repo", base, run).and_then(|cp| cp.run_id);
        assert_eq!(asked("main", Some("run-1")), Some("run-1".into()), "the one asked about");
        assert_eq!(asked("origin/main", Some("run-1")), Some("run-1".into()), "its run, whatever the base is called now");
        assert_eq!(asked("main", None), Some("run-2".into()), "with no run, the newest, not the old file");
        assert_eq!(asked("main", Some("gone")), None, "never another review in its place");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_review_is_found_by_the_branch_it_reviewed_not_by_what_it_was_compared_with() {
        let dir = temp_dir("reviewed-branch");
        let mut cp: Checkpoint = serde_json::from_str(r#"{"cwd":"/repo","base":"main","content":"x","saved_at":"2026-12-01T10:00:00Z","branch":"feat/x","run_id":"r1"}"#).unwrap();
        std::fs::write(crate::store::entry_path(&dir, "/repo", "main:r1"), serde_json::to_string(&cp).unwrap()).unwrap();
        assert_eq!(latest_in(&dir, "/repo", "feat/x").and_then(|cp| cp.run_id), Some("r1".into()));
        assert_eq!(latest_in(&dir, "/repo", "origin/feat/x").and_then(|cp| cp.run_id), Some("r1".into()), "through its remote");
        assert!(latest_in(&dir, "/repo", "main").is_none(), "not a review of main");
        cp.branch = None;
        std::fs::write(crate::store::entry_path(&dir, "/repo", "main:r1"), serde_json::to_string(&cp).unwrap()).unwrap();
        assert!(latest_in(&dir, "/repo", "main").is_some(), "one saved unstamped goes by its key");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_answer_follows_its_question_under_the_report() {
        let content = with_answer("informe", "¿y esto?", "porque sí");
        assert_eq!(content, "informe\n\n---\n\n**Pregunta:** ¿y esto?\n\nporque sí");
        assert!(has_conversation(&content));
        assert!(!has_conversation("informe"));
    }

    #[test]
    fn another_project_or_another_branch_is_not_picked_up() {
        let dir = temp_dir("scope");
        write(&dir, "/repo", "main", Some("mine"), "2026-08-27T09:00:00Z");
        write(&dir, "/otro", "main", Some("otro-repo"), "2026-08-27T23:00:00Z");
        write(&dir, "/repo", "feat/x", Some("otra-rama"), "2026-08-27T23:00:00Z");

        assert_eq!(latest_in(&dir, "/repo", "main").unwrap().run_id.as_deref(), Some("mine"));
        assert!(latest_in(&dir, "/repo", "sin-reviews").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod stamp_tests {
    use super::*;
    use crate::test_support::{repo, run};

    #[test]
    fn stamps_the_branch_and_the_sha_the_review_was_made_at() {
        let git = repo("stamp");
        let cwd = git.0.to_string_lossy().to_string();
        std::fs::write(git.0.join("a.txt"), "uno").unwrap();
        run(&git.0, &["add", "."]);
        run(&git.0, &["commit", "-qm", "uno"]);
        run(&git.0, &["checkout", "-qb", "feat/x"]);

        let (branch, commit) = reviewed_at(&cwd, None);

        assert_eq!(branch.as_deref(), Some("feat/x"));
        let head = run(&git.0, &["rev-parse", "HEAD"]).trim().to_string();
        assert_eq!(commit, Some(head));
    }

    #[test]
    fn the_branch_the_client_names_wins_over_the_checked_out_one() {
        let git = repo("stamp-named");
        let cwd = git.0.to_string_lossy().to_string();
        std::fs::write(git.0.join("a.txt"), "uno").unwrap();
        run(&git.0, &["add", "."]);
        run(&git.0, &["commit", "-qm", "uno"]);

        let (branch, _) = reviewed_at(&cwd, Some("feat/desde-el-movil".into()));

        assert_eq!(branch.as_deref(), Some("feat/desde-el-movil"));
    }

    #[test]
    fn a_directory_that_is_not_a_repo_stamps_nothing_instead_of_failing() {
        let dir = std::env::temp_dir().join(format!("bento-stamp-plain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let (branch, commit) = reviewed_at(&dir.to_string_lossy(), None);

        assert!(branch.is_none());
        assert!(commit.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn reopen_tests_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bento-cp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_review_is_found_from_another_clone_of_its_project_and_an_old_one_is_filed_by_it() {
        use crate::test_support::{repo, run};
        let first = repo("cp-first");
        run(&first.0, &["remote", "add", "origin", "git@github.com:irontec/ivozprovider.git"]);
        let second = repo("cp-second");
        run(&second.0, &["remote", "add", "origin", "https://github.com/Irontec/ivozprovider"]);
        let (first_path, second_path) = (first.0.to_str().unwrap(), second.0.to_str().unwrap());
        let dir = reopen_tests_dir("clones");
        let legacy = dir.join(format!("{}.json", crate::store::fnv1a(&format!("{first_path}:main:run-1"))));
        let old = Checkpoint {
            cwd: first_path.into(), base: "main".into(), content: "report".into(), saved_at: "2026-12-01T00:00:00Z".into(),
            session_id: None, session_agent: None, branch: None, commit: None, run_id: Some("run-1".into()), project: None,
        };
        std::fs::write(&legacy, serde_json::to_string(&old).unwrap()).unwrap();

        file_by_project_in(&dir);
        assert!(!legacy.exists(), "filed again under its project");
        let found = for_question_in(&dir, second_path, "", Some("run-1")).expect("the other clone finds it");
        assert_eq!(found.cwd, second_path, "and works on it where it is now");
        assert_eq!(found.project.as_deref(), Some("github.com/irontec/ivozprovider"));
        assert_eq!(latest_in(&dir, second_path, "main").map(|cp| cp.content).as_deref(), Some("report"));
        assert!(delete_run_in(&dir, second_path, "run-1").unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
