//! The table of file lines: a keys file is written, read and judged with `Table::read`. Every row holds for the global
//! file and for a project's accepted `.side/keys`. The file can be anything a hand, a merge or a clone left there, so
//! every row also ends in bounded time.

use std::collections::BTreeMap;
use std::fs;

use super::{
    Changes, Key, KeysError, Kind, Level, Levels, LineFault, Lines, Place, PlaceRule, Refusal, Row, System, Table,
};
use crate::side::SideError;

mod home_tests;
mod project_rows_tests;

#[cfg(unix)]
use home_tests::read_in_a_process;
use home_tests::{At, Home, in_time};

const HEAD: &[u8] = b"# simple-ide: keyboard shortcuts\nformat = 1\n";

/// Changeable rows in two places (`text`, `tree` with `bare_delete`) and one for the whole window; fixed rows in `text`
/// and everywhere.
fn table(system: System) -> Table {
    let places = vec![
        PlaceRule { id: "text", keeps: None, bare_delete: false },
        PlaceRule { id: "tree", keeps: None, bare_delete: true },
    ];
    let row = |id, place, kind, keys: &[&'static str]| Row { id, place, kind, keys: keys.to_vec() };
    let rows = vec![
        row("save", Place::In("text"), Kind::Changeable, &["ctrl-s"]),
        row("split-right", Place::In("text"), Kind::Changeable, &[]),
        row("tree-delete", Place::In("tree"), Kind::Changeable, &[]),
        row("close-tab", Place::Window, Kind::Changeable, &["ctrl-w"]),
        row("move-word", Place::In("text"), Kind::Bound, &["ctrl-left"]),
        row("search", Place::In("text"), Kind::Handler, &["f12"]),
        row("full-screen", Place::Anywhere, Kind::Bound, &["ctrl-cmd-f"]),
    ];
    let (table, faults) = Table::new(system, places, rows);
    assert_eq!(faults, []);
    table
}

fn file(lines: &str) -> Vec<u8> {
    [HEAD, lines.as_bytes()].concat()
}

fn judge_on(at: At, system: System, bytes: &[u8]) -> Result<Changes, Vec<LineFault>> {
    let home = Home::with(at, bytes);
    let lines = home.read().expect("the file reads as lines");
    in_time(move || table(system).read(&lines))
}

fn judge(at: At, lines: &str) -> Result<Changes, Vec<LineFault>> {
    judge_on(at, System::Linux, &file(lines))
}

fn changes(rows: &[(&str, &[&str])]) -> Changes {
    let keys = |texts: &[&str]| texts.iter().map(|text| Key::parse(text).unwrap()).collect();
    Changes(rows.iter().map(|(row, texts)| (row.to_string(), keys(texts))).collect::<BTreeMap<_, _>>())
}

fn refused(line: &str, refusal: Refusal) -> LineFault {
    LineFault::Refused { line: line.to_string(), refusal }
}

/// The error of a file that cannot be used, after checking that it names the file.
fn unusable(home: &Home) -> (SideError, String) {
    let error = home.read().expect_err("the file must not be used");
    assert_eq!(error.path(), home.file());
    let reason = error.reason();
    match error {
        KeysError::File(side) => (side, reason),
        other => panic!("{other:?}"),
    }
}

// Break: a half-merged or damaged file is read line by line, the bad lines skipped, and the next write builds on it;
// or the notice names the wrong line.
fn a_file_that_is_not_lines_is_unusable_and_names_the_line(at: At) {
    let cases: [(&str, Vec<u8>, usize); 8] = [
        ("conflict marks", file("<<<<<<< HEAD\nlinux.save = ctrl-a\n=======\nlinux.save = ctrl-b\n>>>>>>> other\n"), 3),
        ("a NUL line", file("\0\nlinux.save = ctrl-a\n"), 3),
        ("a name that is not UTF-8", [HEAD, b"linux.sa\xffve = ctrl-a\n"].concat(), 3),
        ("a BOM", [b"\xef\xbb\xbf".as_slice(), &file("linux.save = ctrl-a\n")].concat(), 1),
        ("a single backslash", file("linux.split-right = ctrl-\\\n"), 3),
        ("a second format line", file("format = 1\nlinux.save = ctrl-a\n"), 3),
        ("no format line", b"# simple-ide: keyboard shortcuts\nlinux.save = ctrl-a\n".to_vec(), 0),
        ("an empty file", Vec::new(), 0),
    ];
    for (case, bytes, number) in cases {
        let (side, reason) = unusable(&Home::with(at, &bytes));
        let SideError::Format { line, .. } = side else { panic!("{case}: {side:?}") };
        assert_eq!(line, number, "{case}");
        if number > 0 {
            assert_eq!(reason, format!("line {number} is not valid"), "{case}");
        }
    }
}

// Break: a file of a newer version is read with this version's rules.
fn a_file_of_a_newer_format_is_unusable(at: At) {
    let home = Home::with(at, b"format = 2\nlinux.save = ctrl-a\n");
    assert_eq!(unusable(&home).1, "made by a newer version");
}

// Break: the file is read without the bound, or cut at it and the first part used.
fn a_file_over_one_mebibyte_is_unusable(at: At) {
    let mut one_over = file("linux.save = ctrl-a\n#");
    one_over.resize(1024 * 1024 + 1, b'x');
    let home = Home::with(at, &one_over);
    assert_eq!(unusable(&home).1, "the file is too large", "one byte over");

    let home = Home::new(at);
    home.put(&file("linux.save = ctrl-a\n"));
    fs::OpenOptions::new().write(true).open(home.file()).unwrap().set_len(50_000_000).unwrap();
    home.accept();
    assert_eq!(unusable(&home).1, "the file is too large", "50 MB");
}

// Break: a read that fails counts as "no file", so the next write replaces what is there.
fn a_folder_in_the_files_place_is_unusable(at: At) {
    let home = Home::new(at);
    fs::create_dir(home.file()).unwrap();
    home.accept();
    unusable(&home);
}

// Break: a permission error counts as "no file".
#[cfg(unix)]
fn a_file_without_permission_is_unusable(at: At) {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new(at);
    home.put(&file("linux.save = ctrl-a\n"));
    let path = home.file();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&path).is_ok() {
        skipped("a_file_without_permission_is_unusable: this user ignores file modes");
        return;
    }
    home.accept();
    unusable(&home);
}

