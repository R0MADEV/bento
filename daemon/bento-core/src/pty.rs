use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use sysinfo::{Pid, ProcessRefreshKind, System, UpdateKind};
use tokio::sync::broadcast;

use crate::output::{drain_utf8, push_scrollback};
#[cfg(unix)]
mod handoff;
mod naming;
mod activity_of;
mod replay;
mod scope;
mod sizes;
pub use sizes::size_client;
use sizes::bounded;
pub use scope::{belongs, task_scope};
use naming::{default_title, is_foreign_session_var, next_free_id};
#[cfg(unix)]
pub use handoff::{keep_across_exec, set_cloexec, HandedTerminal, Handoff};
use crate::process_tree::{group_leader, terminate_process_tree};

/// How to open a PTY. If `command` is set it is run directly (argv); otherwise
/// the user's login shell (or `shell`) is started interactively.
#[derive(Default, Clone)]
pub struct OpenOptions {
    /// Caller-provided id. When set it is used verbatim (so the Tauri app and the
    /// CLI can address the same terminal by the same id); otherwise one is generated.
    pub id: Option<String>,
    pub shell: Option<String>,
    pub command: Option<Vec<String>>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    pub rows: u16,
    pub cols: u16,
    pub title: Option<String>,
    /// What the terminal belongs to, when it is not a general one: a task's
    /// docked terminal is `task_scope(<worktree>)`. Clients list a terminal
    /// with a scope only where it belongs, never in their general lists.
    pub scope: Option<String>,
}

/// A moment in a terminal's life: a chunk of output, or the process exiting.
#[derive(Clone, Debug)]
pub enum PtyEvent {
    Output(String),
    Exit(Option<i32>),
    TitleChanged(String),
    /// The terminal changed size: every client draws it at this one.
    Resized { rows: u16, cols: u16 },
}

/// Public metadata about an open terminal.
#[derive(Clone, Debug)]
pub struct PtyInfo {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub scope: Option<String>,
}

/// The process a terminal is running in the foreground.
#[derive(Clone, Debug)]
pub struct ForegroundProcess {
    pub pid: u32,
    pub argv: Vec<String>,
    pub env: Vec<String>,
    pub cwd: Option<String>,
}

struct Instance {
    /// Its own lock: a write the program does not read blocks once its
    /// input queue is full, and must not hold the other terminals up.
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Box<dyn portable_pty::MasterPty + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    tx: broadcast::Sender<PtyEvent>,
    // Recent output, replayed to a client that (re)attaches so it isn't blank.
    scrollback: Arc<Mutex<Vec<u8>>>,
    /// The modes the program has on (mouse, alternate screen…): the replay alone
    /// rarely still holds the switch, so a late client is told separately.
    modes: Arc<Mutex<crate::modes::Modes>>,
    /// The screen as it is, for a late client of a full-screen program.
    screen: Arc<Mutex<crate::screen_state::ScreenState>>,
    /// Clients that ack what they paint; the reader waits on the slowest.
    flow: Arc<crate::flow::FlowControl>,
    /// Working, waiting or idle, and whether it calls for the user.
    activity: Arc<Mutex<crate::activity::ActivityState>>,
    title: String,
    cwd: String,
    scope: Option<String>,
    /// (rows, cols). One size for every client: the last one to ask sets it.
    size: (u16, u16),
    /// What each client asked for, to give the size back when one goes.
    wishes: sizes::SizeWishes,
}

/// What a running terminal is made of, before the manager takes it in
/// (`PtyManager::start`).
struct Parts {
    writer: Box<dyn Write + Send>,
    reader: Box<dyn Read + Send>,
    master: Box<dyn portable_pty::MasterPty + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    title: String,
    cwd: String,
    scope: Option<String>,
    size: (u16, u16),
    /// Output it showed before coming here (a handed-over terminal's).
    seen: Vec<u8>,
}

/// Manages the lifetime of every PTY. Cheap to clone (shared internally).
#[derive(Clone, Default)]
pub struct PtyManager {
    instances: Arc<Mutex<HashMap<String, Instance>>>,
    counter: Arc<AtomicU64>,
}

/// The largest terminal there is: a bigger size (a client's bug, or anything
/// on the local socket) made the screen model reserve billions of cells.
pub const MAX_ROWS: u16 = 1000;
pub const MAX_COLS: u16 = 1000;

