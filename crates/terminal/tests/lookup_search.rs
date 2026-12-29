//! The one search for the agents' programs. Every home is made up in a temporary folder and every program is a
//! stand-in that records a run; the search must start none.
#![cfg(unix)]

mod stand_ins;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use stand_ins::Home;
use terminal::lookup::{Env, Found, Program, Step, System, command_of, search};

const fn anywhere(name: &'static str) -> Program {
    Program { name, only_in: &[] }
}

const ONE: &[Program] = &[anywhere("side-one")];

fn search_in(home: &Home, system: System, agents: &[&[Program]], app: &[&Path], shell: Option<&[&Path]>) -> Vec<Option<Found>> {
    let joined = |folders: &[&Path]| std::env::join_paths(folders).unwrap();
    let app = joined(app);
    let shell = shell.map(joined);
    let var = |name: &str| -> Option<OsString> {
        match name {
            "PATH" => Some(app.clone()),
            "HOME" => Some(home.root.clone().into_os_string()),
            "XDG_CONFIG_HOME" | "XDG_DATA_HOME" | "XDG_STATE_HOME" | "XDG_CACHE_HOME" => {
                Some(home.root.join(name).into_os_string())
            }
            _ => None,
        }
    };
    let env = Env { system, var: &var, shell_path: shell.as_deref().map(OsStr::new) };
    let found = search(agents, &env);
    home.assert_nothing_run();
    found
}

fn found(program: &'static str, file: &Path, step: Step, command: impl Into<String>) -> Option<Found> {
    Some(Found { program, file: file.to_path_buf(), step, command: command.into() })
}

fn whole(file: &Path) -> String {
    format!("'{}'", file.display())
}

// Breaks (bug): the row names another file than the one the terminal's shell starts, or a bare name is typed where
// the shell cannot find it.
#[test]
fn lookup_search_d1_the_step_decides_the_file_and_what_is_typed() {
    let home = Home::new();
    let in_app = home.stand_in("app", "side-one");
    let in_shell = home.stand_in("shell", "side-one");
    let in_usual = home.stand_in(".local/bin", "side-one");
    let (a, s, empty) = (home.folder("app"), home.folder("shell"), home.folder("empty"));
    let one = |app: &[&Path], shell: Option<&[&Path]>| search_in(&home, System::Linux, &[ONE], app, shell).remove(0);
    let name = "side-one";

    assert_eq!(one(&[&a], Some(&[&s])), found(name, &in_shell, Step::ShellPath, name));
    assert_eq!(one(&[&a], None), found(name, &in_app, Step::AppPath, whole(&in_app)));
    assert_eq!(one(&[&a], Some(&[&empty])), found(name, &in_app, Step::AppPath, whole(&in_app)));
    assert_eq!(one(&[&a], Some(&[&a])), found(name, &in_app, Step::AppPath, name));
    assert_eq!(one(&[&empty], Some(&[&empty])), found(name, &in_usual, Step::Usual, whole(&in_usual)));
}

const CURSOR: &[Program] = &[
    anywhere("side-grok"),
    Program { name: "side-agent", only_in: &[".grok/bin"] },
    anywhere("side-cursor-agent"),
];

// Breaks (bug): anybody's `agent` is offered as a maker's agent.
#[test]
fn lookup_search_d2_a_name_with_only_in_counts_in_those_usual_folders_alone() {
    let home = Home::new();
    let (a, s) = (home.folder("app"), home.folder("shell"));
    for folder in ["app", "shell", ".local/bin"] {
        home.stand_in(folder, "side-agent");
    }
    let run = || search_in(&home, System::Linux, &[CURSOR], &[&a], Some(&[&s])).remove(0);
    assert_eq!(run(), None);

    let own = home.stand_in(".grok/bin", "side-agent");
    assert_eq!(run(), found("side-agent", &own, Step::Usual, whole(&own)));

    let other = home.stand_in("shell", "side-cursor-agent");
    assert_eq!(run(), found("side-cursor-agent", &other, Step::ShellPath, "side-cursor-agent"));
}

