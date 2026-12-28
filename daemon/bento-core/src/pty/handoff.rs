//! Handing every terminal over to another daemon without closing it: the
//! master side of each PTY is kept open across an `exec` of the new binary,
//! which takes them over by their descriptors. The shells and agents in them
//! never notice: their parent is the same process, and their terminal never
//! hung up. This is how installing a new build keeps the user's terminals.

use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use portable_pty::{MasterPty, PtySize};
use serde::{Deserialize, Serialize};

use super::{Parts, PtyManager};

/// One terminal as the daemon hands it over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandedTerminal {
    pub id: String,
    /// The master side of its PTY, open across `exec`.
    pub fd: RawFd,
    /// The process started in it: still this process's child after `exec`.
    pub pid: u32,
    pub title: String,
    pub cwd: String,
    pub scope: Option<String>,
    pub rows: u16,
    pub cols: u16,
    /// What it had shown, so a client attaching afterwards is not blank.
    pub scrollback: String,
    /// The modes its program switched on (mouse, alternate screen…), which
    /// have usually scrolled out of `scrollback`: without them a client stops
    /// sending, say, a click to the program. Absent in older handoffs.
    #[serde(default)]
    pub modes: String,
}

/// Every terminal the daemon hands over.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handoff {
    pub terminals: Vec<HandedTerminal>,
}

impl Handoff {
    /// The same terminals on copies of their descriptors, as a second manager
    /// in this same process needs them (tests: `exec` keeps the same ones).
    #[cfg(test)]
    fn duplicated(&self) -> Handoff {
        let mut copy = self.clone();
        for terminal in &mut copy.terminals {
            terminal.fd = dup(terminal.fd).expect("a copy of the descriptor").into_raw_fd_kept();
        }
        copy
    }
}

impl PtyManager {
    /// Every terminal, with the master side of its PTY left open across an
    /// `exec`. Nothing is closed or ended: the process about to be replaced
    /// leaves them as they are for the new binary (`take_over`).
    pub fn hand_off(&self) -> Handoff {
        let mut terminals = Vec::new();
        let guard = self.instances.lock().unwrap();
        for (id, instance) in guard.iter() {
            let Some(fd) = instance.master.as_raw_fd() else { continue };
            let Some(pid) = instance.child.process_id() else { continue };
            if keep_across_exec(fd).is_err() {
                continue;
            }
            let scrollback = String::from_utf8_lossy(&instance.scrollback.lock().unwrap()).into_owned();
            let modes = instance.modes.lock().unwrap().restore();
            let (rows, cols) = instance.size;
            terminals.push(HandedTerminal {
                id: id.clone(), fd, pid, title: instance.title.clone(), cwd: instance.cwd.clone(),
                scope: instance.scope.clone(), rows, cols, scrollback, modes,
            });
        }
        Handoff { terminals }
    }

    /// Takes in the terminals a previous daemon handed over, on the same ids.
    /// The ids taken; one that cannot be read or written is left out.
    pub fn take_over(&self, handoff: Handoff) -> Vec<String> {
        let mut taken = Vec::new();
        for terminal in handoff.terminals {
            // SAFETY: the descriptor was handed over by the image this process
            // ran before `exec`, open, and nothing else here owns it.
            let fd = unsafe { OwnedFd::from_raw_fd(terminal.fd) };
            // Closed on a later `exec` unless it is handed over again.
            let _ = set_cloexec(fd.as_raw_fd());
            let master = HandedMaster { fd };
            let (Ok(reader), Ok(writer)) = (master.try_clone_reader(), master.take_writer()) else { continue };
            let parts = Parts {
                writer,
                reader,
                master: Box::new(master),
                child: Box::new(HandedChild { pid: terminal.pid as libc::pid_t }),
                title: terminal.title,
                cwd: terminal.cwd,
                scope: terminal.scope,
                size: (terminal.rows, terminal.cols),
                // The modes first: what was shown after them may switch some off.
                seen: format!("{}{}", terminal.modes, terminal.scrollback).into_bytes(),
            };
            if self.start(terminal.id.clone(), parts) {
                taken.push(terminal.id);
            }
        }
        taken
    }
}

