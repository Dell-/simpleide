//! The check of a given path and the typed word for a file. Every home is made up in a temporary folder and every
//! program is a stand-in that records a run; the check must start none.
#![cfg(unix)]

mod stand_ins;

use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use stand_ins::Home;
use terminal::lookup::{Fault, System, command_of, given};

fn check(home: &Home, text: &str) -> Result<PathBuf, Fault> {
    let result = given(System::Linux, text, Some(&home.root));
    home.assert_nothing_run();
    result
}

// Breaks (bug): a wrong path is saved and the menu offers a program that cannot start.
#[test]
fn lookup_given_e1_each_wrong_path_has_its_fault() {
    let home = Home::new();
    let program = home.stand_in("bin", "side-one");
    let text = home.folder("bin").join("side-text");
    fs::write(&text, "").unwrap();
    fs::set_permissions(&text, fs::Permissions::from_mode(0o644)).unwrap();
    let link = home.root.join("side-link");
    symlink(&program, &link).unwrap();
    let broken = home.root.join("side-broken");
    symlink(home.root.join("gone"), &broken).unwrap();
    let shown = |path: &Path| path.display().to_string();

    let cases = [
        ("bin/side-one".to_string(), Err(Fault::NotWhole)),
        ("~other/side-one".to_string(), Err(Fault::NotWhole)),
        (String::new(), Err(Fault::NotWhole)),
        (shown(&program), Ok(program.clone())),
        ("~/bin/side-one".to_string(), Ok(program.clone())),
        (shown(&home.root.join("side-none")), Err(Fault::Nothing)),
        (shown(&home.root), Err(Fault::Folder)),
        ("~".to_string(), Err(Fault::Folder)),
        (shown(&text), Err(Fault::NotRunnable)),
        (format!("{} --flag", program.display()), Err(Fault::Nothing)),
        (format!("{}/more", program.display()), Err(Fault::Nothing)),
        (shown(&link), Ok(link.clone())),
        (shown(&broken), Err(Fault::Nothing)),
    ];
    for (given_text, expected) in cases {
        assert_eq!(check(&home, &given_text), expected, "{given_text:?}");
    }
    assert_eq!(given(System::Linux, "~/bin/side-one", None), Err(Fault::NotWhole));
}

#[test]
fn lookup_given_e1_a_folder_that_may_not_be_read_cannot_be_looked_into() {
    let home = Home::new();
    let file = home.stand_in("closed", "side-one");
    let closed = home.folder("closed");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    let is_root = fs::read_dir(&closed).is_ok();
    let result = given(System::Linux, &file.display().to_string(), None);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
    if is_root {
        let line = "SKIPPED lookup_given_e1: this user reads a folder of mode 000 (root)";
        eprintln!("{line}");
        // libtest hides the output of a passing test; the runner prints this file after the tests.
        if let Some(log) = std::env::var_os("SKIP_LOG") {
            let mut log = fs::File::options().append(true).create(true).open(log).unwrap();
            writeln!(log, "{line}").unwrap();
        }
        return;
    }
    assert!(matches!(&result, Err(Fault::CannotLook(reason)) if !reason.is_empty()), "{result:?}");
}

// Breaks (bug): a path that types a second command into the terminal. Each file but the one with a NUL, which no
// disk holds, is really there, so a check that looks first would accept it.
#[test]
fn lookup_given_e2_an_unseen_character_is_refused_before_the_disk() {
    let home = Home::new();
    for unseen in ["\n", "\r", "\t", "\u{1b}", "\u{85}", "\u{2028}", "\u{200f}", "\u{202e}", "\u{2066}", "\u{61c}"] {
        let file = home.stand_in("bin", &format!("side{unseen}one"));
        assert_eq!(check(&home, &file.display().to_string()), Err(Fault::Unseen), "{unseen:?}");
    }
    assert_eq!(check(&home, "/side\0one"), Err(Fault::Unseen));
    let odd = home.folder("odd\u{3}home");
    home.stand_in("odd\u{3}home", "side-one");
    assert_eq!(given(System::Linux, "~/side-one", Some(&odd)), Err(Fault::Unseen), "a character of the home");
}

// Breaks (bug): the typed line is split or closed early.
#[test]
fn lookup_given_e3_a_typed_word_reaches_a_real_shell_unchanged() {
    for path in ["/opt/side one/it's $(here);", "/usr/bin/side-one"] {
        let word = command_of(System::Linux, Path::new(path));
        let printed = Command::new("/bin/sh").env_clear().arg("-c").arg(format!("printf %s {word}")).output().unwrap();
        assert_eq!(String::from_utf8(printed.stdout).unwrap(), path, "{word}");
    }
}

// Breaks (bug): the typed line breaks in PowerShell.
#[test]
fn lookup_given_e3_the_windows_word_is_a_call_with_the_quote_doubled() {
    let word = command_of(System::Windows, Path::new(r"C:\side one\it's.cmd"));
    assert_eq!(word, r"& 'C:\side one\it''s.cmd'");
}