// Breaks (bug): a bare name is typed on the word of the app's `PATH`, and the user's start files put a folder of the
// project in front of it.
#[test]
fn lookup_search_without_a_shells_answer_the_whole_path_is_typed() {
    let home = Home::new();
    let file = home.stand_in("app", "side-one");
    let a = home.folder("app");
    let got = search_in(&home, System::Linux, &[ONE], &[&a], None);
    assert_eq!(got, [found("side-one", &file, Step::AppPath, whole(&file))]);
}

// Breaks (bug): a bare name is typed although the shell also looks in the project's folder, before the listed file or
// once it is gone, so the project's file starts.
#[test]
fn lookup_search_a_path_with_a_relative_entry_types_the_whole_path() {
    let home = Home::new();
    let relative = relative_to(home.stand_in("below", "side-one").parent().unwrap());
    let file = home.stand_in("s", "side-one");
    let (s, empty) = (home.folder("s"), home.folder("empty"));
    let one = |app: &[&Path], shell: Option<&[&Path]>| search_in(&home, System::Linux, &[ONE], app, shell).remove(0);
    let name = "side-one";

    for before in [relative.as_path(), Path::new("")] {
        let from_shell = found(name, &file, Step::ShellPath, whole(&file));
        assert_eq!(one(&[&empty], Some(&[before, &s])), from_shell, "{before:?} on the shell's path");
        let from_app = found(name, &file, Step::AppPath, whole(&file));
        assert_eq!(one(&[before, &s], None), from_app, "{before:?} on the app's path");

        assert_eq!(one(&[&empty], Some(&[&s, before])), from_shell, "{before:?} after on the shell's path");
        assert_eq!(one(&[&s, before], None), from_app, "{before:?} after on the app's path");
    }
}

// Breaks (bug): the maker's old program is offered although the new one is installed, or the row names another file
// than the one the shell starts.
#[test]
fn lookup_search_the_order_of_the_names_then_of_the_folders_decides_inside_a_step() {
    const NAMES: &[Program] = &[anywhere("side-new"), anywhere("side-old")];
    let home = Home::new();
    let (a, b) = (home.folder("a"), home.folder("b"));
    home.stand_in("a", "side-old");
    let new = home.stand_in("b", "side-new");
    let got = search_in(&home, System::Linux, &[NAMES], &[&a, &b], None);
    assert_eq!(got, [found("side-new", &new, Step::AppPath, whole(&new))]);

    home.stand_in(".local/bin", "side-old");
    let new = home.stand_in("bin", "side-new");
    let got = search_in(&home, System::Linux, &[NAMES], &[], None);
    assert_eq!(got, [found("side-new", &new, Step::Usual, whole(&new))]);

    let first = home.stand_in("a", "side-one");
    home.stand_in("b", "side-one");
    let got = search_in(&home, System::Linux, &[ONE], &[&a, &b], None);
    assert_eq!(got, [found("side-one", &first, Step::AppPath, whole(&first))]);
}

