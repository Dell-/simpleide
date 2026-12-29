//! What differs per operating system: the default shell and ending a shell with its programs.

use std::ffi::OsString;

mod host;
mod login;
mod program;
pub use host::{MACOS, close_inherited_descriptors, shell_path};
pub(crate) use host::{
    RuntimeFault, check_runtime, file_identity, helper_problem, is_own_socket, on_stop_signals, path_bytes,
    path_from_bytes, peer, peer_closed, socket_fits, stop_listening,
};

/// The shell named by `SHELL`, else `/bin/sh`.
pub fn default_shell() -> String {
    shell_or_default(std::env::var_os("SHELL"))
}

pub(crate) fn shell_or_default(shell_var: Option<OsString>) -> String {
    match shell_var {
        Some(shell) if !shell.is_empty() => shell.to_string_lossy().into_owned(),
        _ => "/bin/sh".into(),
    }
}

pub(crate) use login::{missing_lang, shell_arguments};
pub(crate) use program::{program_in, shell_word};
#[cfg(unix)]
pub(crate) use unix::{
    Listener, Process, Stream, ask_shell, exit_status, is_executable, make_blocking, own_uid, spawn_detached,
};
#[cfg(not(unix))]
pub(crate) use unsupported::{
    Listener, Process, Stream, ask_shell, exit_status, is_executable, make_blocking, own_uid, spawn_detached,
};

#[cfg(unix)]
mod unix {
    use std::fs::File;
    use std::io;
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::time::Duration;

    use alacritty_terminal::tty;
    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    use rustix::process::{
        Pid, Signal, WaitId, WaitIdOptions, getuid, kill_process_group, setsid, test_kill_process,
        test_kill_process_group, waitid,
    };
    use rustix::termios::{Winsize, tcgetpgrp, tcsetwinsize};

    use crate::{Foreground, Size};

