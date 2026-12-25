//! The look-up of a launch's program: the answer is what the terminal's own shell would find.
//! Every look-up is for `side-stand-in`, a name no real program has, never `claude`; every shell is bash started in a
//! temporary home (HOME and the four XDG homes together). A stand-in script records its arguments and working folder
//! when run (`<name>.record` beside it); the look-up must never run it, so no record may appear. Linux.
#![cfg(unix)]

mod temp_home;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process_group};
use temp_home::temp_home_env;
use terminal::lookup::{BOUND, Lookup, ProgramName, ShellStart, find, shell_start};
use terminal::{Palette, Rgb, Session, SessionConfig, Size};

const NAME: &str = "side-stand-in";
const SYSTEM_PATH: &str = "/usr/bin:/bin";
const LIMIT: Duration = Duration::from_secs(10);

/// The bash of this machine, else a visible skip (never a silent pass).
fn bash() -> Option<String> {
    let found = ["/bin/bash", "/usr/bin/bash"].into_iter().find(|p| Path::new(p).exists());
    if found.is_none() {
        eprintln!("SKIPPED: bash is not installed, the start-file cases need it");
    }
    found.map(str::to_string)
}

/// A temporary root with `home/` (HOME, holding `.bashrc`) and `bin/` (a folder for stand-ins).
struct Rig {
    _dir: tempfile::TempDir,
    root: PathBuf,
    bash: String,
}

impl Rig {
    fn new(bashrc: &str) -> Option<Rig> {
        let bash = bash()?;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join("home/.bashrc"), bashrc).unwrap();
        Some(Rig { _dir: dir, root, bash })
    }

    fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    /// The stand-in script `NAME` in `folder`: records `args: ..` and `cwd: ..` into `<name>.record` beside it.
    fn write_stand_in(&self, folder: &Path) {
        let script = folder.join(NAME);
        fs::write(
            &script,
            "#!/bin/sh\nd=$(dirname \"$0\")\n{ echo \"args: $*\"; echo \"cwd: $(pwd -P)\"; } > \"$d/side-stand-in.record\"\n\
             echo banner\nread -r line || true\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn record(&self) -> PathBuf {
        self.bin().join("side-stand-in.record")
    }

    /// The shell of this rig with `path` as its `PATH` and the temporary home.
    fn start(&self, path: &str) -> ShellStart {
        let mut env = temp_home_env(&self.root);
        env.push(("PATH".into(), path.into()));
        ShellStart { shell: self.bash.clone(), env }
    }

    fn assert_never_run(&self, what: &str) {
        assert!(!self.record().exists(), "{what}: the program was run (its record exists)");
    }
}

/// `find` on a thread, so a hang is a test failure and not a stuck run; also gives the time it took.
fn find_bounded(name: &str, start: ShellStart, bound: Duration) -> (Lookup, Duration) {
    let name = name.to_string();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let began = Instant::now();
        let answer = find(&ProgramName::parse(&name).expect("a legal name"), &start, bound);
        let _ = tx.send((answer, began.elapsed()));
    });
    rx.recv_timeout(bound + LIMIT).expect("find returns within its bound plus the time to end the child")
}

// Breaks: a name with a shell metacharacter, a space, a leading dash or nothing is accepted, so a command could be
// injected into `command -v -- <name>`. A bug. Legal names (and only they) parse.
#[test]
fn lookup_illegal_names_cannot_be_parsed() {
    for bad in ["../x", "a b", "-x", "", "$(x)", "a;b", "a/b", "a`b`", "a\nb", "\u{e9}x"] {
        assert!(ProgramName::parse(bad).is_none(), "{bad:?} must be refused");
    }
    for good in ["side-stand-in", "claude", "a.b_c+d", "x-", "7z"] {
        assert!(ProgramName::parse(good).is_some(), "{good:?} must be accepted");
    }
}