/// Leaves `fd` open across the next `exec`: what hands it to the new image.
pub fn keep_across_exec(fd: RawFd) -> std::io::Result<()> {
    // SAFETY: plain fcntl on a descriptor this process holds.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags == -1 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: as above.
    let set = unsafe { libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) };
    if set == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Closes `fd` on the next `exec` again, unless it is handed over again.
pub fn set_cloexec(fd: RawFd) -> std::io::Result<()> {
    // SAFETY: plain fcntl on a descriptor this process holds.
    let set = unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    if set == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// A copy of `fd` that closes on `exec`.
fn dup(fd: RawFd) -> std::io::Result<OwnedFd> {
    // SAFETY: duplicating a descriptor this process holds.
    let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
    if copy == -1 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `copy` was just opened and is owned by nothing else.
    Ok(unsafe { OwnedFd::from_raw_fd(copy) })
}

#[cfg(test)]
trait KeptFd {
    fn into_raw_fd_kept(self) -> RawFd;
}

#[cfg(test)]
impl KeptFd for OwnedFd {
    fn into_raw_fd_kept(self) -> RawFd {
        std::os::fd::IntoRawFd::into_raw_fd(self)
    }
}

/// The master side of a PTY handed over by descriptor.
struct HandedMaster {
    fd: OwnedFd,
}

impl MasterPty for HandedMaster {
    fn resize(&self, size: PtySize) -> anyhow::Result<()> {
        let size = libc::winsize { ws_row: size.rows, ws_col: size.cols, ws_xpixel: size.pixel_width, ws_ypixel: size.pixel_height };
        // SAFETY: TIOCSWINSZ with a valid winsize on this PTY's master.
        let done = unsafe { libc::ioctl(self.fd.as_raw_fd(), libc::TIOCSWINSZ, &size as *const libc::winsize) };
        if done != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    }

    fn get_size(&self) -> anyhow::Result<PtySize> {
        let mut size = libc::winsize { ws_row: 0, ws_col: 0, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: TIOCGWINSZ writes into a valid winsize.
        let done = unsafe { libc::ioctl(self.fd.as_raw_fd(), libc::TIOCGWINSZ, &mut size as *mut libc::winsize) };
        if done != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(PtySize { rows: size.ws_row, cols: size.ws_col, pixel_width: size.ws_xpixel, pixel_height: size.ws_ypixel })
    }

    fn try_clone_reader(&self) -> anyhow::Result<Box<dyn std::io::Read + Send>> {
        Ok(Box::new(File::from(dup(self.fd.as_raw_fd())?)))
    }

    fn take_writer(&self) -> anyhow::Result<Box<dyn std::io::Write + Send>> {
        Ok(Box::new(File::from(dup(self.fd.as_raw_fd())?)))
    }

    fn process_group_leader(&self) -> Option<libc::pid_t> {
        // SAFETY: tcgetpgrp on this PTY's master.
        let leader = unsafe { libc::tcgetpgrp(self.fd.as_raw_fd()) };
        (leader > 0).then_some(leader)
    }

    fn as_raw_fd(&self) -> Option<RawFd> {
        Some(self.fd.as_raw_fd())
    }
}

/// The process started in a handed-over terminal. After `exec` it is still
/// this process's child, so it is waited for and signalled by its pid.
#[derive(Debug)]
struct HandedChild {
    pid: libc::pid_t,
}

impl HandedChild {
    fn wait_with(&self, options: libc::c_int) -> std::io::Result<Option<portable_pty::ExitStatus>> {
        let mut status = 0;
        // SAFETY: waitpid on our own child with a valid status pointer.
        let waited = unsafe { libc::waitpid(self.pid, &mut status, options) };
        if waited == -1 {
            return Err(std::io::Error::last_os_error());
        }
        if waited == 0 {
            return Ok(None);
        }
        let code = if libc::WIFEXITED(status) { libc::WEXITSTATUS(status) } else { 1 };
        Ok(Some(portable_pty::ExitStatus::with_exit_code(code as u32)))
    }
}

impl portable_pty::ChildKiller for HandedChild {
    fn kill(&mut self) -> std::io::Result<()> {
        // SAFETY: signalling our own child.
        let sent = unsafe { libc::kill(self.pid, libc::SIGHUP) };
        if sent != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }

    fn clone_killer(&self) -> Box<dyn portable_pty::ChildKiller + Send + Sync> {
        Box::new(HandedChild { pid: self.pid })
    }
}

impl portable_pty::Child for HandedChild {
    fn try_wait(&mut self) -> std::io::Result<Option<portable_pty::ExitStatus>> {
        self.wait_with(libc::WNOHANG)
    }

    fn wait(&mut self) -> std::io::Result<portable_pty::ExitStatus> {
        let status = self.wait_with(0)?;
        Ok(status.unwrap_or_else(|| portable_pty::ExitStatus::with_exit_code(1)))
    }

    fn process_id(&self) -> Option<u32> {
        u32::try_from(self.pid).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OpenOptions;

    fn wait_for(what: impl Fn() -> bool) -> bool {
        for _ in 0..100 {
            if what() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }

    /// The shell a manager opened goes on taking orders through the manager
    /// that took it over: same id, same title, same process.
    #[test]
    fn a_terminal_taken_over_keeps_its_shell() {
        let dir = std::env::temp_dir().join(format!("bento-handoff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let before = PtyManager::new();
        let opts = OpenOptions { id: Some("pty-kept".into()), title: Some("kept".into()), shell: Some("/bin/sh".into()), cwd: Some(dir.display().to_string()), ..OpenOptions::default() };
        before.open(opts).unwrap();
        let handoff = before.hand_off();
        assert_eq!(handoff.terminals.len(), 1);
        let pid = handoff.terminals[0].pid;

        // Here both live in one process: the new manager gets its own copy of
        // each descriptor, as `exec` would leave it the same ones.
        let after = PtyManager::new();
        let taken = after.take_over(handoff.duplicated());

        assert_eq!(taken, vec!["pty-kept".to_string()]);
        assert_eq!(after.list()[0].title, "kept");
        let marker = dir.join("still-alive");
        after.write("pty-kept", &format!("echo yes > {}\n", marker.display())).unwrap();
        assert!(wait_for(|| marker.exists()), "the shell did not run what the new manager sent it");
        assert!(after.foreground_process("pty-kept").is_some_and(|process| process.pid == pid));
        before.kill_all();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A full-screen program (herdr, vim) switches the mouse on once, at
    /// start; the switch soon scrolls out of what is kept. Taken over without
    /// it, the terminal stopped sending that program its clicks.
    #[test]
    fn the_modes_a_program_switched_on_are_handed_over() {
        let before = PtyManager::new();
        let opts = OpenOptions { id: Some("pty-mouse".into()), shell: Some("/bin/sh".into()), ..OpenOptions::default() };
        before.open(opts).unwrap();
        before.write("pty-mouse", "printf '\\033[?1000h\\033[?1006h'\n").unwrap();
        let mouse_on = || before.scrollback("pty-mouse").is_some_and(|replay| replay.contains("\x1b[?1000h"));
        assert!(wait_for(mouse_on), "the program never switched the mouse on");
        // What is kept has scrolled past the switch.
        before.instances.lock().unwrap().get("pty-mouse").unwrap().scrollback.lock().unwrap().clear();

        let after = PtyManager::new();
        after.take_over(before.hand_off().duplicated());

        let replay = after.scrollback("pty-mouse").unwrap();
        assert!(replay.contains("\x1b[?1000h") && replay.contains("\x1b[?1006h"), "{replay:?}");
        before.kill_all();
    }

    #[test]
    fn a_handoff_survives_being_written_down() {
        let handoff = Handoff {
            terminals: vec![HandedTerminal {
                id: "pty-1".into(), fd: 7, pid: 42, title: "t".into(), cwd: "/r".into(),
                scope: Some("task:/r/wt".into()), rows: 30, cols: 100, scrollback: "hola\n".into(), modes: "\x1b[?1000h".into(),
            }],
        };
        let text = serde_json::to_string(&handoff).unwrap();
        let read: Handoff = serde_json::from_str(&text).unwrap();
        assert_eq!(read, handoff);
    }
}