    pub(crate) use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};

    pub(crate) fn own_uid() -> u32 {
        getuid().as_raw()
    }

    /// A file (a link is followed) with an execute bit set.
    pub(crate) fn is_executable(path: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }

    /// How often the question's end is looked for.
    #[cfg(target_os = "linux")]
    const ASK_POLL: Duration = Duration::from_millis(5);

    /// Asks `shell` (started as the terminal starts it: `env` over the process's own) whether `command -v -- <name>`
    /// finds the name: in its own session, because a shell in a group of its own with a controlling
    /// terminal is stopped by SIGTTIN; input closed, output discarded; the whole group ended at `bound`, because
    /// ending the shell alone leaves its children. Linux only.
    #[cfg(target_os = "linux")]
    pub(crate) fn ask_shell(
        shell: &str,
        env: &[(String, String)],
        name: &str,
        bound: Duration,
    ) -> crate::lookup::Lookup {
        use crate::lookup::Lookup;
        let mut command = Command::new(shell);
        command
            .args(["-i", "-c"])
            .arg(format!("command -v -- {name}"))
            .envs(env.iter().map(|(variable, value)| (variable, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: `setsid` is async-signal-safe and uses no memory of the parent.
        unsafe { command.pre_exec(|| setsid().map(|_| ()).map_err(io::Error::from)) };
        let Ok(mut child) = command.spawn() else { return Lookup::NoAnswer };
        let group = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        let deadline = std::time::Instant::now() + bound;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(ASK_POLL),
                _ => break None,
            }
        };
        // Whatever the start file left running goes with the group; an error means nothing is left.
        if let Some(group) = group {
            let _ = kill_process_group(group, Signal::KILL);
        }
        if status.is_none() {
            let _ = child.wait();
        }
        match status.and_then(|status| status.code()) {
            Some(0) => Lookup::Found,
            Some(_) => Lookup::NotFound,
            None => Lookup::NoAnswer,
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn ask_shell(_: &str, _: &[(String, String)], _: &str, _: Duration) -> crate::lookup::Lookup {
        crate::lookup::Lookup::NoAnswer
    }

    /// Starts `helper --runtime <runtime>` detached from the caller: its own session, so the window's terminal
    /// and its hang-up never reach it, and standard input, output and error to null, so it holds none of the app's pipes.
    pub(crate) fn spawn_detached(helper: &Path, runtime: &Path, env: &[(String, String)]) -> io::Result<Child> {
        let mut command = Command::new(helper);
        command.envs(env.iter().map(|(name, value)| (name, value)));
        command.arg("--runtime").arg(runtime).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // SAFETY: `setsid` is async-signal-safe and uses no memory of the parent.
        unsafe { command.pre_exec(|| setsid().map(|_| ()).map_err(io::Error::from)) };
        command.spawn()
    }

    /// The status the host reported for a shell (its exit code, or 128 plus the signal that killed it) as the system's
    /// own type; `None` for a status that says nothing (the host was lost).
    pub(crate) fn exit_status(status: i32) -> Option<ExitStatus> {
        match status {
            0..=128 => Some(ExitStatus::from_raw(status << 8)),
            129..=255 => Some(ExitStatus::from_raw(status - 128)),
            _ => None,
        }
    }

    /// Makes the terminal's master side one a thread can block on. `alacritty_terminal` makes it non-blocking; the
    /// flag belongs to the open file, so every copy of it changes.
    pub(crate) fn make_blocking(pty: &tty::Pty) -> io::Result<()> {
        Ok(fcntl_setfl(pty.file(), fcntl_getfl(pty.file())? - OFlags::NONBLOCK)?)
    }

    /// The name the system reports for the group's leader, else for another member: the leader may have gone while
    /// the group runs on (`a | b`). `/proc` is Linux's; elsewhere no name is known.
    #[cfg(target_os = "linux")]
    fn program_name(group: Pid) -> Option<String> {
        let comm = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok();
        let group = group.as_raw_nonzero().get() as u32;
        let name = comm(group).or_else(|| {
            let members =
                std::fs::read_dir("/proc").ok()?.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok());
            members.filter(|pid| group_of(*pid) == Some(group)).find_map(comm)
        })?;
        Some(name.trim_end_matches('\n').to_string())
    }

    /// The process group in `/proc/<pid>/stat`: the third field after the name, which may itself hold spaces.
    #[cfg(target_os = "linux")]
    fn group_of(pid: u32) -> Option<u32> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        stat.rsplit(')').next()?.split_whitespace().nth(2)?.parse().ok()
    }

    /// What runs behind a shell that holds its terminal, read in the process folder `root` (`/proc` in production): the
    /// children of every thread of `shell`, read twice, `between` called after the first round and before the second.
    /// `Background(name of the oldest child)`, `Idle` (two empty reads), or `Unknown` (any failed read).
    #[cfg(target_os = "linux")]
    pub(crate) fn children_running(root: &Path, shell: u32, between: &mut dyn FnMut()) -> crate::Running {
        // A child can be missing from one read while it forks (`proc_tid_children(5)`), so one empty read is no proof.
        let Some(first) = children_of(root, shell) else { return crate::Running::Unknown };
        // A scan of the table has no such gap: its answer stands.
        if first.scanned {
            return answer(root, &first.pids);
        }
        if !first.pids.is_empty() {
            return background(root, &first.pids);
        }
        between();
        match children_of(root, shell) {
            None => crate::Running::Unknown,
            Some(second) => answer(root, &second.pids),
        }
    }

    #[cfg(target_os = "linux")]
    fn answer(root: &Path, children: &[u32]) -> crate::Running {
        if children.is_empty() {
            return crate::Running::Idle;
        }
        background(root, children)
    }

    /// The oldest child that still has a `stat` names the program; a child that ended since the read is no candidate.
    #[cfg(target_os = "linux")]
    fn background(root: &Path, children: &[u32]) -> crate::Running {
        let oldest = children
            .iter()
            .filter_map(|pid| Some((pid, stat_fields(root, *pid)?.started)))
            .min_by_key(|(_, started)| *started)
            .map(|(pid, _)| pid);
        let name = oldest.and_then(|pid| std::fs::read_to_string(root.join(pid.to_string()).join("comm")).ok());
        crate::Running::Background(name.map(|name| name.trim_end_matches('\n').to_string()))
    }

    /// The pids found by one read of the children of a shell.
    #[cfg(target_os = "linux")]
    struct Children {
        pids: Vec<u32>,
        /// The children files are missing, so the pids come from a scan of the process table.
        scanned: bool,
    }

    /// The children of every thread of `shell`; `None` when a read failed. A system without the children files gets one
    /// scan of the process table for the parent pid.
    #[cfg(target_os = "linux")]
    fn children_of(root: &Path, shell: u32) -> Option<Children> {
        let threads = std::fs::read_dir(root.join(shell.to_string()).join("task")).ok()?;
        let mut pids = Vec::new();
        for thread in threads {
            let file = thread.ok()?.path().join("children");
            match std::fs::read_to_string(&file) {
                Ok(text) => {
                    for pid in text.split_whitespace() {
                        pids.push(pid.parse().ok()?);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Some(Children { pids: scan_children(root, shell)?, scanned: true });
                }
                Err(_) => return None,
            }
        }
        Some(Children { pids, scanned: false })
    }

    #[cfg(target_os = "linux")]
    fn scan_children(root: &Path, shell: u32) -> Option<Vec<u32>> {
        stat_fields(root, shell)?;
        let mut children = Vec::new();
        for entry in std::fs::read_dir(root).ok()? {
            let Some(pid) = entry.ok()?.file_name().to_str().and_then(|name| name.parse::<u32>().ok()) else {
                continue;
            };
            match std::fs::read_to_string(root.join(pid.to_string()).join("stat")) {
                Ok(text) => {
                    if parse_stat(&text)?.parent == shell {
                        children.push(pid);
                    }
                }
                // A process that ended during the scan has no folder any more; any other failure is a failed read.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return None,
            }
        }
        Some(children)
    }

    #[cfg(target_os = "linux")]
    struct Stat {
        parent: u32,
        started: u64,
    }

    /// The parent pid and the start time in `<root>/<pid>/stat`: fields after the name, which may itself hold spaces.
    #[cfg(target_os = "linux")]
    fn stat_fields(root: &Path, pid: u32) -> Option<Stat> {
        parse_stat(&std::fs::read_to_string(root.join(pid.to_string()).join("stat")).ok()?)
    }

    #[cfg(target_os = "linux")]
    fn parse_stat(stat: &str) -> Option<Stat> {
        let mut fields = stat.rsplit(')').next()?.split_whitespace();
        let parent = fields.nth(1)?.parse().ok()?;
        let started = fields.nth(17)?.parse().ok()?;
        Some(Stat { parent, started })
    }

    #[cfg(not(target_os = "linux"))]
    fn program_name(_: Pid) -> Option<String> {
        None
    }

    /// How long a shell has to obey the hang-up before it is killed.
    const KILL_AFTER: Duration = Duration::from_secs(2);

    /// The shell process of a session, its terminal's master side and the process groups found when it was ended.
    /// Once the shell is gone the terminal has no foreground group any more, so they are asked only once.
    pub(crate) struct Process {
        pid: Pid,
        master: File,
        ending: Arc<Mutex<Vec<Pid>>>,
    }

    impl Process {
        pub fn capture(pty: &tty::Pty) -> io::Result<Process> {
            let pid =
                i32::try_from(pty.child().id()).ok().and_then(Pid::from_raw).ok_or(io::ErrorKind::InvalidInput)?;
            Ok(Process { pid, master: pty.file().try_clone()?, ending: Arc::default() })
        }

        /// The shell leads its own session, so its group is its pid; the foreground group is the program it runs.
        fn groups(&self) -> Vec<Pid> {
            let mut groups = vec![self.pid];
            if let Ok(foreground) = tcgetpgrp(&self.master)
                && foreground != self.pid
            {
                groups.push(foreground);
            }
            groups
        }

        pub fn pid(&self) -> u32 {
            self.pid.as_raw_nonzero().get() as u32
        }

        pub fn master(&self) -> &File {
            &self.master
        }

        /// The terminal's size, with its pixels as the direct path's terminal reports them.
        pub fn resize(&self, size: Size) -> io::Result<()> {
            let window = Winsize {
                ws_row: size.lines,
                ws_col: size.cols,
                ws_xpixel: size.cols.saturating_mul(size.cell_width),
                ws_ypixel: size.lines.saturating_mul(size.cell_height),
            };
            Ok(tcsetwinsize(&self.master, window)?)
        }

        /// Blocks until the shell has ended, without reaping it (the terminal's owner does); its exit code, or 128
        /// plus the signal that killed it.
        pub fn wait_exit(&self) -> i32 {
            loop {
                match waitid(WaitId::Pid(self.pid), WaitIdOptions::EXITED | WaitIdOptions::NOWAIT) {
                    Ok(Some(status)) => {
                        let killed_by = status.terminating_signal().map(|signal| 128 + signal);
                        return status.exit_status().or(killed_by).unwrap_or(-1);
                    }
                    Err(rustix::io::Errno::INTR) | Ok(None) => {}
                    Err(_) => return -1,
                }
            }
        }

        /// Hang-up to the shell's and the foreground process group; the kill signal to both after 2 s if still alive.
        pub fn end(&self) {
            let groups = self.groups();
            // Before the hang-up: a shell that dies of it at once must not be seen with no groups to wait for.
            self.ending.lock().unwrap().clone_from(&groups);
            for group in &groups {
                // An error means the group is already gone, which is the goal.
                let _ = kill_process_group(*group, Signal::HUP);
            }
            let ending = self.ending.clone();
            let timer = std::thread::Builder::new().spawn(move || {
                std::thread::sleep(KILL_AFTER);
                kill_groups(&ending);
            });
            // With no thread to be had there is no later, so the kill is now.
            if timer.is_err() {
                self.kill();
            }
        }

        /// The kill signal to the groups found by `end`.
        pub fn kill(&self) {
            kill_groups(&self.ending);
        }

        /// The shell leads its own session, so the terminal is the shell's while its group is the shell's pid; once
        /// the shell is gone the terminal has no foreground group and the answer is `Unknown`.
        pub fn foreground(&self) -> Foreground {
            match tcgetpgrp(&self.master) {
                Err(_) => Foreground::Unknown,
                Ok(group) if group == self.pid => Foreground::Shell,
                Ok(group) => Foreground::Program(program_name(group)),
            }
        }

        /// The folder the program in front works in, then the shell's. `/proc` is Linux's; elsewhere none is known.
        pub fn folders(&self) -> Vec<PathBuf> {
            let folder = |pid: &Pid| std::fs::read_link(format!("/proc/{}/cwd", pid.as_raw_nonzero())).ok();
            self.groups().iter().rev().filter_map(folder).collect()
        }

        /// What runs: nothing once the shell ended; a program in front; else what the shell has started behind it.
        pub fn running(&self) -> crate::Running {
            if self.is_gone() {
                return crate::Running::Idle;
            }
            match self.foreground() {
                Foreground::Program(name) => crate::Running::Front(name),
                Foreground::Unknown => crate::Running::Unknown,
                #[cfg(target_os = "linux")]
                // No pause between the reads: this runs on the UI thread; the next check covers a fork in between.
                Foreground::Shell => children_running(Path::new("/proc"), self.pid(), &mut || {}),
                #[cfg(not(target_os = "linux"))]
                Foreground::Shell => crate::Running::Unknown,
            }
        }

        /// The shell and the groups found by `end` no longer exist.
        pub fn is_gone(&self) -> bool {
            test_kill_process(self.pid).is_err() && alive(&self.ending).is_empty()
        }
    }

    /// The groups still there. One seen gone is forgotten: its number can be another's by the next signal.
    fn alive(ending: &Mutex<Vec<Pid>>) -> MutexGuard<'_, Vec<Pid>> {
        let mut groups = ending.lock().unwrap();
        groups.retain(|group| test_kill_process_group(*group).is_ok());
        groups
    }

    fn kill_groups(ending: &Mutex<Vec<Pid>>) {
        for group in alive(ending).iter() {
            // An error means the group is already gone, which is the goal.
            let _ = kill_process_group(*group, Signal::KILL);
        }
    }
}