// Breaks: the common case spawns a shell (a process on every menu opening). A bug. The start file leaves a marker if the
// shell runs at all; the program is on the PATH of the given environment, so the scan answers alone.
#[test]
fn lookup_a_program_on_the_path_is_found_without_a_process() {
    let Some(rig) = Rig::new("touch \"$HOME/question-ran\"\n") else { return };
    rig.write_stand_in(&rig.bin());
    let start = rig.start(&format!("{}:{SYSTEM_PATH}", rig.bin().display()));
    let (answer, _) = find_bounded(NAME, start, BOUND);
    assert_eq!(answer, Lookup::Found);
    assert!(!rig.home().join("question-ran").exists(), "a shell was started although the scan hits");
    rig.assert_never_run("found on PATH");
}

// Breaks: an alias or a function (what the user's terminal would run) counts as "not found". A bug.
#[test]
fn lookup_an_alias_and_a_function_in_the_start_file_are_found() {
    for (what, bashrc) in [("alias", "alias side-stand-in='echo hi'\n"), ("function", "side-stand-in() { echo hi; }\n")] {
        let Some(rig) = Rig::new(bashrc) else { return };
        let (answer, _) = find_bounded(NAME, rig.start(SYSTEM_PATH), BOUND);
        assert_eq!(answer, Lookup::Found, "{what}");
    }
}

// Breaks: any exit is read as found (a missing program is offered); or an unlisted place (~/.local/bin off PATH) is
// searched. A bug. For both the shell says exit 1.
#[test]
fn lookup_a_program_nowhere_on_the_path_is_not_found() {
    let Some(rig) = Rig::new("# an ordinary start file\n") else { return };
    let (answer, _) = find_bounded(NAME, rig.start(SYSTEM_PATH), BOUND);
    assert_eq!(answer, Lookup::NotFound, "absent");
    let local = rig.home().join(".local/bin");
    fs::create_dir_all(&local).unwrap();
    rig.write_stand_in(&local);
    let (answer, _) = find_bounded(NAME, rig.start(SYSTEM_PATH), BOUND);
    assert_eq!(answer, Lookup::NotFound, "in ~/.local/bin, off PATH");
    assert!(!local.join("side-stand-in.record").exists(), "the program was run");
}

// Breaks: a folder of that name on PATH counts as the program (the launch would fail). A bug. `command -v` skips it.
#[test]
fn lookup_a_folder_of_that_name_is_not_found() {
    let Some(rig) = Rig::new("# ordinary\n") else { return };
    fs::create_dir_all(rig.bin().join(NAME)).unwrap();
    let (answer, _) = find_bounded(NAME, rig.start(&format!("{}:{SYSTEM_PATH}", rig.bin().display())), BOUND);
    assert_eq!(answer, Lookup::NotFound);
}

