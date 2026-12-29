//! The process behind the question for the shell's `PATH`.

#[cfg(unix)]
pub(crate) use unix::ask_path;

#[cfg(not(unix))]
pub(crate) fn ask_path(
    _: &str,
    _: &str,
    _: &[(std::ffi::OsString, std::ffi::OsString)],
    _: &std::path::Path,
    _: [&str; 2],
    _: std::time::Duration,
) -> crate::lookup::AskedPath {
    crate::lookup::AskedPath::NotAsked
}

#[cfg(unix)]
mod unix {
    #[cfg(target_os = "linux")]
    use std::collections::HashSet;
    use std::ffi::OsString;
    use std::io::{self, ErrorKind, Read};
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::{Child, ChildStdout, Command, Stdio};
    use std::time::{Duration, Instant};

    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    use rustix::process::{Pid, Signal, kill_process_group, setsid};
    #[cfg(target_os = "linux")]
    use rustix::process::{PidfdFlags, pidfd_open, pidfd_send_signal};

    use crate::lookup::AskedPath;
    #[cfg(target_os = "linux")]
    use crate::os::unix::stat_fields;

    const POLL: Duration = Duration::from_millis(5);
    /// How long the hang-up has before the kill.
    const HANG_UP: Duration = Duration::from_millis(200);
    /// Of the output after a mark: no `PATH` is longer.
    const KEPT: usize = 64 * 1024;
    const MOST: usize = 4 * 1024 * 1024;
    #[cfg(target_os = "linux")]
    const PASSES: usize = 8;

    /// Runs `line` in `shell`, started as a terminal starts it, and reads the line it prints between the two `marks`.
    /// The shell gets `env` and nothing else, and its own session: with a controlling terminal a shell in a group of
    /// its own is stopped by SIGTTIN.
    pub(crate) fn ask_path(
        shell: &str,
        line: &str,
        env: &[(OsString, OsString)],
        home: &Path,
        marks: [&str; 2],
        bound: Duration,
    ) -> AskedPath {
        let deadline = Instant::now() + bound;
        let mut command = Command::new(shell);
        command
            .args(crate::os::shell_arguments(shell))
            .args(["-i", "-c", line])
            .env_clear()
            .envs(env.iter().map(|(name, value)| (name, value)))
            .current_dir(home)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // On Linux a terminal's shell gets none from the host, which closed them; this one starts from the window's process.
        crate::os::keep_inherited_descriptors_from_children();
        // SAFETY: `setsid` is async-signal-safe and uses no memory of the parent.
        unsafe { command.pre_exec(|| setsid().map(|_| ()).map_err(io::Error::from)) };
        let Ok(mut child) = command.spawn() else { return AskedPath::NoAnswer };
        let Some(mut output) = child.stdout.take() else { return AskedPath::NoAnswer };
        let answer = read_answer(&mut output, marks.map(str::as_bytes), deadline);
        let leader = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        // The answer goes to the caller now; what the start files run behind the shell has until the bound.
        let ending = std::thread::Builder::new().spawn(move || end_at(child, output, leader, deadline));
        // With no thread to be had there is no later, so the kill is now.
        if ending.is_err()
            && let Some(leader) = leader
        {
            signal_session(leader, Signal::KILL);
        }
        match answer {
            Some(path) => AskedPath::Answered(OsString::from_vec(path)),
            None => AskedPath::NoAnswer,
        }
    }

    /// Ends at `deadline` what is left of the session of `child`: the hang-up lets it tidy up, then the kill.
    fn end_at(mut child: Child, mut output: ChildStdout, leader: Option<Pid>, deadline: Instant) {
        // Read on, so that what writes behind the shell is not cut by a closed pipe.
        let mut unread = [0; 8 * 1024];
        while Instant::now() < deadline {
            if !matches!(output.read(&mut unread), Ok(1..)) {
                std::thread::sleep(POLL);
            }
        }
        // The shell is not collected yet, so its number, which names the session, cannot have passed to another process.
        if let Some(leader) = leader {
            signal_session(leader, Signal::HUP);
            std::thread::sleep(HANG_UP);
            signal_session(leader, Signal::KILL);
        }
        let _ = child.wait();
    }

    /// Signals the shell's group and, on Linux, every process of its session: a job in a group of its own is not
    /// reached through the shell's.
    fn signal_session(leader: Pid, signal: Signal) {
        // An error means nothing is left to signal.
        let _ = kill_process_group(leader, signal);
        #[cfg(target_os = "linux")]
        signal_members(leader, signal);
    }

    #[cfg(target_os = "linux")]
    fn signal_members(session: Pid, signal: Signal) {
        let proc = Path::new("/proc");
        let mut signalled = HashSet::new();
        // A process can start another while the table is read, so it is read until it shows nothing new.
        for _ in 0..PASSES {
            let before = signalled.len();
            let Ok(entries) = std::fs::read_dir(proc) else { return };
            for entry in entries.flatten() {
                let Some(number) = entry.file_name().to_str().and_then(|name| name.parse().ok()) else { continue };
                let Some(pid) = Pid::from_raw(number) else { continue };
                let Ok(handle) = pidfd_open(pid, PidfdFlags::empty()) else { continue };
                // Read after the handle is taken, so the signal cannot reach a later process of the same number.
                let is_member = stat_fields(proc, number as u32)
                    .is_some_and(|stat| stat.session == session.as_raw_nonzero().get() as u32);
                if is_member && signalled.insert(number) {
                    let _ = pidfd_send_signal(&handle, signal);
                }
            }
            if signalled.len() == before {
                return;
            }
        }
    }

    /// The one line between the two `marks`. It does not wait for the end of the output, which a program that left the
    /// shell's group can hold open for ever, and it never blocks in a read.
    fn read_answer(output: &mut ChildStdout, [open, close]: [&[u8]; 2], deadline: Instant) -> Option<Vec<u8>> {
        fcntl_setfl(&output, fcntl_getfl(&output).ok()? | OFlags::NONBLOCK).ok()?;
        let mut chunk = [0; 8 * 1024];
        let mut kept = Vec::new();
        let mut marked = false;
        let mut total = 0;
        while Instant::now() < deadline {
            let read = match output.read(&mut chunk) {
                Ok(0) => return None,
                Ok(read) => read,
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(POLL);
                    continue;
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return None,
            };
            total += read;
            if total > MOST {
                return None;
            }
            kept.extend_from_slice(&chunk[..read]);
            if let Some(end) = find_last(&kept, close) {
                let start = find_last(&kept[..end], open).map(|at| at + open.len());
                let between = &kept[start.or(marked.then_some(0))?..end];
                let line = between.strip_suffix(b"\n")?;
                return (line.len() <= KEPT && !line.contains(&b'\n')).then(|| line.to_vec());
            }
            if let Some(at) = find_last(&kept, open) {
                kept.drain(..at + open.len());
                marked = true;
            }
            if !marked {
                // The end may be the start of a mark.
                kept.drain(..kept.len().saturating_sub(open.len() - 1));
            } else if kept.len() > KEPT + close.len() {
                return None;
            }
        }
        None
    }

    fn find_last(text: &[u8], mark: &[u8]) -> Option<usize> {
        text.windows(mark.len()).rposition(|window| window == mark)
    }
}
