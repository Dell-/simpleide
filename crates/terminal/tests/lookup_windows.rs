//! The search and the check for Windows, run by value: Windows folders are made below a temporary folder and the
//! variables point there. Every program is a stand-in that records a run; nothing must start one.
#![cfg(unix)]

mod stand_ins;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use stand_ins::Home;
use terminal::lookup::{Env, Fault, Found, Program, System, command_of, given, search, usual};

const ONE: &[Program] = &[Program { name: "side-one", only_in: &[] }];

/// The variables of a made-up Windows account, each a folder of its own below `home`.
fn variables(home: &Home) -> Vec<(&'static str, OsString)> {
    ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "ProgramFiles", "ProgramData", "NVM_SYMLINK"]
        .map(|name| (name, home.root.join(name).into_os_string()))
        .to_vec()
}

fn lookup_in(variables: &[(&str, OsString)]) -> impl Fn(&str) -> Option<OsString> {
    move |name| variables.iter().find(|(variable, _)| *variable == name).map(|(_, value)| value.clone())
}

fn find(home: &Home, variables: &[(&str, OsString)]) -> Option<Found> {
    let var = lookup_in(variables);
    let found = search(&[ONE], &Env { system: System::Windows, var: &var, shell_path: None }).remove(0);
    home.assert_nothing_run();
    found
}

/// The installers' folders in the order they are tried; the last row is a listed version.
const FOLDERS: [(&str, &str); 21] = [
    ("USERPROFILE", ".local/bin"),
    ("APPDATA", "npm"),
    ("LOCALAPPDATA", "Programs/OpenAI/Codex/bin"),
    ("LOCALAPPDATA", "cursor-agent"),
    ("LOCALAPPDATA", "qwen-code/bin"),
    ("LOCALAPPDATA", "GitHubCopilotCLI"),
    ("USERPROFILE", ".amp/bin"),
    ("USERPROFILE", ".opencode/bin"),
    ("USERPROFILE", ".grok/bin"),
    ("LOCALAPPDATA", "Microsoft/WinGet/Links"),
    ("ProgramFiles", "WinGet/Links"),
    ("LOCALAPPDATA", "Volta/bin"),
    ("LOCALAPPDATA", "nvs/default"),
    ("LOCALAPPDATA", "mise/shims"),
    ("LOCALAPPDATA", "pnpm"),
    ("LOCALAPPDATA", "pnpm/bin"),
    ("USERPROFILE", ".bun/bin"),
    ("NVM_SYMLINK", ""),
    ("USERPROFILE", "scoop/shims"),
    ("ProgramData", "chocolatey/bin"),
    ("LOCALAPPDATA", "nvs/node/v24.1.0/x64"),
];

/// Searched before, below `USERPROFILE`, and no installer's place: after all the others.
const KEPT: [&str; 5] = [".claude/local", ".npm-global/bin", ".volta/bin", ".cargo/bin", "bin"];

fn folder_of(home: &Home, variable: &str, below: &str) -> PathBuf {
    let base = home.root.join(variable);
    below.split('/').filter(|part| !part.is_empty()).fold(base, |folder, part| folder.join(part))
}

// Breaks (bug): Unix places and names on Windows.
#[test]
fn lookup_windows_a_program_in_each_folder_of_the_list_is_found() {
    for (variable, below) in FOLDERS {
        for ending in [".cmd", ".exe", ".bat"] {
            let home = Home::new();
            let file = home.stand_in(folder_of(&home, variable, below), &format!("side-one{ending}"));
            let got = find(&home, &variables(&home)).map(|found| found.file);
            assert_eq!(got, Some(file), "{variable} {below} {ending}");
        }
        let home = Home::new();
        home.stand_in(folder_of(&home, variable, below), "side-one");
        assert_eq!(find(&home, &variables(&home)), None, "{variable} {below} without an ending");
    }
}