// Breaks: the scan alone decides (a non-executable file on PATH is "not found" although the terminal's shell reports it,
// exit 0, "found by name"), or a broken link is taken for a program (the shell: exit 1). Each answer is the
// shell's. A bug in the look-up's agreement with the shell.
#[test]
fn lookup_a_non_executable_file_is_found_by_name_and_a_broken_link_is_not() {
    let Some(rig) = Rig::new("# ordinary\n") else { return };
    let path = format!("{}:{SYSTEM_PATH}", rig.bin().display());
    let file = rig.bin().join(NAME);
    fs::write(&file, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let (answer, _) = find_bounded(NAME, rig.start(&path), BOUND);
    assert_eq!(answer, Lookup::Found, "a non-executable file: the shell reports it");
    fs::remove_file(&file).unwrap();
    symlink(rig.bin().join("missing-target"), &file).unwrap();
    let (answer, _) = find_bounded(NAME, rig.start(&path), BOUND);
    assert_eq!(answer, Lookup::NotFound, "a broken link");
}

// Breaks: a start file that runs long holds the caller past the bound; or the shell is ended by its own pid only (its
// children run on: a pid kill leaves `sleep` jobs), or not at all; or it is not its own session leader
// (with a controlling terminal an own group is stopped by SIGTTIN). A bug. The start file records its pid and /proc stat,
// starts a background and a foreground sleep; after `find` returns NoAnswer within the bound plus a margin, the group
// (pgid = that pid) must be gone, checked by the group's pid, not by name.
#[test]
fn lookup_a_start_file_that_sleeps_past_the_bound_is_no_answer_and_leaves_no_process() {
    let Some(rig) = Rig::new(
        "echo $$ > \"$HOME/shell.pid\"\ncat /proc/$$/stat > \"$HOME/shell.stat\"\nsleep 31 &\nsleep 32\n",
    ) else {
        return;
    };
    let bound = Duration::from_secs(1);
    let (answer, took) = find_bounded(NAME, rig.start(SYSTEM_PATH), bound);
    assert_eq!(answer, Lookup::NoAnswer);
    assert!(took >= bound, "answered in {took:?}, before the bound");
    assert!(took < bound + Duration::from_secs(3), "answered after {took:?}, far past the bound");
    let pid: i32 = fs::read_to_string(rig.home().join("shell.pid")).expect("the start file ran").trim().parse().unwrap();
    // /proc/<pid>/stat: `pid (comm) state ppid pgrp session ...`; the fields after the last `)`.
    let stat = fs::read_to_string(rig.home().join("shell.stat")).unwrap();
    let after: Vec<&str> = stat.rsplit_once(')').unwrap().1.split_whitespace().collect();
    let (pgrp, session): (i32, i32) = (after[2].parse().unwrap(), after[3].parse().unwrap());
    assert_eq!((pgrp, session), (pid, pid), "the question runs in its own session (and so its own group)");
    let group = Pid::from_raw(pid).unwrap();
    let began = Instant::now();
    while test_kill_process_group(group) != Err(Errno::SRCH) {
        assert!(began.elapsed() < Duration::from_secs(3), "processes of the question's group {pid} are still alive");
        std::thread::sleep(Duration::from_millis(20));
    }
}

// Breaks: the shell's input is left open (inherited), so a start file that reads input waits until the bound and the
// answer is NoAnswer instead of the real one. A bug. With input closed `read` returns at once; the absent program is
// `NotFound`, well inside a long bound.
#[test]
fn lookup_a_start_file_that_reads_input_gets_end_of_file() {
    let Some(rig) = Rig::new("read -r line\nread -r line\n") else { return };
    let bound = Duration::from_secs(10);
    let (answer, took) = find_bounded(NAME, rig.start(SYSTEM_PATH), bound);
    assert_eq!(answer, Lookup::NotFound);
    assert!(took < Duration::from_secs(5), "took {took:?}: the shell waited for input");
}

// Breaks: a shell that cannot start is read as "not found" (a valid launch disabled for good) or panics. A bug: the
// answer is NoAnswer.
#[test]
fn lookup_a_missing_shell_is_no_answer() {
    let Some(rig) = Rig::new("# ordinary\n") else { return };
    let mut start = rig.start(SYSTEM_PATH);
    start.shell = rig.root.join("no-such-shell").to_string_lossy().into_owned();
    let (answer, _) = find_bounded(NAME, start, BOUND);
    assert_eq!(answer, Lookup::NoAnswer);
}

// Breaks: the check runs the program it looks for (AR-30: it would start a Claude Code session): found by the scan, found
// by the shell through an extended PATH, and not found, each leave the stand-in's record absent. A bug. Sanity: the
// stand-in does write a record when run by hand, so the absence means something.
#[test]
fn lookup_never_runs_the_program() {
    let Some(rig) = Rig::new("export PATH=\"$HOME/../bin:$PATH\"\n") else { return };
    rig.write_stand_in(&rig.bin());
    let script = rig.bin().join(NAME);
    let by_hand = std::process::Command::new(&script)
        .current_dir(&rig.root)
        .stdin(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(by_hand.success(), "the stand-in ends well at end of input");
    assert!(rig.record().exists(), "the stand-in writes its record when run");
    fs::remove_file(rig.record()).unwrap();

    let on_path = rig.start(&format!("{}:{SYSTEM_PATH}", rig.bin().display()));
    assert_eq!(find_bounded(NAME, on_path, BOUND).0, Lookup::Found);
    rig.assert_never_run("scan");
    assert_eq!(find_bounded(NAME, rig.start(SYSTEM_PATH), BOUND).0, Lookup::Found);
    rig.assert_never_run("shell's question");
    assert_eq!(find_bounded("other-stand-in", rig.start(SYSTEM_PATH), BOUND).0, Lookup::NotFound);
    rig.assert_never_run("a miss");
}

fn palette() -> Palette {
    let grey = Rgb(0x80, 0x80, 0x80);
    Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) }
}

