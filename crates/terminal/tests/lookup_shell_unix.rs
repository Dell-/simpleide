//! The question for the `PATH` of the user's shell. Every shell starts with a made-up home (`HOME` and the four XDG
//! homes together) in a temporary folder; a program the question must not run leaves a record when it is run. Linux.
#![cfg(target_os = "linux")]

mod temp_home;

use std::ffi::OsString;
use std::os::fd::AsRawFd;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rustix::io::{FdFlags, fcntl_dupfd_cloexec, fcntl_setfd};
use rustix::process::{Pid, Signal, kill_process};
use temp_home::temp_home_env;
use terminal::lookup::{AskedPath, BOUND, path_of_shell, shell_of};

const SYSTEM_PATH: &str = "/usr/bin:/bin";
const LIMIT: Duration = Duration::from_secs(10);
/// Long enough that only a hang reaches it.
const LONG: Duration = Duration::from_secs(10);

/// Script files are written and executed in this process: one test at a time ("text file busy"), as any test's start of
/// a shell can hold another's script open.
static SCRIPTS: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    SCRIPTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The bash of this machine, else a visible skip (never a silent pass).
fn bash() -> Option<String> {
    let found = ["/bin/bash", "/usr/bin/bash"].into_iter().find(|p| Path::new(p).exists());
    if found.is_none() {
        eprintln!("SKIPPED: bash is not installed, the start-file cases need it");
    }
    found.map(str::to_string)
}

/// A temporary root with `home/` (HOME, holding `.bashrc`) and `bin/` (a folder off the system's `PATH`). `{root}` in
/// the start file is that root.
struct Rig {
    _dir: tempfile::TempDir,
    root: PathBuf,
    bash: String,
    _alone: MutexGuard<'static, ()>,
}

impl Rig {
    fn new(bashrc: &str) -> Option<Rig> {
        let bash = bash()?;
        let _alone = alone();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join("home/.bashrc"), bashrc.replace("{root}", root.to_str().unwrap())).unwrap();
        Some(Rig { _dir: dir, root, bash, _alone })
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn env(&self) -> Vec<(OsString, OsString)> {
        let mut env = temp_home_env(&self.root);
        env.push(("PATH".into(), SYSTEM_PATH.into()));
        env.into_iter().map(|(name, value)| (name.into(), value.into())).collect()
    }

    fn ask(&self, bound: Duration) -> (AskedPath, Duration) {
        ask(&self.bash, self.env(), bound)
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.home().join(file)).expect("the start file wrote it")
    }
}

/// The question on a thread, so a hang is a test failure and not a stuck run; also gives the time it took.
fn ask(shell: &str, env: Vec<(OsString, OsString)>, bound: Duration) -> (AskedPath, Duration) {
    let shell = shell.to_string();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let began = Instant::now();
        let answer = path_of_shell(&shell, &env, bound);
        let _ = tx.send((answer, began.elapsed()));
    });
    rx.recv_timeout(bound + LIMIT).expect("the question returns within its bound plus the time to end the group")
}

/// A script that leaves `<file>.record` beside it when run.
fn write_program(file: &Path) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, "#!/bin/sh\n: > \"$0.record\"\n").unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The processes of `session` that still run: the ended and not yet collected ones are not among them.
fn running_in(session: i32) -> Vec<i32> {
    let in_session = |pid: &i32| {
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
        // `pid (comm) state ppid pgrp session ...`
        let after: Vec<&str> = stat.rsplit_once(')').unwrap().1.split_whitespace().collect();
        after[0] != "Z" && after[3] == session.to_string()
    };
    let entries = fs::read_dir("/proc").unwrap();
    entries.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok()).filter(in_session).collect()
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < Duration::from_secs(3), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn folders(answer: &AskedPath) -> Vec<PathBuf> {
    let AskedPath::Answered(path) = answer else { panic!("no answer: {answer:?}") };
    std::env::split_paths(path).collect()
}

// Bugs: printed text taken for the PATH; a full pipe blocks the shell until the bound; the question starts what it finds.
#[test]
fn shell_path_holds_the_added_folder_and_nothing_that_was_printed() {
    let Some(rig) = Rig::new(
        "export PATH=\"{root}/bin:$PATH\"\nprintf 'noise %s\\n' {1..20000}\necho PATH=/evil\nprintf 'no line end'\n\
         trap 'echo -ne \"\\033]0;$BASH_COMMAND\\007\"' DEBUG\n",
    ) else {
        return;
    };
    let program = rig.root.join("bin/side-stand-in");
    write_program(&program);
    let (answer, _) = rig.ask(BOUND);
    let expected = format!("{}/bin:{SYSTEM_PATH}", rig.root.display());
    assert_eq!(answer, AskedPath::Answered(expected.into()));
    assert!(!program.with_extension("record").exists(), "the question ran a program it found");
}