#[test]
fn lookup_windows_the_list_is_in_order_the_newest_version_first() {
    let home = Home::new();
    for listed in ["nvs/node/v9.11.2/x64", "nvs/node/v24.1.0/x64"] {
        home.folder(folder_of(&home, "LOCALAPPDATA", listed));
    }
    for listed in ["fnm/node-versions/v9.11.2", "fnm/node-versions/v24.1.0"] {
        home.folder(folder_of(&home, "APPDATA", listed));
    }
    let mut wanted: Vec<PathBuf> = FOLDERS.iter().map(|(variable, below)| folder_of(&home, variable, below)).collect();
    wanted.push(folder_of(&home, "LOCALAPPDATA", "nvs/node/v9.11.2/x64"));
    for listed in ["fnm/node-versions/v24.1.0/installation", "fnm/node-versions/v9.11.2/installation"] {
        wanted.push(folder_of(&home, "APPDATA", listed));
    }
    wanted.extend(KEPT.map(|below| folder_of(&home, "USERPROFILE", below)));
    let mut all = variables(&home);
    // A `HOME` that a Unix tool set is not the profile folder.
    all.push(("HOME", home.root.join("HOME").into_os_string()));
    assert_eq!(usual(System::Windows, &lookup_in(&all)), wanted);
}

// Breaks (bug): an agent the menu showed is lost.
#[test]
fn lookup_windows_a_program_in_each_folder_searched_before_is_still_found() {
    for below in KEPT {
        let home = Home::new();
        let file = home.stand_in(folder_of(&home, "USERPROFILE", below), "side-one.cmd");
        assert_eq!(find(&home, &variables(&home)).map(|found| found.file), Some(file), "{below}");
    }
}

// Breaks (bug): a script or a batch file is started where the program lies beside it.
#[test]
fn lookup_windows_the_endings_of_one_folder_are_tried_in_order() {
    let home = Home::new();
    let files = [".exe", ".cmd", ".bat"].map(|ending| home.stand_in("all", &format!("side-one{ending}")));
    let path = path_of(&[home.root.join("all").to_str().unwrap()]);
    for file in files {
        assert_eq!(find(&home, &path).map(|found| found.file), Some(file.clone()));
        std::fs::remove_file(file).unwrap();
    }
}

// Breaks (bug): the whole path skipped without a word; the path split at the wrong sign.
#[test]
fn lookup_windows_the_path_is_read_under_each_spelling_and_split_at_semicolons() {
    let home = Home::new();
    let file = home.stand_in("second", "side-one.exe");
    let quoted = home.stand_in("with;sign", "side-one.exe");
    let empty = home.folder("empty");
    let folder = |file: &Path| file.parent().unwrap().display().to_string();
    let cases = [
        (format!("{};{}", empty.display(), folder(&file)), &file),
        (format!("\"{}\";{}", folder(&quoted), folder(&file)), &quoted),
    ];
    for name in ["Path", "PATH", "path"] {
        for (value, wanted) in &cases {
            let got = find(&home, &[(name, value.into())]);
            assert_eq!(got.map(|found| found.file), Some((*wanted).clone()), "{name} {value}");
        }
    }
    // `Path` comes first.
    let got = find(&home, &[("PATH", folder(&quoted).into()), ("Path", folder(&file).into())]);
    assert_eq!(got.map(|found| found.file), Some(file));
}

// Breaks (bug): the desktop app's alias is offered as Claude Code.
#[test]
fn lookup_windows_the_aliases_of_windows_apps_count_for_no_agent() {
    for folder in ["Microsoft/WindowsApps", "microsoft/windowsapps"] {
        let home = Home::new();
        let alias = home.stand_in(folder, "side-one.exe");
        let path = alias.parent().unwrap().as_os_str().to_os_string();
        assert_eq!(find(&home, &[("PATH", path)]), None, "{folder}");
    }
    let home = Home::new();
    let file = home.stand_in("Other/WindowsApps", "side-one.exe");
    let path = path_of(&[file.parent().unwrap().to_str().unwrap()]);
    assert_eq!(find(&home, &path).map(|found| found.file), Some(file), "only the Store's own folder");
}