// Breaks: the shared start function changes every terminal's start (a variable lost or reordered: TERM,
// COLORTERM, CLAUDE_CODE_FORCE_SYNC_OUTPUT, then the config's variables last), or the look-up's `ShellStart` holds other
// variables than a terminal's. A bug. A started `Session` (HOME and XDG homes temporary) shows these values; the
// `ShellStart` for the same inputs holds exactly those variables in that order, with the same shell.
#[test]
fn lookup_a_session_and_the_look_up_start_the_same_shell_with_the_same_variables() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let mut extra = temp_home_env(&folder.join("temp"));
    extra.push(("SIDE_EXTRA".into(), "yes".into()));

    let config = SessionConfig {
        shell: "/bin/sh".into(),
        folder: folder.clone(),
        size: Size { cols: 120, lines: 24, cell_width: 8, cell_height: 17 },
        palette: palette(),
        host: None,
        env: extra.clone(),
        deadline: None,
    };
    let session = Session::start(config, |_| {}).expect("sh starts");
    session.write(b"echo \"V:$TERM:$COLORTERM:$CLAUDE_CODE_FORCE_SYNC_OUTPUT:$SIDE_EXTRA\"; echo \"W:$(pwd)\"\n".to_vec());
    let began = Instant::now();
    let wanted = ["V:xterm-256color:truecolor:1:yes".to_string(), format!("W:{}", folder.display())];
    loop {
        let text: String = session.frame().text.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n");
        if wanted.iter().all(|w| text.contains(w.as_str())) {
            break;
        }
        assert!(began.elapsed() < LIMIT, "a session shows these values; the screen:\n{text}");
        std::thread::sleep(Duration::from_millis(10));
    }

    let start = shell_start("/bin/sh", &extra);
    let mut expected: Vec<(String, String)> = vec![
        ("TERM".into(), "xterm-256color".into()),
        ("COLORTERM".into(), "truecolor".into()),
        ("CLAUDE_CODE_FORCE_SYNC_OUTPUT".into(), "1".into()),
    ];
    expected.extend(extra);
    assert_eq!(start.shell, "/bin/sh");
    assert_eq!(start.env, expected);
}

// Breaks (bug): a program that is not installed is offered, one outside `PATH` is not, or its path is split by the shell.
#[test]
fn a_command_is_the_name_on_the_path_else_the_path_in_a_usual_folder() {
    let scratch = tempfile::tempdir().unwrap();
    let (home, bin) = (scratch.path().join("the home"), scratch.path().join("bin"));
    let (local, node) = (home.join(".local/bin"), home.join(".nvm/versions/node/v22.0.0/bin"));
    for folder in [&bin, &local, &node, &bin.join("side-folder")] {
        fs::create_dir_all(folder).unwrap();
    }
    let programs = [(bin.join("side-one"), 0o755), (local.join("side-one"), 0o755), (node.join("side-two"), 0o755), (bin.join("side-text"), 0o644)];
    for (program, mode) in &programs {
        fs::write(program, "").unwrap();
        fs::set_permissions(program, fs::Permissions::from_mode(*mode)).unwrap();
    }
    let var = |name: &str| match name {
        "PATH" => Some(bin.clone().into_os_string()),
        "HOME" => Some(home.clone().into_os_string()),
        _ => None,
    };
    let found = terminal::lookup::commands(&["side-one", "side-two", "side-text", "side-folder", "side-none"], var);
    let two = format!("'{}'", node.join("side-two").display());
    assert_eq!(found, [Some("side-one".to_string()), Some(two), None, None, None]);
}