#[cfg(unix)]
fn skipped(reason: &str) {
    use std::io::Write as _;
    eprintln!("SKIPPED {reason}");
    if let Some(log) = std::env::var_os("SKIP_LOG") {
        writeln!(fs::OpenOptions::new().append(true).create(true).open(log).unwrap(), "{reason}").unwrap();
    }
}

// Break: the file is opened before it is known to be a file, and opening a pipe waits for a writer for ever.
#[cfg(unix)]
fn a_pipe_is_unusable_at_once(at: At) {
    let outside = tempfile::tempdir().unwrap();
    let pipe = outside.path().join("pipe");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    for direct in [true, false] {
        let home = Home::new(at);
        let path = home.file();
        if direct {
            assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
        } else {
            std::os::unix::fs::symlink(&pipe, &path).unwrap();
        }
        home.accept();
        let answer = read_in_a_process(&home, None);
        assert!(answer.starts_with("Err(File("), "direct {direct}: {answer}");
    }
}

// Break: the length of the device is 0, so a size check lets it through and it is read until the memory ends.
#[cfg(target_os = "linux")]
fn a_link_to_an_endless_device_is_unusable_at_once(at: At) {
    let home = Home::new(at);
    std::os::unix::fs::symlink("/dev/zero", home.file()).unwrap();
    home.accept();
    let answer = read_in_a_process(&home, Some(1024 * 1024));
    assert!(answer.starts_with("Err(File("), "{answer}");
    assert!(!answer.contains("OutOfMemory"), "the device was read without a bound: {answer}");
}

