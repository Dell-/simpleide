//! What differs per operating system: the default shell and ending a shell with its programs.

use std::ffi::OsString;
use std::time::Duration;

use alacritty_terminal::tty;

mod host;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "macos", windows, test))]
mod list;
mod login;
#[cfg(target_os = "macos")]
mod mac;
mod program;
mod shell_env;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_access;
#[cfg(any(windows, test))]
mod windows_command;
#[cfg(any(windows, test))]
mod windows_elevation;
#[cfg(windows)]
mod windows_console;
#[cfg(windows)]
mod windows_helper;
mod windows_shell;
/// The host's transport, for the tests of the system whose own it is.
#[cfg(feature = "test-support")]
pub mod test_transport {
    #[cfg(windows)]
    pub use super::windows::socket::{Listener, Stream};
    #[cfg(windows)]
    pub use super::windows_helper::start_helper;
    #[cfg(windows)]
    pub use crate::host_pty::{ExitSignal, HostPty};
    #[cfg(windows)]
    pub use crate::host::TestShell;
    #[cfg(windows)]
    pub use super::windows_access::{
        check_folder, give_socket_to_user, is_own_socket, same_sids, set_test_failing_call, test_group_in_force,
        test_machine_number, test_witnesses,
    };

    #[cfg(windows)]
    pub fn file_identity(path: &std::path::Path) -> Option<(u64, u64)> {
        super::host::file_identity(path)
    }

    #[cfg(windows)]
    pub fn is_self_or_gone(pid: u32) -> bool {
        super::host::is_self_or_gone(pid)
    }

    #[cfg(windows)]
    pub fn peer(stream: &Stream) -> std::io::Result<(u32, u32)> {
        super::host::peer(stream)
    }
}
pub use host::{MACOS, close_inherited_descriptors, folder_fault, on_this_system, starts_shells, window_rights};
pub use windows_shell::{ShellCommand, shell_command, windows_shell};
pub(crate) use windows_shell::shell_folder;
pub(crate) use host::{
    CHILD_EVENT_TOKEN, READ_WRITE_TOKEN, RuntimeFault, accept_until, check_runtime, file_identity, helper_problem,
    inheritance_lock, is_own_socket,
    is_self_or_gone, keep_inherited_descriptors_from_children, on_stop_signals, pair_in, path_bytes,
    path_from_bytes, peer, peer_closed, raise_open_files, set_read_limit,
    set_write_limit, socket_fits,
};

#[cfg(feature = "test-support")]
thread_local! {
    static TEST_JOB_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(feature = "test-support")]