// Bug: what the shell prints around each command (a trap of the start file) is read as the PATH.
#[test]
fn shell_path_a_line_printed_between_the_commands_is_never_the_answer() {
    for trap in ["echo \"$BASH_COMMAND\"", "printf '> '", "echo /evil"] {
        let Some(rig) = Rig::new(&format!("trap {} DEBUG\n", quoted(trap))) else { return };
        let (answer, _) = rig.ask(BOUND);
        let real = AskedPath::Answered(SYSTEM_PATH.into());
        assert!(answer == AskedPath::NoAnswer || answer == real, "{trap}: {answer:?}");
    }
}

// Bug: a second line between the two marks (a job that prints at that moment) is taken for the PATH, or the PATH after
// it is.
#[test]
fn shell_path_two_lines_between_the_marks_are_no_answer() {
    let _alone = alone();
    let dir = tempfile::tempdir().unwrap();
    let shell = dir.path().join("stand-in-shell");
    fs::write(&shell, "#!/bin/sh\neval \"$3\" | /usr/bin/awk '{ print } NR == 1 { print \"/evil\" }'\n").unwrap();
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();
    let env = vec![("HOME".into(), dir.path().into()), ("PATH".into(), SYSTEM_PATH.into())];
    let (answer, _) = ask(shell.to_str().unwrap(), env, BOUND);
    assert_eq!(answer, AskedPath::NoAnswer);
}

// Bug: output without an end, or a line too long to be a PATH, is collected without limit or read as the answer.
#[test]
fn shell_path_output_past_the_limits_is_no_answer() {
    for (what, bashrc) in [
        ("more than 4 MiB in all", "/usr/bin/head -c 5000000 /dev/zero\n"),
        ("a line over 64 KiB", "printf -v long '%070000d' 0\nexport PATH=\"$long:$PATH\"\n"),
    ] {
        let Some(rig) = Rig::new(bashrc) else { return };
        let (answer, took) = rig.ask(LONG);
        assert_eq!(answer, AskedPath::NoAnswer, "{what}");
        assert!(took < LONG, "{what}: waited out the bound");
    }
}

// Bug: the test process's own home or XDG folders (in the app: a variable that was not given) reach the shell.
#[test]
fn shell_path_the_shell_gets_the_given_variables_and_no_others() {
    let Some(rig) = Rig::new("/usr/bin/env > \"$HOME/env\"\n") else { return };
    let mut env = rig.env();
    env.push(("SIDE_EXTRA".into(), "yes".into()));
    let given = env.clone();
    env.push(("TERM".into(), "dumb".into()));
    let (answer, _) = ask(&rig.bash, env, BOUND);
    assert!(matches!(answer, AskedPath::Answered(_)), "{answer:?}");

    let mut expected: Vec<String> =
        given.iter().map(|(name, value)| format!("{}={}", name.to_str().unwrap(), value.to_str().unwrap())).collect();
    expected.extend(
        [
            "TERM=xterm-256color",
            "COLORTERM=truecolor",
            "CLAUDE_CODE_FORCE_SYNC_OUTPUT=1",
            "DISABLE_AUTO_UPDATE=true",
            "ZSH_TMUX_AUTOSTART=false",
            "SIMPLE_IDE_RESOLVING_ENVIRONMENT=1",
        ]
        .map(String::from),
    );
    let of_the_shell = ["PWD=", "SHLVL=", "_=", "OLDPWD="];
    let mut got: Vec<String> = rig
        .read("env")
        .lines()
        .filter(|line| !of_the_shell.iter().any(|name| line.starts_with(name)))
        .map(String::from)
        .collect();
    got.sort();
    expected.sort();
    assert_eq!(got, expected);
}