/// Ending a shell on this system is written with its builds; starting one reports "not supported" as a
/// notice, so no value of the type exists.
#[cfg(not(unix))]
mod unsupported {
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::net::Shutdown;
    use std::path::Path;
    use std::process::{Child, ExitStatus};
    use std::time::Duration;

    use alacritty_terminal::tty;

    pub(crate) fn own_uid() -> u32 {
        0
    }

    pub(crate) fn is_executable(path: &Path) -> bool {
        path.is_file()
    }

    pub(crate) fn ask_shell(_: &str, _: &[(String, String)], _: &str, _: Duration) -> crate::lookup::Lookup {
        crate::lookup::Lookup::NoAnswer
    }

    pub(crate) fn spawn_detached(_: &Path, _: &Path, _: &[(String, String)]) -> io::Result<Child> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(crate) fn exit_status(_: i32) -> Option<ExitStatus> {
        None
    }

    pub(crate) fn make_blocking(_: &tty::Pty) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// The host's transport on this system is written with its build: binding reports "not supported",
    /// so no value of these types exists.
    pub(crate) enum Listener {}

    impl Listener {
        pub fn bind(_: &Path) -> io::Result<Listener> {
            Err(io::ErrorKind::Unsupported.into())
        }

        pub fn try_clone(&self) -> io::Result<Listener> {
            match *self {}
        }