// Bounded so a slow subscriber can't grow memory without limit; a lagging
// subscriber loses the oldest output (RecvError::Lagged) rather than blocking.
const OUTPUT_BUFFER: usize = 2048;

impl PtyManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Open a PTY, spawn its process, and start streaming its output to
    /// subscribers. Returns `(id, reattached)`: if `opts.id` names a terminal that
    /// is already open it is returned as-is (`reattached = true`) without spawning
    /// again — the caller must then NOT replay a launch command onto it.
    pub fn set_title(&self, id: &str, title: &str) {
        let tx = {
            let mut guard = self.instances.lock().unwrap();
            if let Some(instance) = guard.get_mut(id) {
                instance.title = title.to_string();
                Some(instance.tx.clone())
            } else {
                None
            }
        };
        if let Some(tx) = tx {
            let _ = tx.send(PtyEvent::TitleChanged(title.to_string()));
        }
    }

    // A terminal asked for by the id of one still open is that one, renamed
    // when a title is given.
    fn reattach(&self, opts: &OpenOptions) -> Option<String> {
        let id = opts.id.as_deref()?;
        if id.is_empty() {
            return None;
        }
        let mut guard = self.instances.lock().unwrap();
        let instance = guard.get_mut(id)?;
        let Some(title) = &opts.title else { return Some(id.to_string()) };
        instance.title = title.clone();
        Some(id.to_string())
    }

    pub fn open(&self, opts: OpenOptions) -> Result<(String, bool), String> {
        if let Some(id) = self.reattach(&opts) {
            return Ok((id, true));
        }
        let rows = if opts.rows == 0 { 24 } else { opts.rows };
        let cols = if opts.cols == 0 { 80 } else { opts.cols };
        let (rows, cols) = bounded((rows, cols));
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| e.to_string())?;

        let mut cmd = match opts.command.as_ref().filter(|c| !c.is_empty()) {
            Some(argv) => {
                let mut c = CommandBuilder::new(&argv[0]);
                for arg in &argv[1..] {
                    c.arg(arg);
                }
                c
            }
            None => {
                let shell = opts
                    .shell
                    .clone()
                    .or_else(|| std::env::var("SHELL").ok())
                    .unwrap_or_else(default_shell);
                let mut c = CommandBuilder::new(&shell);
                if !cfg!(windows) {
                    c.arg("-l");
                }
                c
            }
        };
        cmd.env("TERM", "xterm-256color");
        for (key, _) in std::env::vars().filter(|(key, _)| is_foreign_session_var(key)) {
            cmd.env_remove(key);
        }
        for (key, value) in &opts.env {
            cmd.env(key, value);
        }
        let start_dir = opts
            .cwd
            .clone()
            .map(|d| match d.strip_prefix("~/") {
                Some(rest) => dirs_home().map(|home| format!("{home}/{rest}")).unwrap_or(d),
                None => d,
            })
            .filter(|d| !d.is_empty() && std::path::Path::new(d).is_dir())
            .or_else(dirs_home);
        if let Some(dir) = start_dir.as_ref() {
            cmd.cwd(dir);
        }

        let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;

        let id = opts
            .id
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| next_free_id(&self.counter, |id| self.instances.lock().unwrap().contains_key(id)));
        let cwd = start_dir.unwrap_or_default();
        let title = default_title(opts.title, &cwd, &id);
        let parts = Parts { writer, reader, master: pair.master, child, title, cwd, scope: opts.scope, size: (rows, cols), seen: Vec::new() };
        // Lost a race with a concurrent open of the same id: the first is kept.
        let reattached = !self.start(id.clone(), parts);
        Ok((id, reattached))
    }

    /// Takes a running terminal in and streams its output to subscribers;
    /// false when one with that id was already there (this one is then
    /// ended). A new terminal and one handed over from another daemon both
    /// start here.
    fn start(&self, id: String, parts: Parts) -> bool {
        let Parts { writer, mut reader, master, child, title, cwd, scope, size, seen } = parts;
        let (rows, cols) = size;
        let (tx, _rx) = broadcast::channel(OUTPUT_BUFFER);
        let scrollback = Arc::new(Mutex::new(Vec::<u8>::new()));
        let modes = Arc::new(Mutex::new(crate::modes::Modes::default()));
        let screen = Arc::new(Mutex::new(crate::screen_state::ScreenState::new(rows, cols)));
        let flow = Arc::new(crate::flow::FlowControl::default());
        let activity = Arc::new(Mutex::new(crate::activity::ActivityState::default()));
        // What it showed before it came here, so a client attaching now is not blank.
        push_scrollback(&scrollback, &seen);
        modes.lock().unwrap().feed(&seen);
        screen.lock().unwrap().feed(&seen);

        {
            let mut guard = self.instances.lock().unwrap();
            if guard.contains_key(&id) {
                drop(guard);
                let mut child = child;
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
            guard.insert(
                id.clone(),
                Instance {
                    writer: Arc::new(Mutex::new(writer)),
                    master,
                    child,
                    tx: tx.clone(),
                    scrollback: scrollback.clone(),
                    modes: modes.clone(),
                    screen: screen.clone(),
                    flow: flow.clone(),
                    activity: activity.clone(),
                    title,
                    cwd,
                    scope,
                    size: (rows, cols),
                    wishes: sizes::SizeWishes::default(),
                },
            );
        }

        // Blocking read loop on its own thread; forwards output to subscribers.
        let manager = self.clone();
        let reader_id = id;
        std::thread::spawn(move || {
            // Big enough that a busy program is read in a few gulps, not in
            // hundreds of 4 KB chunks each sent on to every client.
            let mut buf = vec![0u8; 16 * 1024];
            let mut pending: Vec<u8> = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pending.extend_from_slice(&buf[..n]);
                        let text = drain_utf8(&mut pending);
                        if !text.is_empty() {
                            push_scrollback(&scrollback, text.as_bytes());
                            modes.lock().unwrap().feed(text.as_bytes());
                            screen.lock().unwrap().feed(text.as_bytes());
                            activity.lock().unwrap().output(&text, std::time::Instant::now());
                            let _ = tx.send(PtyEvent::Output(text));
                            flow.wait_for_clients();
                        }
                    }
                }
            }
            let code = manager.reap(&reader_id);
            let _ = tx.send(PtyEvent::Exit(code));
        });
        true
    }

    pub fn write(&self, id: &str, data: &str) -> Result<(), String> {
        let writer = {
            let guard = self.instances.lock().unwrap();
            let instance = guard.get(id).ok_or("pty not found")?;
            instance.activity.lock().unwrap().attended();
            instance.writer.clone()
        };
        // Written with no lock on the other terminals held.
        let mut writer = writer.lock().unwrap();
        writer.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())
    }

    pub fn resize(&self, id: &str, rows: u16, cols: u16) -> Result<(), String> {
        let (rows, cols) = bounded((rows, cols));
        let mut guard = self.instances.lock().unwrap();
        let instance = guard.get_mut(id).ok_or("pty not found")?;
        // Same size: no SIGWINCH, so a client can ask as often as it likes.
        if instance.size == (rows, cols) {
            return Ok(());
        }
        instance
            .master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| e.to_string())?;
        instance.size = (rows, cols);
        instance.screen.lock().unwrap().resize(rows, cols);
        let _ = instance.tx.send(PtyEvent::Resized { rows, cols });
        Ok(())
    }

    /// The terminal's current (rows, cols).
    pub fn size(&self, id: &str) -> Option<(u16, u16)> {
        self.instances.lock().unwrap().get(id).map(|instance| instance.size)
    }

    pub fn close(&self, id: &str) -> Result<(), String> {
        // Taken out first and ended with no lock held: ending its processes
        // takes a scan and a grace period, which every other terminal would
        // otherwise wait on.
        let removed = self.instances.lock().unwrap().remove(id);
        let Some(instance) = removed else { return Err("pty not found".into()) };
        terminate_instance(instance);
        Ok(())
    }

    /// Closes every terminal opened for `scope` (a task's, `task_scope`):
    /// deleting the task leaves them with no folder. The ids closed.
    pub fn close_scope(&self, scope: &str) -> Vec<String> {
        let mut closed = Vec::new();
        for info in self.list() {
            if info.scope.as_deref() != Some(scope) {
                continue;
            }
            if self.close(&info.id).is_err() {
                continue;
            }
            closed.push(info.id);
        }
        closed
    }

    pub fn list(&self) -> Vec<PtyInfo> {
        self.instances
            .lock()
            .unwrap()
            .iter()
            .map(|(id, instance)| PtyInfo {
                id: id.clone(),
                title: instance.title.clone(),
                cwd: instance.cwd.clone(),
                scope: instance.scope.clone(),
            })
            .collect()
    }

    /// The TCP ports the processes of a worktree's terminals listen on (the
    /// shell and all it launched): what a project run without Docker serves.
    pub fn listening_ports_of(&self, worktree: &str) -> Vec<u16> {
        let scope = task_scope(worktree);
        let mut roots = Vec::new();
        for instance in self.instances.lock().unwrap().values() {
            if !crate::listening::in_worktree(&instance.cwd, instance.scope.as_deref(), worktree, &scope) {
                continue;
            }
            let Some(pid) = instance.child.process_id() else { continue };
            roots.push(pid);
        }
        if roots.is_empty() {
            return Vec::new();
        }
        let owned = crate::listening::descendants(&roots, &crate::listening::process_parents());
        crate::listening::listening_ports(&owned)
    }

    /// The process in the terminal's foreground (the shell, or whatever it is
    /// running): its pid, argv, environment and working directory.
    pub fn foreground_process(&self, id: &str) -> Option<ForegroundProcess> {
        let leader = group_leader(self.instances.lock().unwrap().get(id)?.master.as_ref())?;
        let pid = Pid::from_u32(u32::try_from(leader).ok()?);
        let mut system = System::new();
        // refresh_process alone loads none of argv, the environment or the cwd.
        let kind = ProcessRefreshKind::new()
            .with_cmd(UpdateKind::Always)
            .with_environ(UpdateKind::Always)
            .with_cwd(UpdateKind::Always);
        system.refresh_process_specifics(pid, kind);
        let process = system.process(pid)?;
        Some(ForegroundProcess {
            pid: pid.as_u32(),
            argv: process.cmd().to_vec(),
            env: process.environ().to_vec(),
            cwd: process.cwd().map(|dir| dir.to_string_lossy().into_owned()),
        })
    }

    /// A flow-controlled seat on the terminal: report what was sent and acked
    /// through it, and the reader pauses while this client is too far behind.
    pub fn flow_client(&self, id: &str) -> Option<crate::FlowClient> {
        let flow = self.instances.lock().unwrap().get(id)?.flow.clone();
        Some(crate::FlowClient::join(flow))
    }

    pub fn subscribe(&self, id: &str) -> Option<broadcast::Receiver<PtyEvent>> {
        self.instances
            .lock()
            .unwrap()
            .get(id)
            .map(|instance| instance.tx.subscribe())
    }

    pub fn kill_all(&self) {
        let instances: Vec<Instance> = self
            .instances
            .lock()
            .unwrap()
            .drain()
            .map(|(_, instance)| instance)
            .collect();
        for instance in instances {
            terminate_instance(instance);
        }
    }

    // The reader thread calls this on EOF: drop the instance and reap its child.
    fn reap(&self, id: &str) -> Option<i32> {
        let instance = self.instances.lock().unwrap().remove(id);
        instance.and_then(|mut i| i.child.wait().ok().map(|status| status.exit_code() as i32))
    }
}