// Bug: without a home bash takes it from the password file and runs the user's real start files.
#[test]
fn shell_path_without_an_absolute_home_no_shell_is_started() {
    let _alone = alone();
    let dir = tempfile::tempdir().unwrap();
    let shell = dir.path().join("stand-in-shell");
    write_program(&shell);
    let record = shell.with_extension("record");
    let shell = shell.to_str().unwrap();
    let path: (OsString, OsString) = ("PATH".into(), SYSTEM_PATH.into());
    for env in [vec![path.clone()], vec![path.clone(), ("HOME".into(), "home".into())]] {
        let (answer, _) = ask(shell, env.clone(), BOUND);
        assert_eq!(answer, AskedPath::NotAsked, "{env:?}");
        assert!(!record.exists(), "{env:?}: the shell was started");
    }
    let (answer, _) = ask(shell, vec![path, ("HOME".into(), dir.path().into())], BOUND);
    assert_eq!(answer, AskedPath::NoAnswer);
    assert!(record.exists(), "with a home the stand-in is started, so its record shows a start");
}

// Bug: a project folder's hook adds to the answer because the shell starts in the caller's folder.
#[test]
fn shell_path_the_shell_starts_in_the_home() {
    let Some(rig) = Rig::new("pwd -P > \"$HOME/pwd\"\n") else { return };
    rig.ask(BOUND);
    assert_eq!(rig.read("pwd").trim_end(), rig.home().to_str().unwrap());
}

// Bugs: the app hangs at its start; shells pile up, or their jobs do (with job control each has a group of its own);
// a shell with a controlling terminal is stopped; a job is killed without the hang-up that lets it tidy up.
#[test]
fn shell_path_past_the_bound_is_no_answer_and_leaves_no_process() {
    for job_control in ["", "set -m\n"] {
        let Some(rig) = Rig::new(&format!(
            "{job_control}echo $$ > \"$HOME/shell.pid\"\nread -r stat < /proc/$$/stat\necho \"$stat\" > \"$HOME/shell.stat\"\n\
             (trap 'echo > \"$HOME/hung-up\"; exit' HUP; sleep 31 & wait) &\n(trap '' HUP; exec sleep 34) &\nsleep 32\n",
        )) else {
            return;
        };
        let bound = Duration::from_secs(1);
        let (answer, took) = rig.ask(bound);
        assert_eq!(answer, AskedPath::NoAnswer);
        assert!(took >= bound, "answered in {took:?}, before the bound");
        assert!(took < bound + Duration::from_secs(3), "answered after {took:?}, far past the bound");
        let pid: i32 = rig.read("shell.pid").trim().parse().unwrap();
        // `pid (comm) state ppid pgrp session ...`; the fields after the last `)`.
        let stat = rig.read("shell.stat");
        let after: Vec<&str> = stat.rsplit_once(')').unwrap().1.split_whitespace().collect();
        let (pgrp, session): (i32, i32) = (after[2].parse().unwrap(), after[3].parse().unwrap());
        assert_eq!((pgrp, session), (pid, pid), "the question runs in its own session");
        wait_until(&format!("{job_control:?}: processes of session {pid} still run"), || running_in(pid).is_empty());
        assert!(rig.home().join("hung-up").exists(), "{job_control:?}: killed without a hang-up");
    }
}

// Bug: a job that the start file leaves behind, in a group of its own, outlives an answered question.
#[test]
fn shell_path_after_the_answer_nothing_of_the_session_outlives_the_bound() {
    let Some(rig) = Rig::new("echo $$ > \"$HOME/shell.pid\"\nset -m\nsleep 33 &\n") else { return };
    let bound = Duration::from_secs(1);
    let (answer, _) = rig.ask(bound);
    assert_eq!(answer, AskedPath::Answered(SYSTEM_PATH.into()));
    let pid: i32 = rig.read("shell.pid").trim().parse().unwrap();
    std::thread::sleep(bound);
    wait_until(&format!("processes of session {pid} still run"), || running_in(pid).is_empty());
}

// Bugs: what a start file does behind itself (renewing a cache) is cut at the answer, by the kill or by the closed
// output; the caller waits for it.
#[test]
fn shell_path_the_answer_does_not_wait_and_does_not_cut_what_runs_behind() {
    let Some(rig) = Rig::new("(sleep 2; echo noise; echo done > \"$HOME/late\") &\n") else { return };
    let (answer, took) = rig.ask(LONG);
    assert_eq!(answer, AskedPath::Answered(SYSTEM_PATH.into()));
    assert!(took < Duration::from_secs(2), "answered after {took:?}");
    wait_until("the work behind the shell was cut", || rig.home().join("late").exists());
}