// Breaks (bug): a row is offered whose typed line loses or sends characters of the path, so it cannot start.
#[test]
fn lookup_search_a_path_that_cannot_be_typed_whole_is_passed_over() {
    let mut odd = vec![OsString::from("end\u{3}of"), OsString::from("turned\u{202e}")];
    // Only Linux holds a file name that is not UTF-8.
    if cfg!(target_os = "linux") {
        odd.push(OsString::from_vec(b"bytes\xff".to_vec()));
    }
    for name in odd {
        let home = Home::new();
        let (bad, good, empty) = (home.folder(&name), home.folder("good"), home.folder("empty"));
        home.stand_in(&name, "side-one");
        let usual = home.stand_in(".local/bin", "side-one");
        let run = |app: &[&Path], shell: Option<&[&Path]>| {
            let app = std::env::join_paths(app).unwrap();
            let shell = shell.map(|folders| std::env::join_paths(folders).unwrap());
            let var = |variable: &str| match variable {
                "PATH" => Some(app.clone()),
                "HOME" => Some(home.root.clone().into_os_string()),
                // The first usual folder.
                "XDG_BIN_HOME" => Some(bad.clone().into_os_string()),
                _ => None,
            };
            let env = Env { system: System::Linux, var: &var, shell_path: shell.as_deref() };
            search(&[ONE], &env).remove(0)
        };
        let typed_whole = found("side-one", &usual, Step::Usual, whole(&usual));
        assert_eq!(run(&[], None), typed_whole, "{name:?}: a usual folder");
        assert_eq!(run(&[&bad], Some(&[&empty])), typed_whole, "{name:?}: the app's path, after an answer");

        let file = home.stand_in("good", "side-one");
        let next = found("side-one", &file, Step::AppPath, whole(&file));
        assert_eq!(run(&[&bad, &good], Some(&[&empty])), next, "{name:?}: the next folder of the app's path");
        let next = found("side-one", &file, Step::ShellPath, whole(&file));
        let behind: &[&Path] = &[Path::new(""), &bad, &good];
        assert_eq!(run(&[], Some(behind)), next, "{name:?}: the next folder of the shell's path");

        // A bare name types nothing of the folder.
        let bare = found("side-one", &bad.join("side-one"), Step::ShellPath, "side-one");
        assert_eq!(run(&[], Some(&[&bad])), bare, "{name:?}: the bare name");
        assert_eq!(run(&[&bad], None), typed_whole, "{name:?}: the app's path without an answer types the file");

        // The same path for both, with an entry that makes the shell's program typed whole.
        let same: &[&Path] = &[Path::new(""), &bad, &good];
        let next = found("side-one", &file, Step::AppPath, whole(&file));
        assert_eq!(run(same, Some(same)), next, "{name:?}: the answer changes nothing, so the step stays");
        home.assert_nothing_run();
    }
}

// Breaks (bug): a row shows another agent's program.
#[test]
fn lookup_search_d3_the_answers_keep_the_order_of_the_agents() {
    let home = Home::new();
    let a = home.folder("app");
    let file = home.stand_in("app", "side-one");
    let agents: [&[Program]; 2] = [ONE, &[anywhere("side-none")]];
    let got = search_in(&home, System::Linux, &agents, &[&a], None);
    assert_eq!(got, [found("side-one", &file, Step::AppPath, whole(&file)), None]);
}

/// `folder` as a path from the working folder.
fn relative_to(folder: &Path) -> PathBuf {
    let working = std::env::current_dir().unwrap();
    let up: PathBuf = working.components().skip(1).map(|_| "..").collect();
    up.join(folder.strip_prefix("/").unwrap())
}

// Breaks (bug): a project's folder decides which program starts. The relative folder leads from the working folder to
// a stand-in that is really there.
#[test]
fn lookup_search_d4_a_relative_folder_of_a_path_is_skipped() {
    let home = Home::new();
    let relative = relative_to(home.stand_in("below", "side-one").parent().unwrap());
    assert!(relative.join("side-one").is_file());
    let got = search_in(&home, System::Linux, &[ONE], &[&relative], Some(&[&relative]));
    assert_eq!(got, [None]);
}

// Breaks (bug): a row offers what cannot start.
#[test]
fn lookup_search_d6_a_folder_a_text_file_and_a_broken_link_are_not_programs() {
    let home = Home::new();
    let agents: [&[Program]; 3] = [&[anywhere("side-folder")], &[anywhere("side-text")], &[anywhere("side-link")]];
    for place in ["app", ".local/bin"] {
        let folder = home.folder(place);
        fs::create_dir(folder.join("side-folder")).unwrap();
        fs::write(folder.join("side-text"), "").unwrap();
        fs::set_permissions(folder.join("side-text"), fs::Permissions::from_mode(0o644)).unwrap();
        symlink(folder.join("gone"), folder.join("side-link")).unwrap();
    }
    let got = search_in(&home, System::Linux, &agents, &[&home.folder("app")], None);
    assert_eq!(got, [None, None, None]);
}

// Breaks (bug): Unix names are looked for on Windows.
#[test]
fn lookup_search_d6_windows_by_value_looks_for_a_programs_endings() {
    let home = Home::new();
    let a = home.folder("app");
    let file = home.stand_in("app", "side-one.cmd");
    home.stand_in("app", "side-bare");
    let agents: [&[Program]; 2] = [ONE, &[anywhere("side-bare")]];
    let got = search_in(&home, System::Windows, &agents, &[&a], None);
    let word = command_of(System::Windows, &file);
    assert_eq!(got, [found("side-one", &file, Step::AppPath, word), None]);
}