// Break: the first start, with no file or no `.side` or state folder yet, is told as an unreadable file.
fn no_file_is_no_lines(at: At) {
    let home = Home::new(at);
    home.accept();
    assert_eq!(home.read(), Ok(Lines::default()), "no file, no folder for it in a project");
    match at {
        At::Global => {
            fs::remove_dir(home.places.state()).unwrap();
            assert_eq!(home.read(), Ok(Lines::default()), "no state folder");
            fs::create_dir(home.places.state()).unwrap();
        }
        At::Project => {
            fs::write(home.project.join(".side"), "a file").unwrap();
            assert_eq!(home.read(), Ok(Lines::default()), "`.side` is a file");
            fs::remove_file(home.project.join(".side")).unwrap();
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(home.scratch.path().join("gone"), home.file()).unwrap();
        assert_eq!(home.read(), Ok(Lines::default()), "a dangling link");
    }
}

// Break: every link is refused, and a keys file kept with the user's other settings files is lost.
#[cfg(unix)]
fn a_link_to_a_file_is_read(at: At) {
    let home = Home::new(at);
    let target = home.scratch.path().join("elsewhere");
    fs::write(&target, file("linux.save = ctrl-a\n")).unwrap();
    std::os::unix::fs::symlink(&target, home.file()).unwrap();
    home.accept();
    let lines = home.read().unwrap();
    assert_eq!(table(System::Linux).read(&lines), Ok(changes(&[("save", &["ctrl-a"])])));
}

// Break: a file saved with Windows line ends leaves `\r` on every key, or does not read.
fn crlf_reads_as_lf(at: At) {
    let bytes = b"# simple-ide\r\nformat = 1\r\nlinux.save = ctrl-a, f4\r\nlinux.close-tab =\r\n";
    let expected = changes(&[("save", &["ctrl-a", "f4"]), ("close-tab", &[])]);
    assert_eq!(judge_on(at, System::Linux, bytes), Ok(expected));
}

// Break: the value is split at every comma, a backslash is not unescaped, `super-` / `win-` stay apart from `cmd-`, or
// one key written twice is kept twice or refused.
fn a_value_is_read_as_its_keys(at: At) {
    let cases: [(&str, &[&str]); 9] = [
        ("ctrl-shift-w, ctrl-f4", &["ctrl-shift-w", "ctrl-f4"]),
        ("ctrl-,", &["ctrl-,"]),
        ("ctrl-,, ctrl-f4", &["ctrl-,", "ctrl-f4"]),
        ("ctrl-\\\\", &["ctrl-\\"]),
        ("super-s", &["cmd-s"]),
        ("win-s", &["cmd-s"]),
        ("ctrl-a, ctrl-a", &["ctrl-a"]),
        ("cmd-a, super-a, f4", &["cmd-a", "f4"]),
        ("f1, f2, f3, f4, f5, f6, f7, f8", &["f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8"]),
    ];
    for (value, keys) in cases {
        assert_eq!(
            judge(at, &format!("linux.split-right = {value}\n")),
            Ok(changes(&[("split-right", keys)])),
            "{value}"
        );
    }
}

// Break: an empty value is skipped, so a key the user removed comes back with the default, or is refused as no key.
fn an_empty_value_is_no_key(at: At) {
    for line in ["linux.save =\n", "linux.save = \n"] {
        let read = judge(at, line).unwrap();
        assert_eq!(read, changes(&[("save", &[])]), "{line:?}");
        let levels = Levels { global: read, ..Levels::default() };
        assert_eq!(table(System::Linux).keys("save", &levels, Level::Project), (Vec::new(), Level::Global));
    }
}

// Break: no limit, a limit off by one, or the keys past the eighth dropped without a word.
fn more_than_eight_keys_are_too_many(at: At) {
    let mut many = Vec::new();
    for modifiers in ["ctrl-", "alt-", "cmd-", "ctrl-alt-", "ctrl-cmd-", "alt-cmd-", "ctrl-alt-cmd-"] {
        for shift in ["", "shift-"] {
            many.extend(('a'..='z').map(|letter| format!("{modifiers}{shift}{letter}")));
            many.extend((1..=12).map(|number| format!("{modifiers}{shift}f{number}")));
            let named = ["enter", "tab", "space", "escape", "home", "end", "pageup", "pagedown", "up", "down"];
            many.extend(named.map(|name| format!("{modifiers}{shift}{name}")));
        }
    }
    many.retain(|key| key != "ctrl-cmd-f");
    assert!(many.len() >= 500);
    let thousand: Vec<String> = many.iter().cycle().take(1000).cloned().collect();
    for value in ["f1, f2, f3, f4, f5, f6, f7, f8, f9".to_string(), thousand.join(", ")] {
        let too_many = LineFault::TooMany { line: "linux.split-right".to_string() };
        assert_eq!(judge(at, &format!("linux.split-right = {value}\n")), Err(vec![too_many]), "{}", value.len());
    }
}

// Break: a line of a file is not judged as a recorded key is, and a letter or an arrow stops typing in the text.
fn a_key_that_would_stop_typing_is_refused_as_alone(at: At) {
    for value in ["a", "enter", "up", "shift-a", "ctrl-a, a"] {
        let fault = refused("linux.save", Refusal::Alone);
        assert_eq!(judge(at, &format!("linux.save = {value}\n")), Err(vec![fault]), "{value}");
    }
}

// Break: text that is no key reaches the binder (gpui panics on `hyper-a`), a two-press value is read as two keys, or
// the bad items of a list are dropped and the rest used.
fn what_is_no_key_refuses_its_line(at: At) {
    let long = "x".repeat(1_000_000);
    let commas = ", ".repeat(500_000);
    let values: [&[u8]; 24] = [
        b"ctrl",
        b"shift",
        b"ctrl-",
        b"ctrl-nosuchkey",
        b"hyper-a",
        b"ctrl-a->b",
        b"ctrl-ab-c",
        "ctrl-\u{44f}".as_bytes(),
        b"ctrl-A",
        b"CTRL-a",
        b"ctrl-\xff",
        b"ctrl-\\xff",
        b"ctrl-\0",
        b"ctrl-a\\x00",
        b"ctrl-a\\n",
        b"ctrl-a\\nlinux.close-tab = ctrl-b",
        b"ctrl-k ctrl-c",
        b"ctrl-s,ctrl-f",
        b"ctrl-s,  ctrl-f",
        b"ctrl-s, ",
        b"ctrl-s, nosuchkey",
        b"nosuchkey, hyper-a",
        long.as_bytes(),
        commas.as_bytes(),
    ];
    for value in values {
        let bytes = [HEAD, b"linux.save = ", value, b"\n"].concat();
        let shown = String::from_utf8_lossy(&value[..value.len().min(40)]).into_owned();
        let faults = judge_on(at, System::Linux, &bytes).expect_err(&shown);
        let [fault] = faults.as_slice() else { panic!("{shown}: {} faults", faults.len()) };
        assert_eq!(fault.line(), "linux.save", "{shown}");
        assert!(
            matches!(fault, LineFault::Refused { refusal: Refusal::NotAKey, .. } | LineFault::TooMany { .. }),
            "{shown}: {fault:?}"
        );
    }
}

// Break: a key that no system reports (Shift with a sign or a digit) is taken, and the act can never be pressed.
fn shift_with_a_sign_is_refused(at: At) {
    for value in ["ctrl-shift-`", "ctrl-shift-1", "ctrl-shift-=", "ctrl-shift-,"] {
        let faults = judge(at, &format!("linux.save = {value}\n")).expect_err(value);
        assert!(
            matches!(faults.as_slice(), [LineFault::Refused { line, .. }] if line == "linux.save"),
            "{value}: {faults:?}"
        );
    }
}

// Break: a file rebinds a key that a fixed act has, in its place or everywhere; or a fixed key of another place is
// refused too.
fn the_key_of_a_fixed_row_of_the_same_place_is_refused(at: At) {
    for (line, value, row) in [
        ("linux.save", "ctrl-left", "move-word"),
        ("linux.save", "f12", "search"),
        ("linux.save", "ctrl-cmd-f", "full-screen"),
        ("linux.tree-delete", "f4, ctrl-cmd-f", "full-screen"),
    ] {
        let fault = refused(line, Refusal::Fixed { row });
        assert_eq!(judge(at, &format!("{line} = {value}\n")), Err(vec![fault]), "{line} = {value}");
    }
    assert_eq!(judge(at, "linux.tree-delete = ctrl-left\n"), Ok(changes(&[("tree-delete", &["ctrl-left"])])));
}

// Break: the second line of a name silently wins (or the first), so a merge that kept both sides goes unnoticed.
fn a_name_twice_refuses_the_file(at: At) {
    for second in ["ctrl-b", "ctrl-a"] {
        let faults = judge(at, &format!("linux.save = ctrl-a\nlinux.close-tab = f4\nlinux.save = {second}\n"));
        let faults = faults.expect_err(second);
        let twice = LineFault::Twice { line: "linux.save".to_string() };
        assert!(!faults.is_empty() && faults.iter().all(|fault| *fault == twice), "{second}: {faults:?}");
    }
}

// Break: one key on two rows makes the whole file unused (the app writes such files itself), the order of the lines
// decides who has it, or both rows act on it.
fn one_key_in_two_rows_is_no_fault_and_the_first_row_of_the_table_has_it(at: At) {
    let first = "linux.save = ctrl-k\n";
    let second = "linux.split-right = ctrl-k, ctrl-j\n";
    for lines in [format!("{first}{second}"), format!("{second}{first}")] {
        let read = judge(at, &lines).unwrap();
        assert_eq!(read, changes(&[("save", &["ctrl-k"]), ("split-right", &["ctrl-k", "ctrl-j"])]), "{lines}");
        let levels = Levels { global: read, ..Levels::default() };
        let table = table(System::Linux);
        let keys = |row| table.keys(row, &levels, Level::Project).0;
        assert_eq!(keys("save"), [Key::parse("ctrl-k").unwrap()], "{lines}");
        assert_eq!(keys("split-right"), [Key::parse("ctrl-j").unwrap()], "{lines}");
    }
}

// Break: a line this build does not use (another system, a newer version's row, a part that is off) refuses the file,
// is used, or is lost by the reader, so that the next write drops it.
fn a_line_that_is_not_of_a_changeable_row_of_this_system_is_kept_and_unused(at: At) {
    let pairs: [(&str, &[u8]); 16] = [
        ("macos.save", b"hyper-a"),
        ("macos.save", b"a"),
        ("windows.close-tab", b"f1, f2, f3, f4, f5, f6, f7, f8, f9"),
        ("macos.close-tab", b"\xff\0"),
        ("linux.part-that-is-off", b"ctrl-s"),
        ("linux.part-that-is-off", b"nosuchkey"),
        ("amiga.save", b"ctrl-a"),
        ("linux.move-word", b"nosuchkey"),
        ("linux.search", b"a"),
        ("save", b"a"),
        ("linux.", b"a"),
        ("linux.save.more", b"a"),
        ("LINUX.save", b"a"),
        ("linuxsave", b"a"),
        ("linux.run-script", b"ctrl-s"),
        ("linux.run", b"sh -c x"),
    ];
    let mut bytes = HEAD.to_vec();
    for (name, value) in pairs {
        bytes.extend([name.as_bytes(), b" = ", value, b"\n"].concat());
    }
    let lines = Home::with(at, &bytes).read().unwrap();
    let kept: Vec<(String, Vec<u8>)> = pairs.iter().map(|(name, value)| (name.to_string(), value.to_vec())).collect();
    assert_eq!(lines.0, kept);
    assert_eq!(table(System::Linux).read(&lines), Ok(Changes::default()));
}

// Break: the prefix is written into the reader, so macOS or Windows reads the Linux lines.
fn each_system_reads_its_own_lines(at: At) {
    let bytes = file("linux.save = ctrl-a\nmacos.save = cmd-a\nwindows.save = alt-a\n");
    for (system, key) in [(System::Linux, "ctrl-a"), (System::Macos, "cmd-a"), (System::Windows, "alt-a")] {
        assert_eq!(judge_on(at, system, &bytes), Ok(changes(&[("save", &[key])])), "{system:?}");
    }
}

// Break: the good lines of a refused file are used; only the first refused line is answered; the faults come in the
// order of the names or of the rows and not of the file, so a write removes too little and the notice names another.
fn every_refused_line_is_named_in_file_order(at: At) {
    let lines = "linux.tree-delete = ctrl-a\n\
                 linux.split-right = nosuchkey\n\
                 linux.save = a\n\
                 linux.close-tab = f1, f2, f3, f4, f5, f6, f7, f8, f9\n";
    let faults = vec![
        refused("linux.split-right", Refusal::NotAKey),
        refused("linux.save", Refusal::Alone),
        LineFault::TooMany { line: "linux.close-tab".to_string() },
    ];
    assert_eq!(judge(at, lines), Err(faults));
    assert_eq!(
        judge(at, "linux.save = ctrl-b\nlinux.close-tab = ctrl-left, nosuchkey\nlinux.split-right = ctrl-left\n")
            .map_err(|faults| faults.iter().map(|fault| fault.line().to_string()).collect::<Vec<_>>()),
        Err(vec!["linux.close-tab".to_string(), "linux.split-right".to_string()])
    );
}

// Break: the reader or the judge looks through all lines for each line: a file of the largest size holds the window's
// reads for minutes.
fn a_file_full_of_lines_is_judged_in_time(at: At) {
    let unknown = "a =\n".repeat(260_000);
    assert_eq!(judge(at, &unknown), Ok(Changes::default()));
    let repeated = "linux.save = f4\n".repeat(65_000);
    let faults = judge(at, &repeated).unwrap_err();
    assert!(faults.iter().all(|fault| matches!(fault, LineFault::Twice { line } if line == "linux.save")));
    assert!(!faults.is_empty());
}

/// Each row as a test of the global file and one of a project's.
macro_rules! for_both_files {
    ($($(#[$only:meta])* $name:ident,)*) => {
        mod global_file {
            $(#[test] $(#[$only])* fn $name() { super::$name(super::At::Global) })*
        }
        mod project_file {
            $(#[test] $(#[$only])* fn $name() { super::$name(super::At::Project) })*
        }
    };
}

for_both_files! {
    no_file_is_no_lines,
    a_file_that_is_not_lines_is_unusable_and_names_the_line,
    a_file_of_a_newer_format_is_unusable,
    a_file_over_one_mebibyte_is_unusable,
    a_folder_in_the_files_place_is_unusable,
    #[cfg(unix)]
    a_file_without_permission_is_unusable,
    #[cfg(unix)]
    a_pipe_is_unusable_at_once,
    #[cfg(target_os = "linux")]
    a_link_to_an_endless_device_is_unusable_at_once,
    #[cfg(unix)]
    a_link_to_a_file_is_read,
    crlf_reads_as_lf,
    a_value_is_read_as_its_keys,
    an_empty_value_is_no_key,
    more_than_eight_keys_are_too_many,
    a_key_that_would_stop_typing_is_refused_as_alone,
    what_is_no_key_refuses_its_line,
    shift_with_a_sign_is_refused,
    the_key_of_a_fixed_row_of_the_same_place_is_refused,
    a_name_twice_refuses_the_file,
    one_key_in_two_rows_is_no_fault_and_the_first_row_of_the_table_has_it,
    a_line_that_is_not_of_a_changeable_row_of_this_system_is_kept_and_unused,
    each_system_reads_its_own_lines,
    every_refused_line_is_named_in_file_order,
    a_file_full_of_lines_is_judged_in_time,
}