// Breaks (bug): a script that the terminal cannot start is saved; a Unix rule decides on a Windows path.
#[test]
fn lookup_windows_a_given_path_is_judged_by_windows_rules() {
    let home = Home::new();
    let check = |text: &str| given(System::Windows, text, Some(&home.root));
    for whole in [r"C:\x\codex.exe", "C:/x/codex.cmd", r"\\host\share\a.bat", r"d:\x\CODEX.EXE"] {
        assert_eq!(check(whole), Err(Fault::Nothing), "{whole}");
    }
    for part in ["codex.exe", r"x\codex.exe", "C:codex.exe", r"\x\codex.exe", "/x/codex.exe", ""] {
        assert_eq!(check(part), Err(Fault::NotWhole), "{part}");
    }
    // The disk would say `Nothing`: no such file is here.
    for script in [r"C:\x\a.ps1", r"C:\x\a", "~"] {
        assert_eq!(check(script), Err(Fault::WrongEnding), "{script}");
    }
    assert_eq!(check("C:\\x\\a\u{202e}.exe"), Err(Fault::Unseen));

    let file = home.stand_in("bin", "side-one.cmd");
    std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    assert_eq!(check("~/bin/side-one.cmd"), Ok(file.clone()));
    // A second separator would leave the home for the drive's root or for another computer.
    for text in [r"~\\bin/side-one.cmd", r"~/\bin/side-one.cmd"] {
        assert_eq!(check(text), Ok(file.clone()), "{text}");
    }
    assert_eq!(check(r"~\none.cmd"), Err(Fault::Nothing));
    home.folder("folder.exe");
    assert_eq!(check("~/folder.exe"), Err(Fault::Folder));
    assert_eq!(given(System::Windows, "~/bin/side-one.cmd", None), Err(Fault::NotWhole));
    home.assert_nothing_run();
}

// Breaks (bug): one missing variable empties the list.
#[test]
fn lookup_windows_a_missing_or_relative_variable_leaves_out_its_folders_alone() {
    let home = Home::new();
    let mut left: Vec<PathBuf> = FOLDERS
        .iter()
        .filter(|(variable, _)| *variable != "LOCALAPPDATA")
        .map(|(variable, below)| folder_of(&home, variable, below))
        .collect();
    left.extend(KEPT.map(|below| folder_of(&home, "USERPROFILE", below)));
    let mut all = variables(&home);
    all.retain(|(name, _)| *name != "LOCALAPPDATA");
    assert_eq!(usual(System::Windows, &lookup_in(&all)), left);
    all.push(("LOCALAPPDATA", "relative".into()));
    assert_eq!(usual(System::Windows, &lookup_in(&all)), left);
}

// Breaks (bug): a folder with a curly quote in its name ends the quoted word, and the rest is run as a command.
#[test]
fn lookup_windows_a_quote_powershell_takes_is_doubled_in_the_typed_word() {
    for quote in ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'] {
        let file = format!(r"C:\a{quote};b\one.exe");
        let word = command_of(System::Windows, Path::new(&file));
        assert_eq!(word, format!(r"& 'C:\a{quote}{quote};b\one.exe'"), "{quote:?}");
    }
}

fn path_of(folders: &[&str]) -> [(&'static str, OsString); 1] {
    [("Path", folders.join(";").into())]
}

fn typed(found: Option<Found>) -> Option<(PathBuf, String)> {
    found.map(|found| (found.file, found.command))
}

// Breaks (bug): the typed name starts another file than the listed one: a script of the name, the alias of the desktop
// app, a file of the project's folder.
#[test]
fn lookup_windows_the_whole_path_is_typed_never_the_bare_name() {
    let home = Home::new();
    let file = home.stand_in("second", "side-one.cmd");
    let folder = file.parent().unwrap().to_str().unwrap();
    let apps = home.stand_in("Microsoft/WindowsApps", "side-one.exe");
    let apps = apps.parent().unwrap().to_str().unwrap();
    let whole = Some((file.clone(), command_of(System::Windows, &file)));
    for before in [None, Some("."), Some(apps)] {
        let folders: Vec<&str> = before.into_iter().chain([folder]).collect();
        let path = path_of(&folders);
        assert_eq!(typed(find(&home, &path)), whole, "{before:?} on the app's path");
        let var = lookup_in(&path);
        let env = Env { system: System::Windows, var: &var, shell_path: Some(path[0].1.as_os_str()) };
        assert_eq!(typed(search(&[ONE], &env).remove(0)), whole, "{before:?} on the shell's path");
    }
}

// Breaks (bug): a row is offered whose typed line loses or sends characters of the path.
#[test]
fn lookup_windows_a_path_that_cannot_be_typed_is_passed_over() {
    let home = Home::new();
    home.stand_in("turned\u{202e}", "side-one.exe");
    let file = home.stand_in("good", "side-one.exe");
    let folders = ["turned\u{202e}", "good"].map(|folder| home.root.join(folder).display().to_string());
    let path = path_of(&[&folders[0], &folders[1]]);
    let whole = Some((file.clone(), command_of(System::Windows, &file)));
    assert_eq!(typed(find(&home, &path)), whole);
}