thread_local! {
    static TEST_LIBRARY_RULE_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// From now on the system refuses this thread the rule on where libraries are looked for. Only Windows has the rule.
#[cfg(feature = "test-support")]
pub fn set_test_library_rule_fails(fails: bool) {
    TEST_LIBRARY_RULE_FAILS.set(fails);
}

/// From now on no shell that this thread starts can be put in its job. Only Windows has jobs.
#[cfg(feature = "test-support")]
pub fn set_test_job_fails(fails: bool) {
    TEST_JOB_FAILS.set(fails);
}

/// How long a shell has to obey the end of its terminal before it is killed.
const KILL_AFTER: Duration = Duration::from_secs(2);

/// The shell named by `SHELL`, else `/bin/sh`.
#[cfg(not(windows))]
pub fn default_shell() -> String {
    shell_or_default(std::env::var_os("SHELL"))
}

#[cfg(windows)]
pub fn default_shell() -> String {
    static KEPT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    let shell = windows_shell::kept_shell(&KEPT, &|name| std::env::var_os(name), &|file| file.is_file(), &system_folder());
    shell.to_string_lossy().into_owned()
}

/// Asked of the system: a variable that names it can be set by whoever started the app.
#[cfg(windows)]
fn system_folder() -> std::path::PathBuf {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = [0u16; 260];
    // SAFETY: the call writes at most the length it is given.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    // An empty folder leaves a shell without a whole path, which the start refuses and names.
    OsString::from_wide(buffer.get(..length).unwrap_or_default()).into()
}

pub(crate) fn shell_or_default(shell_var: Option<OsString>) -> String {
    match shell_var {
        Some(shell) if !shell.is_empty() => shell.to_string_lossy().into_owned(),
        _ => "/bin/sh".into(),
    }
}

pub(crate) use login::{missing_lang, shell_arguments};
pub(crate) use program::running_system;
pub(crate) use shell_env::ask_path;

/// Only Windows hands "ignore Ctrl+C" down from a process to all it starts.
#[cfg(not(windows))]
pub(crate) fn heed_ctrl_c() {}

/// Only Windows looks for the library that opens a pseudoterminal by its name.
#[cfg(not(windows))]
pub(crate) fn restrict_library_search() -> std::io::Result<()> {
    Ok(())
}

/// The options of a pseudoterminal that say which program it starts, written as this system reads it.
pub(crate) fn shell_options(shell: &str, more_arguments: Vec<String>) -> std::io::Result<tty::Options> {
    let mut arguments = shell_arguments(shell);
    arguments.extend(more_arguments);
    let command = shell_command(running_system(), shell, arguments)?;
    Ok(tty::Options {
        shell: Some(tty::Shell::new(command.program, command.args)),
        #[cfg(windows)]
        escape_args: command.escape_args,
        ..tty::Options::default()
    })
}

#[cfg(unix)]
pub use unix::HelperProcess;
#[cfg(unix)]
pub(crate) use unix::{Listener, Process, Stream, exit_status, is_executable, own_uid, spawn_detached};
#[cfg(windows)]
pub use windows_helper::HelperProcess;
#[cfg(windows)]
pub(crate) use windows_helper::spawn_detached;
#[cfg(windows)]
pub(crate) use windows::{
    Listener, Process, Stream, exit_status, heed_ctrl_c, is_executable, own_uid, restrict_library_search,
};

#[cfg(unix)]
mod unix {
    use std::fs::File;
    use std::io;
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard};

    use alacritty_terminal::tty;
    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    use rustix::process::{
        Pid, Signal, WaitId, WaitIdOptions, getuid, kill_process_group, setsid, test_kill_process,
        test_kill_process_group, waitid,
    };
    use rustix::termios::{Winsize, tcgetpgrp, tcsetwinsize};

    #[cfg(target_os = "linux")]
    use super::linux::program_name;
    use super::KILL_AFTER;
    #[cfg(target_os = "macos")]
    use super::mac::{children_running, program_name};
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

    pub struct HelperProcess(Child);

    impl HelperProcess {
        pub fn id(&self) -> u32 {
            self.0.id()
        }

        pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
            self.0.try_wait()
        }

        pub fn wait(&mut self) -> io::Result<ExitStatus> {
            self.0.wait()
        }

        pub fn kill(&mut self) -> io::Result<()> {
            self.0.kill()
        }
    }

    /// Starts `helper --runtime <runtime>` detached from the caller: its own session, so the window's terminal
    /// and its hang-up never reach it, and standard input, output and error to null, so it holds none of the app's pipes.
    pub(crate) fn spawn_detached(helper: &Path, runtime: &Path, env: &[(String, String)]) -> io::Result<HelperProcess> {
        let mut command = Command::new(helper);
        command.envs(env.iter().map(|(name, value)| (name, value)));
        command.arg("--runtime").arg(runtime).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // SAFETY: `setsid` is async-signal-safe and uses no memory of the parent.
        unsafe { command.pre_exec(|| setsid().map(|_| ()).map_err(io::Error::from)) };
        command.spawn().map(HelperProcess)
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
    pub(super) struct Stat {
        parent: u32,
        pub(super) session: u32,
        started: u64,
    }

    /// The parent pid, the session and the start time in `<root>/<pid>/stat`: fields after the name, which may itself hold spaces.
    #[cfg(target_os = "linux")]
    pub(super) fn stat_fields(root: &Path, pid: u32) -> Option<Stat> {
        parse_stat(&std::fs::read_to_string(root.join(pid.to_string()).join("stat")).ok()?)
    }

    #[cfg(target_os = "linux")]
    fn parse_stat(stat: &str) -> Option<Stat> {
        let mut fields = stat.rsplit(')').next()?.split_whitespace();
        let parent = fields.nth(1)?.parse().ok()?;
        let session = fields.nth(1)?.parse().ok()?;
        let started = fields.nth(15)?.parse().ok()?;
        Some(Stat { parent, session, started })
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn program_name(_: Pid) -> Option<String> {
        None
    }

    /// The shell process of a session, its terminal's master side and the process groups found when it was ended.
    /// Once the shell is gone the terminal has no foreground group any more, so they are asked only once.
    pub(crate) struct Process {
        pid: Pid,
        master: File,
        ending: Arc<Mutex<Vec<Pid>>>,
        /// The shell is reaped, so its number, and its group's, may be another process's.
        exited: AtomicBool,
    }

    impl Process {
        pub fn capture(pty: &tty::Pty) -> io::Result<Process> {
            let pid =
                i32::try_from(pty.child().id()).ok().and_then(Pid::from_raw).ok_or(io::ErrorKind::InvalidInput)?;
            Ok(Process { pid, master: pty.file().try_clone()?, ending: Arc::default(), exited: AtomicBool::new(false) })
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

        /// Makes the terminal's master side one a thread can block on, and gives the terminal back.
        /// `alacritty_terminal` makes it non-blocking; the flag belongs to the open file, so every copy of it changes.
        pub fn make_blocking(&mut self, pty: tty::Pty) -> io::Result<tty::Pty> {
            fcntl_setfl(&self.master, fcntl_getfl(&self.master)? - OFlags::NONBLOCK)?;
            Ok(pty)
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

        pub fn shell_exited(&self) {
            self.exited.store(true, Ordering::Release);
        }

        fn has_exited(&self) -> bool {
            self.exited.load(Ordering::Acquire)
        }

        /// Hang-up to the shell's and the foreground process group; the kill signal to both after 2 s if still alive.
        pub fn end(&self) {
            if self.has_exited() {
                return;
            }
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
                #[cfg(target_os = "macos")]
                Foreground::Shell => children_running(self.pid),
                #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                Foreground::Shell => crate::Running::Unknown,
            }
        }

        /// The shell and the groups found by `end` no longer exist.
        pub fn is_gone(&self) -> bool {
            (self.has_exited() || test_kill_process(self.pid).is_err()) && alive(&self.ending).is_empty()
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

#[cfg(all(test, unix))]
mod ending_tests {
    use std::time::{Duration, Instant};

    use alacritty_terminal::event::WindowSize;
    use alacritty_terminal::tty;

    use super::unix::Process;

    // Bug: a shell reported ended hides a program of its groups that ignored the hang-up, and the window's close
    // neither waits for it nor kills it.
    #[test]
    fn a_shell_reported_ended_is_not_gone_while_a_group_it_was_ended_with_lives() {
        let dir = tempfile::tempdir().unwrap();
        let ready = dir.path().join("ready");
        let script = format!("trap '' HUP; echo > '{}'; exec sleep 30", ready.display());
        let shell = tty::Shell::new("/bin/sh".into(), vec!["-c".into(), script]);
        let options = tty::Options { shell: Some(shell), ..Default::default() };
        let size = WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 17 };
        let pty = tty::new(&options, size, 0).unwrap();
        let process = Process::capture(&pty).unwrap();
        let started = Instant::now();
        while !ready.exists() {
            assert!(started.elapsed() < Duration::from_secs(5), "the program never started");
            std::thread::sleep(Duration::from_millis(10));
        }
        process.end();
        process.shell_exited();
        let gone = process.is_gone();
        process.kill();
        // Dropping the terminal reaps the program.
        drop(pty);
        assert!(!gone, "gone while its program ran");
        assert!(process.is_gone());
    }
}