fn default_shell() -> String {
    if cfg!(windows) {
        "powershell.exe".into()
    } else {
        "/bin/sh".into()
    }
}

fn dirs_home() -> Option<String> {
    Some(crate::home_dir()?.to_string_lossy().into_owned())
}

fn terminate_instance(mut instance: Instance) {
    if let Some(pid) = instance.child.process_id() {
        terminate_process_tree(pid);
    }
    let _ = instance.child.kill();
    let _ = instance.child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A size no screen has (a client's bug, or anything on the local socket)
    /// made the screen model reserve billions of cells and the daemon die.
    #[test]
    fn a_terminal_is_never_sized_past_what_a_screen_can_be() {
        let manager = PtyManager::new();
        let opts = OpenOptions { id: Some("pty-huge".into()), rows: u16::MAX, cols: u16::MAX, command: Some(vec!["sleep".into(), "5".into()]), ..OpenOptions::default() };
        manager.open(opts).unwrap();
        assert_eq!(manager.size("pty-huge"), Some((MAX_ROWS, MAX_COLS)));
        manager.resize("pty-huge", u16::MAX, 10).unwrap();
        assert_eq!(manager.size("pty-huge"), Some((MAX_ROWS, 10)));
        let _ = manager.close("pty-huge");
    }

    /// Ending a terminal's processes takes a while (a scan, a grace period):
    /// the other terminals are not held up meanwhile.
    #[test]
    fn closing_a_terminal_does_not_hold_up_the_others() {
        let manager = PtyManager::new();
        let opts = OpenOptions { id: Some("pty-closing".into()), command: Some(vec!["sleep".into(), "30".into()]), ..OpenOptions::default() };
        manager.open(opts).unwrap();
        let closer = manager.clone();
        let closing = std::thread::spawn(move || closer.close("pty-closing"));
        std::thread::sleep(std::time::Duration::from_millis(30));

        let started = std::time::Instant::now();
        let _ = manager.list();
        let waited = started.elapsed();
        let _ = closing.join();
        assert!(waited < std::time::Duration::from_millis(100), "listing waited {waited:?} on a close");
    }

    /// A write a program does not read blocks once its input queue is full:
    /// it must not hold every other terminal up while it waits.
    #[test]
    fn a_write_nobody_reads_does_not_hold_up_the_other_terminals() {
        let manager = PtyManager::new();
        let opts = OpenOptions { id: Some("pty-deaf".into()), command: Some(vec!["sleep".into(), "30".into()]), ..OpenOptions::default() };
        manager.open(opts).unwrap();
        let writer = manager.clone();
        std::thread::spawn(move || {
            let flood = "a line that nobody is going to read\n".repeat(20_000);
            let _ = writer.write("pty-deaf", &flood);
        });
        std::thread::sleep(std::time::Duration::from_millis(500));

        let (done, listed) = std::sync::mpsc::channel();
        let lister = manager.clone();
        std::thread::spawn(move || {
            let _ = done.send(lister.list().len());
        });
        let answered = listed.recv_timeout(std::time::Duration::from_secs(3));
        let _ = manager.close("pty-deaf");
        assert_eq!(answered, Ok(1), "listing the terminals waited on a blocked write");
    }

    // Bento launched from inside herdr inherits its pane variables; passing them
    // on would make `herdr` (and its agent hooks) treat a Bento terminal as one
    // of herdr's own panes.
    #[test]
    fn another_multiplexers_pane_variables_are_not_inherited() {
        assert!(is_foreign_session_var("HERDR_ENV"));
        assert!(is_foreign_session_var("HERDR_SOCKET_PATH"));
        assert!(is_foreign_session_var("HERDR_PANE_ID"));
        assert!(!is_foreign_session_var("HOME"));
        assert!(!is_foreign_session_var("CLAUDE_CONFIG_DIR"));
    }

    // Bento opened from a shell that Claude Code is running inherits the marks
    // of that session. With them, every `claude` started in a Bento terminal
    // takes itself for a child of it and stops saving its conversation.
    #[test]
    fn the_marks_of_a_claude_code_session_are_not_inherited() {
        assert!(is_foreign_session_var("CLAUDECODE"));
        assert!(is_foreign_session_var("CLAUDE_PID"));
        assert!(is_foreign_session_var("CLAUDE_CODE_CHILD_SESSION"));
        assert!(is_foreign_session_var("CLAUDE_CODE_SESSION_ID"));
        assert!(is_foreign_session_var("CLAUDE_CODE_MESSAGING_SOCKET"));
        // Settings, not session marks: the user's own choice, kept.
        assert!(!is_foreign_session_var("CLAUDE_CONFIG_DIR"));
        assert!(!is_foreign_session_var("CLAUDE_EFFORT"));
    }

    // A restored agent keeps the id it had ("pty-1"), and the counter starts
    // over with the daemon: handing that id out again made the new terminal
    // silently become the restored one.
    #[test]
    fn a_task_s_scope_ignores_the_trailing_slash() {
        assert_eq!(task_scope("/r/deitu-1646/"), "task:/r/deitu-1646");
        assert_eq!(task_scope("/r/deitu-1646"), "task:/r/deitu-1646");
    }

    #[cfg(unix)]
    #[test]
    fn a_terminal_keeps_the_scope_it_was_opened_with() {
        let manager = PtyManager::new();
        let sleeper = || Some(vec!["/bin/sh".to_string(), "-c".into(), "sleep 2".into()]);
        let scope = Some(task_scope("/r/wt"));
        let (scoped, _) = manager.open(OpenOptions { command: sleeper(), scope: scope.clone(), ..Default::default() }).unwrap();
        let (general, _) = manager.open(OpenOptions { command: sleeper(), ..Default::default() }).unwrap();
        let scope_of = |id: &str| manager.list().into_iter().find(|info| info.id == id).map(|info| info.scope);
        assert_eq!(scope_of(&scoped), Some(scope));
        assert_eq!(scope_of(&general), Some(None));
        let _ = manager.close(&scoped);
        let _ = manager.close(&general);
    }

    #[test]
    fn a_terminal_is_a_task_s_or_a_general_one() {
        let mine = task_scope("/r/wt");
        assert!(belongs(Some(&mine), Some("/r/wt/")), "whatever slash the path came with");
        assert!(!belongs(Some(&mine), Some("/r/otra")));
        assert!(!belongs(Some(&mine), None), "a task's is not general");
        assert!(belongs(None, None));
        assert!(!belongs(None, Some("/r/wt")), "a general one is no task's, even in its folder");
    }

    #[cfg(unix)]
    #[test]
    fn closing_a_scope_closes_its_terminals_and_no_other() {
        let manager = PtyManager::new();
        let sleeper = || Some(vec!["/bin/sh".to_string(), "-c".into(), "sleep 2".into()]);
        let scope = Some(task_scope("/x/deitu-login"));
        let (mine, _) = manager.open(OpenOptions { command: sleeper(), scope: scope.clone(), ..Default::default() }).unwrap();
        let (other, _) = manager.open(OpenOptions { command: sleeper(), scope: Some(task_scope("/x/otra")), ..Default::default() }).unwrap();
        let (general, _) = manager.open(OpenOptions { command: sleeper(), ..Default::default() }).unwrap();

        assert_eq!(manager.close_scope(scope.as_deref().unwrap()), vec![mine]);
        let left: Vec<String> = manager.list().into_iter().map(|info| info.id).collect();
        assert!(left.contains(&other) && left.contains(&general), "{left:?}");
        let _ = manager.close(&other);
        let _ = manager.close(&general);
    }

    #[test]
    fn a_generated_id_skips_the_ones_already_taken() {
        let counter = AtomicU64::new(0);
        let taken = ["pty-1", "pty-2"];
        assert_eq!(next_free_id(&counter, |id| taken.contains(&id)), "pty-3");
        assert_eq!(next_free_id(&counter, |_| false), "pty-4");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn open_streams_output_then_exits() {
        let manager = PtyManager::new();
        let (id, _) = manager
            .open(OpenOptions {
                // Sleep first so subscribe() runs before any output is produced.
                command: Some(vec![
                    "/bin/sh".into(),
                    "-c".into(),
                    "sleep 0.2; printf hello".into(),
                ]),
                ..Default::default()
            })
            .unwrap();
        let mut rx = manager.subscribe(&id).expect("subscribe");

        let mut got = String::new();
        loop {
            match rx.recv().await {
                Ok(PtyEvent::Output(text)) => got.push_str(&text),
                Ok(PtyEvent::Exit(_)) => break,
                Ok(PtyEvent::TitleChanged(_) | PtyEvent::Resized { .. }) => {}
                Err(_) => break,
            }
        }
        assert!(got.contains("hello"), "unexpected output: {got:?}");
    }

    /// What a terminal prints says whether it calls for the user, for every
    /// client (`activity`); typing into it is attending to it.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_terminal_that_rings_calls_for_the_user_until_they_type() {
        let manager = PtyManager::new();
        let (id, _) = manager
            .open(OpenOptions {
                command: Some(vec!["/bin/sh".into(), "-c".into(), "sleep 0.2; printf 'your turn\\a'; sleep 5".into()]),
                ..Default::default()
            })
            .unwrap();
        let mut rx = manager.subscribe(&id).expect("subscribe");
        while let Ok(event) = rx.recv().await {
            if matches!(&event, PtyEvent::Output(text) if text.contains('\x07')) {
                break;
            }
        }

        let (activity, attention) = manager.activity(&id).expect("an open terminal");
        assert_eq!(activity, crate::activity::Activity::Working);
        assert_eq!(attention, Some(crate::activity::Attention::Bell));
        manager.write(&id, "y").unwrap();
        assert_eq!(manager.activity(&id).expect("still open").1, None);
        let _ = manager.close(&id);
    }

    /// Looking at it in any client is attending to it, as typing is.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_terminal_looked_at_no_longer_calls_for_the_user() {
        let manager = PtyManager::new();
        let (id, _) = manager
            .open(OpenOptions {
                command: Some(vec!["/bin/sh".into(), "-c".into(), "sleep 0.2; printf 'done\\a'; sleep 5".into()]),
                ..Default::default()
            })
            .unwrap();
        let mut rx = manager.subscribe(&id).expect("subscribe");
        while let Ok(event) = rx.recv().await {
            if matches!(&event, PtyEvent::Output(text) if text.contains('\x07')) {
                break;
            }
        }

        manager.seen(&id);

        assert_eq!(manager.activity(&id).expect("open").1, None);
        let _ = manager.close(&id);
    }

    // Every client draws the terminal at the size the daemon reports, so a
    // resize has to reach all of them. An unchanged one must reach nobody: a
    // TUI would repaint its whole screen (into every scrollback) for nothing.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_resize_is_announced_to_the_clients_only_when_the_size_changes() {
        let manager = PtyManager::new();
        let (id, _) = manager
            .open(OpenOptions {
                command: Some(vec!["/bin/sleep".into(), "5".into()]),
                rows: 24,
                cols: 80,
                ..Default::default()
            })
            .unwrap();
        let mut events = manager.subscribe(&id).unwrap();
        assert_eq!(manager.size(&id), Some((24, 80)));

        manager.resize(&id, 24, 80).unwrap();
        manager.resize(&id, 30, 100).unwrap();

        assert_eq!(manager.size(&id), Some((30, 100)));
        let first = events.recv().await.unwrap();
        assert!(matches!(first, PtyEvent::Resized { rows: 30, cols: 100 }), "got {first:?}");
        let _ = manager.close(&id);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn reopening_an_id_reattaches_and_keeps_scrollback() {
        let manager = PtyManager::new();
        let (id, reattached) = manager
            .open(OpenOptions {
                id: Some("term-1".into()),
                command: Some(vec![
                    "/bin/sh".into(),
                    "-c".into(),
                    "printf marker; sleep 5".into(),
                ]),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(id, "term-1");
        assert!(!reattached, "first open is a fresh terminal");
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;

        // Reopening the same id returns the SAME terminal (no second process).
        let (again, reattached) = manager
            .open(OpenOptions {
                id: Some("term-1".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(again, "term-1");
        assert!(reattached, "second open reattaches");
        assert_eq!(manager.list().len(), 1);

        // Scrollback carries the earlier output so a reattaching client isn't blank.
        let scrollback = manager.scrollback("term-1").unwrap();
        assert!(scrollback.contains("marker"), "scrollback: {scrollback:?}");
        manager.close("term-1").unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn lists_and_closes_terminals() {
        let manager = PtyManager::new();
        let (id, _) = manager
            .open(OpenOptions {
                command: Some(vec!["/bin/sh".into(), "-c".into(), "sleep 5".into()]),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(manager.list().len(), 1);
        manager.close(&id).unwrap();
        assert!(manager.list().is_empty());
        assert!(manager.close(&id).is_err());
    }
}

#[cfg(test)]
mod title_tests {
    use super::default_title;

    #[test]
    fn a_terminal_is_named_after_the_folder_it_opens_in() {
        // `pty-19` and `pty-mobile-233d02e8` say nothing; the directory does.
        assert_eq!(default_title(None, "/Users/quien/Desktop/roma/bento", "pty-19"), "bento");
    }

    #[test]
    fn what_the_client_asked_for_wins() {
        assert_eq!(default_title(Some("Claude".into()), "/repo", "pty-19"), "Claude");
        // A blank name means nothing was asked for.
        assert_eq!(default_title(Some("  ".into()), "/repo", "pty-19"), "repo");
    }

    #[test]
    fn with_no_folder_to_borrow_from_it_keeps_its_id() {
        assert_eq!(default_title(None, "", "pty-19"), "pty-19");
        assert_eq!(default_title(None, "/", "pty-19"), "pty-19");
    }
}