// Bug: the read waits for the end of the pipe, which a program that left the shell's group holds for ever.
#[test]
fn shell_path_does_not_wait_for_a_program_that_keeps_the_output_open() {
    let Some(rig) = Rig::new(
        "/usr/bin/setsid /bin/sh -c 'echo $$ > \"$HOME/held.pid\"; exec sleep 30' &\n\
         while [ ! -s \"$HOME/held.pid\" ]; do sleep 0.01; done\n",
    ) else {
        return;
    };
    let (answer, took) = rig.ask(LONG);
    let held = Pid::from_raw(rig.read("held.pid").trim().parse().unwrap()).unwrap();
    kill_process(held, Signal::KILL).expect("the program outlived the question");
    assert_eq!(answer, AskedPath::Answered(SYSTEM_PATH.into()));
    assert!(took < Duration::from_secs(5), "took {took:?}");
}

// Bug: a start file that asks a question hangs until the bound.
#[test]
fn shell_path_a_start_file_that_reads_input_gets_end_of_file() {
    let Some(rig) = Rig::new("read -r line\nread -r line\n") else { return };
    let (answer, took) = rig.ask(LONG);
    assert_eq!(answer, AskedPath::Answered(SYSTEM_PATH.into()));
    assert!(took < Duration::from_secs(5), "took {took:?}: the shell waited for input");
}

// Bugs: a shell that cannot start is read as an answer; only bash works.
#[test]
fn shell_path_a_missing_shell_is_no_answer_and_sh_is_answered() {
    let _alone = alone();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::create_dir_all(root.join("home")).unwrap();
    let mut env: Vec<(OsString, OsString)> =
        temp_home_env(&root).into_iter().map(|(name, value)| (name.into(), value.into())).collect();
    env.push(("PATH".into(), SYSTEM_PATH.into()));
    let missing = root.join("no-such-shell");
    let (answer, _) = ask(missing.to_str().unwrap(), env.clone(), BOUND);
    assert_eq!(answer, AskedPath::NoAnswer);

    let file = root.join("home/shrc");
    fs::write(&file, format!("PATH=\"{}/bin:$PATH\"\n", root.display())).unwrap();
    env.push(("ENV".into(), file.into()));
    let (answer, _) = ask("/bin/sh", env, BOUND);
    assert_eq!(folders(&answer)[0], root.join("bin"));
}

// Bugs: a program that only the shell's PATH has is not found (a package manager's line in the start file); a folder
// off that PATH is taken for one on it.
#[test]
fn shell_path_has_the_folder_a_package_managers_line_adds_and_no_other() {
    let Some(rig) = Rig::new("eval \"$('{root}/brew/bin/brew' shellenv)\"\n") else { return };
    let (added, other) = (rig.root.join("brew/bin"), rig.root.join("other/bin"));
    fs::create_dir_all(&added).unwrap();
    let manager = added.join("brew");
    fs::write(&manager, format!("#!/bin/sh\necho 'export PATH=\"{}:$PATH\";'\n", added.display())).unwrap();
    fs::set_permissions(&manager, fs::Permissions::from_mode(0o755)).unwrap();
    write_program(&added.join("side-stand-in"));
    write_program(&other.join("side-other"));
    let (answer, _) = rig.ask(BOUND);
    let folders = folders(&answer);
    assert!(folders.iter().any(|folder| folder.join("side-stand-in").is_file()), "{folders:?}");
    assert!(folders.contains(&added), "{folders:?}");
    assert!(!folders.contains(&other), "{folders:?}");
}

// Bug: the question goes to another shell than the one a terminal starts.
#[test]
fn shell_path_asks_the_shell_a_terminal_starts() {
    let of = |value: Option<&str>| shell_of(&|name| value.filter(|_| name == "SHELL").map(OsString::from));
    assert_eq!(of(Some("/opt/side/zsh")), "/opt/side/zsh");
    assert_eq!(of(Some("")), "/bin/sh");
    assert_eq!(of(None), "/bin/sh");
}

// Bug: a program left behind by a start file holds the lock or the pipe of whoever started the app, after the app has
// ended.
#[test]
fn shell_path_the_shell_gets_no_descriptor_the_app_was_started_with() {
    // Far above the numbers a shell takes for itself while it reads its start files.
    let inherited = fcntl_dupfd_cloexec(std::fs::File::open("/dev/null").unwrap(), 100).unwrap();
    fcntl_setfd(&inherited, FdFlags::empty()).unwrap();
    let fd = inherited.as_raw_fd();
    let Some(rig) = Rig::new(&format!("if [ -e /dev/fd/{fd} ]; then echo > \"$HOME/held\"; fi\n")) else { return };
    let (answer, _) = rig.ask(LONG);
    assert_eq!(answer, AskedPath::Answered(SYSTEM_PATH.into()));
    assert!(!rig.home().join("held").exists(), "the shell holds descriptor {fd}");
}