        pub fn incoming(&self) -> std::iter::Empty<io::Result<Stream>> {
            match *self {}
        }
    }

    pub(crate) enum Stream {}

    impl Stream {
        pub fn connect(_: &Path) -> io::Result<Stream> {
            Err(io::ErrorKind::Unsupported.into())
        }

        pub fn pair() -> io::Result<(Stream, Stream)> {
            Err(io::ErrorKind::Unsupported.into())
        }

        pub fn try_clone(&self) -> io::Result<Stream> {
            match *self {}
        }

        pub fn set_nonblocking(&self, _: bool) -> io::Result<()> {
            match *self {}
        }

        pub fn set_read_timeout(&self, _: Option<Duration>) -> io::Result<()> {
            match *self {}
        }

        pub fn set_write_timeout(&self, _: Option<Duration>) -> io::Result<()> {
            match *self {}
        }

        pub fn shutdown(&self, _: Shutdown) -> io::Result<()> {
            match *self {}
        }
    }

    #[cfg(windows)]
    impl std::os::windows::io::AsRawSocket for Stream {
        fn as_raw_socket(&self) -> std::os::windows::io::RawSocket {
            match *self {}
        }
    }

    // `Poller::modify_with_mode` and `delete` take `AsSource`, which is `AsSocket` on Windows.
    #[cfg(windows)]
    impl std::os::windows::io::AsSocket for Stream {
        fn as_socket(&self) -> std::os::windows::io::BorrowedSocket<'_> {
            match *self {}
        }
    }

    impl Read for Stream {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            match *self {}
        }
    }

    impl Write for Stream {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            match *self {}
        }

        fn flush(&mut self) -> io::Result<()> {
            match *self {}
        }
    }

    pub(crate) enum Process {}

    impl Process {
        pub fn capture(_: &tty::Pty) -> io::Result<Process> {
            Err(io::ErrorKind::Unsupported.into())
        }

        pub fn end(&self) {
            match *self {}
        }

        pub fn pid(&self) -> u32 {
            match *self {}
        }

        pub fn master(&self) -> &File {
            match *self {}
        }

        pub fn resize(&self, _: crate::Size) -> io::Result<()> {
            match *self {}
        }

        pub fn wait_exit(&self) -> i32 {
            match *self {}
        }

        pub fn kill(&self) {
            match *self {}
        }

        pub fn is_gone(&self) -> bool {
            match *self {}
        }

        pub fn foreground(&self) -> crate::Foreground {
            match *self {}
        }

        pub fn folders(&self) -> Vec<std::path::PathBuf> {
            match *self {}
        }

        pub fn running(&self) -> crate::Running {
            match *self {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_variable_wins_and_bin_sh_is_the_fallback() {
        assert_eq!(shell_or_default(Some("/bin/bash".into())), "/bin/bash");
        assert_eq!(shell_or_default(None), "/bin/sh");
        assert_eq!(shell_or_default(Some("".into())), "/bin/sh");
    }
}

/// The children of a shell read in a made-up process folder (`children_running`).
#[cfg(all(test, target_os = "linux"))]
mod running_tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::unix::children_running;
    use crate::Running;

    const SHELL: u32 = 100;

    /// A made-up process folder: `<root>/<pid>/task/<tid>/children`, `<root>/<pid>/comm` and `<root>/<pid>/stat` in
    /// the kernel's formats (`stat`: pid, (name), state, ppid, group, 16 more fields, start time as the 22nd).
    struct Proc {
        dir: tempfile::TempDir,
    }

    impl Proc {
        fn new() -> Proc {
            let dir = tempfile::tempdir().unwrap();
            // Entries that are no process, as in the real folder.
            fs::write(dir.path().join("cpuinfo"), "model name : x\n").unwrap();
            fs::create_dir(dir.path().join("self")).unwrap();
            Proc { dir }
        }

        fn root(&self) -> &Path {
            self.dir.path()
        }

        /// The shell's thread `tid` with the given children file (none: the kernel has no such file).
        fn thread(&self, tid: u32, children: Option<&str>) -> PathBuf {
            let folder = self.root().join(format!("{SHELL}/task/{tid}"));
            fs::create_dir_all(&folder).unwrap();
            let file = folder.join("children");
            if let Some(children) = children {
                fs::write(&file, children).unwrap();
            }
            file
        }

        /// A process: its name (`comm`) and `stat` with parent `ppid` and start time `start` (clock ticks).
        fn process(&self, pid: u32, name: &str, ppid: u32, start: u64) {
            let folder = self.root().join(pid.to_string());
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("comm"), format!("{name}\n")).unwrap();
            let zeros = ["0"; 16].join(" ");
            fs::write(folder.join("stat"), format!("{pid} ({name}) S {ppid} {pid} {zeros} {start} 0 0\n")).unwrap();
        }
    }

    fn read(proc: &Proc) -> Running {
        children_running(proc.root(), SHELL, &mut || {})
    }

    // Break: one empty read taken as idle (`proc_tid_children(5)`: the list may be empty while a child is being
    // made). A bug. The first read is empty, a child appears before the second: the answer is `Background`; and with
    // no child at either read, `between` was called exactly once (two rounds) and the answer is `Idle`.
    #[test]
    fn a_child_seen_only_by_the_second_read_is_a_background_program_and_two_empty_reads_are_idle() {
        let proc = Proc::new();
        let file = proc.thread(SHELL, Some(""));
        proc.process(200, "sleep", SHELL, 10);
        let mut calls = 0;
        let seen = children_running(proc.root(), SHELL, &mut || {
            calls += 1;
            fs::write(&file, "200 ").unwrap();
        });
        assert_eq!(seen, Running::Background(Some("sleep".into())));
        assert_eq!(calls, 1);

        let quiet = Proc::new();
        quiet.thread(SHELL, Some(""));
        let mut calls = 0;
        assert_eq!(children_running(quiet.root(), SHELL, &mut || calls += 1), Running::Idle);
        assert_eq!(calls, 1, "two reads, one pause between them");
    }

    // Break: only the second read counts (a child that is gone again by then is dropped). A bug.
    #[test]
    fn a_child_seen_only_by_the_first_read_is_a_background_program() {
        let proc = Proc::new();
        let file = proc.thread(SHELL, Some("200 "));
        proc.process(200, "sleep", SHELL, 10);
        let seen = children_running(proc.root(), SHELL, &mut || fs::write(&file, "").unwrap());
        assert_eq!(seen, Running::Background(Some("sleep".into())));
    }

    // Break: only the shell's main thread is read (the kernel lists a child under the thread that forked it). A bug.
    // Also: the oldest child of all threads is named, by start time compared as a number (900 < 10000), not the
    // first listed, the lowest pid or the text order; a name with a space survives.
    #[test]
    fn a_child_of_a_second_thread_counts_and_the_oldest_child_of_all_threads_is_named() {
        let proc = Proc::new();
        proc.thread(SHELL, Some(""));
        proc.thread(101, Some("203 "));
        proc.process(203, "only", SHELL, 4500);
        assert_eq!(read(&proc), Running::Background(Some("only".into())));

        let proc = Proc::new();
        proc.thread(SHELL, Some("201 202 "));
        proc.thread(101, Some("203 "));
        proc.process(201, "newest", SHELL, 10000);
        proc.process(202, "my sleep", SHELL, 900);
        proc.process(203, "middle", SHELL, 4500);
        assert_eq!(read(&proc), Running::Background(Some("my sleep".into())));
    }

    // Break: an unreadable name makes the whole answer `Unknown` or `Idle`; the program runs, only its name is
    // missing. A bug.
    #[test]
    fn a_child_whose_name_cannot_be_read_is_a_background_program_without_a_name() {
        let proc = Proc::new();
        proc.thread(SHELL, Some("200 "));
        assert_eq!(read(&proc), Running::Background(None));
    }

    // Break: a child whose `stat` cannot be read (it ended between the two reads) is taken as the oldest, so the name
    // of a living child is lost. A bug.
    #[test]
    fn a_child_that_ended_before_its_stat_was_read_does_not_hide_the_name_of_a_living_one() {
        let proc = Proc::new();
        proc.thread(SHELL, Some("200 201 "));
        proc.process(201, "alive", SHELL, 900);
        assert_eq!(read(&proc), Running::Background(Some("alive".into())));
    }

    // Break: the scan runs in both rounds (two scans of the whole table on the probe's path). A bug:
    // a scan has no fork gap, so its answer stands and `between` is never called.
    #[test]
    fn without_the_children_file_the_table_is_scanned_once() {
        let proc = Proc::new();
        proc.thread(SHELL, None);
        proc.process(SHELL, "sh", 1, 50);
        let mut calls = 0;
        assert_eq!(children_running(proc.root(), SHELL, &mut || calls += 1), Running::Idle);
        assert_eq!(calls, 0);
    }

    // Break: a missing children file (a kernel without it) read as "no children" (idle). A bug. The scan of the
    // `stat` files finds the children by parent pid and names the oldest by start time; other processes and the
    // entries that are no process are not children.
    #[test]
    fn without_the_children_file_the_stat_scan_finds_the_children_of_the_shell() {
        let proc = Proc::new();
        proc.thread(SHELL, None);
        proc.process(SHELL, "sh", 1, 50);
        proc.process(200, "newer", SHELL, 9000);
        proc.process(201, "older", SHELL, 800);
        proc.process(300, "other", 1, 1);
        proc.process(301, "grandchild", 200, 2);
        assert_eq!(read(&proc), Running::Background(Some("older".into())));
    }

    // Break: a missing children file and an unreadable `stat` read as idle (the dangerous default). A bug.
    #[test]
    fn without_the_children_file_an_unreadable_stat_makes_the_answer_unknown() {
        let proc = Proc::new();
        proc.thread(SHELL, None);
        proc.process(SHELL, "sh", 1, 50);
        // A folder where the file should be: reading it fails.
        let broken = proc.root().join("400");
        fs::create_dir_all(broken.join("stat")).unwrap();
        assert_eq!(read(&proc), Running::Unknown);
    }

    // Break: every read error is taken for "the file is missing" (the scan then answers idle), or a failed read is
    // skipped. A children file that exists but cannot be read is a failed read. A bug.
    #[test]
    fn a_children_file_that_cannot_be_read_makes_the_answer_unknown() {
        let proc = Proc::new();
        proc.thread(SHELL, None);
        fs::create_dir(proc.root().join(format!("{SHELL}/task/{SHELL}/children"))).unwrap();
        assert_eq!(read(&proc), Running::Unknown);
    }

    // Break: an unreadable process folder answers `Idle` (the dangerous default). A bug.
    #[test]
    fn an_unreadable_process_folder_is_unknown_never_idle() {
        let gone = tempfile::tempdir().unwrap().path().join("no-such-root");
        assert_eq!(children_running(&gone, SHELL, &mut || {}), Running::Unknown);
        let empty = Proc::new();
        assert_eq!(read(&empty), Running::Unknown, "the shell's own folder is not there");
    }
}
