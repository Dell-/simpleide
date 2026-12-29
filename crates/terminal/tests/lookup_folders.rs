//! The usual folders a launch's program is looked for in. Every home is made up in a temporary folder and every
//! program is a stand-in that writes a file beside it when run: the look-up must run none.
#![cfg(unix)]

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use terminal::lookup::{Env, Program, System, home, search, shell_home, usual};

struct Home {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Home {
    fn new() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        Home { _dir: dir, root }
    }

    /// A stand-in `name` in `folder`, relative to the made-up home unless absolute.
    fn stand_in(&self, folder: impl AsRef<Path>, name: &str) -> PathBuf {
        let folder = self.root.join(folder);
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(name);
        fs::write(&file, "#!/bin/sh\necho > \"$0.ran\"\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    /// An environment with this `HOME` and `more`, whose values are taken as they are.
    fn var<'a>(&'a self, more: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| match more.iter().find(|(variable, _)| *variable == name) {
            Some((_, value)) => Some(value.into()),
            None => (name == "HOME").then(|| self.root.clone().into_os_string()),
        }
    }

    fn paths(&self, system: System, more: &[(&str, &str)]) -> Vec<PathBuf> {
        usual(system, &self.var(more))
    }

    fn assert_nothing_run(&self) {
        fn ran(folder: &Path) -> bool {
            fs::read_dir(folder).unwrap().flatten().any(|entry| {
                let is_folder = entry.file_type().unwrap().is_dir();
                if is_folder { ran(&entry.path()) } else { entry.path().extension().is_some_and(|end| end == "ran") }
            })
        }
        assert!(!ran(&self.root), "a stand-in was run");
    }
}

fn found(name: &str, var: impl Fn(&str) -> Option<OsString>) -> Option<String> {
    let programs = [Program { name: String::from(name).leak(), only_in: &[] }];
    let env = Env { system: System::running(), var: &var, shell_path: None };
    search(&[&programs], &env).remove(0).map(|found| found.command)
}

fn text(file: &Path) -> String {
    file.to_str().unwrap().to_string()
}

/// The folders below the home that come before those of one system, in the order they are tried.
const BEFORE: [&str; 16] = [
    ".local/bin",
    "bin",
    ".claude/local",
    ".opencode/bin",
    ".amp/bin",
    ".grok/bin",
    ".npm-global/bin",
    ".bun/bin",
    ".volta/bin",
    ".cargo/bin",
    ".nvs/default/bin",
    ".asdf/shims",
    ".local/share/mise/shims",
    "n/bin",
    ".yarn/bin",
    // Under its own name on each system.
    "",
];
const LINUX: [&str; 4] =
    [".local/share/fnm/aliases/default/bin", ".fnm/aliases/default/bin", ".local/share/pnpm", ".local/share/pnpm/bin"];
const MACOS: [&str; 5] = [
    ".local/share/fnm/aliases/default/bin",
    ".fnm/aliases/default/bin",
    "Library/Application Support/fnm/aliases/default/bin",
    "Library/pnpm",
    "Library/pnpm/bin",
];
const SHARED: [&str; 4] = ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin", "/snap/bin"];

fn below_home<'a>(own: &'a [&str]) -> impl Iterator<Item = &'a str> {
    BEFORE.into_iter().filter(|folder| !folder.is_empty()).chain(own.iter().copied())
}

fn expected(home: &Home, own: &[&str]) -> Vec<PathBuf> {
    below_home(own).map(|folder| home.root.join(folder)).chain(SHARED.map(PathBuf::from)).collect()
}

// Breaks (bug): a folder is forgotten or misspelt, so an installed agent is not in the menu, or the order changes.
#[test]
fn lookup_linux_searches_every_usual_folder_in_order() {
    let home = Home::new();
    assert_eq!(home.paths(System::Linux, &[]), expected(&home, &LINUX));
}

// Breaks (bug): a listed folder is not searched by the running system, or one outside the list is.
#[cfg(target_os = "linux")]
#[test]
fn lookup_a_command_is_found_in_every_usual_folder_below_the_home() {
    let home = Home::new();
    for (n, folder) in below_home(&LINUX).enumerate() {
        let name = format!("side-{n}");
        let file = home.stand_in(folder, &name);
        assert_eq!(found(&name, home.var(&[])), Some(text(&file)), "{folder}");
    }
    home.stand_in("elsewhere/bin", "side-elsewhere");
    assert_eq!(found("side-elsewhere", home.var(&[])), None);
    home.assert_nothing_run();
}

// Breaks (bug): macOS places are searched under their Linux names.
#[test]
fn lookup_macos_has_its_own_places_for_fnm_and_pnpm() {
    let home = Home::new();
    assert_eq!(home.paths(System::Macos, &[]), expected(&home, &MACOS));
}

// Breaks (bug): the space in a macOS place splits the typed line.
#[cfg(target_os = "linux")]
#[test]
fn lookup_a_path_with_a_space_is_typed_as_one_word() {
    let home = Home::new();
    let folder = home.root.join("Library/Application Support/bin");
    let file = home.stand_in(&folder, "side-spaced");
    let value = text(&folder);
    assert_eq!(found("side-spaced", home.var(&[("XDG_BIN_HOME", &value)])), Some(format!("'{}'", file.display())));
    home.assert_nothing_run();
}

// Breaks (bug): a folder that is elsewhere by the user's variable is not searched.
#[test]
fn lookup_a_variable_with_an_absolute_path_moves_its_folder() {
    let home = Home::new();
    let moved = [
        ("AMP_HOME", ".amp/bin", "bin"),
        ("GROK_HOME", ".grok/bin", "bin"),
        ("BUN_INSTALL", ".bun/bin", "bin"),
        ("VOLTA_HOME", ".volta/bin", "bin"),
        ("NVS_HOME", ".nvs/default/bin", "default/bin"),
        ("ASDF_DATA_DIR", ".asdf/shims", "shims"),
        ("N_PREFIX", "n/bin", "bin"),
    ];
    for (variable, default, below) in moved {
        let elsewhere = home.root.join("elsewhere").join(variable);
        let value = text(&elsewhere);
        let wanted: Vec<PathBuf> = expected(&home, &LINUX)
            .into_iter()
            .map(|folder| if folder == home.root.join(default) { elsewhere.join(below) } else { folder })
            .collect();
        assert_eq!(home.paths(System::Linux, &[(variable, &value)]), wanted, "{variable}");
    }
}

// Breaks (bug): an agent in `~/.local/bin`, where installers write whatever `XDG_BIN_HOME` says, is lost.
#[test]
fn lookup_xdg_bin_home_adds_a_folder_before_local_bin() {
    let home = Home::new();
    let elsewhere = home.root.join("elsewhere");
    let mut wanted = expected(&home, &LINUX);
    wanted.insert(0, elsewhere.clone());
    assert_eq!(home.paths(System::Linux, &[("XDG_BIN_HOME", &text(&elsewhere))]), wanted);
}

// Breaks (bug): a relative value makes the search look below the working folder, which can be a project.
#[test]
fn lookup_a_variable_with_a_relative_path_moves_nothing() {
    let home = Home::new();
    let variables = [
        "XDG_BIN_HOME",
        "AMP_HOME",
        "GROK_HOME",
        "BUN_INSTALL",
        "VOLTA_HOME",
        "NVS_HOME",
        "ASDF_DATA_DIR",
        "N_PREFIX",
        "HOMEBREW_PREFIX",
    ];
    let relative = variables.map(|variable| (variable, "elsewhere"));
    assert_eq!(home.paths(System::Linux, &relative), expected(&home, &LINUX));
}

// Breaks (bug): a relative `NVM_DIR` or `XDG_CONFIG_HOME` lists versions below the working folder.
#[test]
fn lookup_a_relative_path_to_versions_of_nvm_lists_none() {
    let home = Home::new();
    for versions in ["elsewhere/versions/node/v24.1.0", "elsewhere/nvm/versions/node/v24.1.0"] {
        fs::create_dir_all(home.root.join(versions)).unwrap();
    }
    // Up to `/` from the working folder of the test, so that the value does name the made-up folder.
    let up: PathBuf = std::env::current_dir().unwrap().components().skip(1).map(|_| "..").collect();
    let relative = text(&up.join(home.root.strip_prefix("/").unwrap()).join("elsewhere"));
    assert!(Path::new(&relative).join("nvm").is_dir());
    let variables = [("NVM_DIR", relative.as_str()), ("XDG_CONFIG_HOME", relative.as_str())];
    assert_eq!(home.paths(System::Linux, &variables), expected(&home, &LINUX));
}

// Breaks (bug): a Homebrew that is not in a fixed folder is not searched, or comes out of its place.
#[test]
fn lookup_homebrew_prefix_adds_its_folder_to_the_shared_ones() {
    let home = Home::new();
    let prefix = home.root.join("brew");
    let value = text(&prefix);
    for (system, own) in [(System::Linux, &LINUX[..]), (System::Macos, &MACOS[..])] {
        let mut wanted = expected(&home, own);
        let after = wanted.iter().position(|folder| folder == Path::new("/usr/local/bin")).unwrap();
        wanted.insert(after + 1, prefix.join("bin"));
        assert_eq!(home.paths(system, &[("HOMEBREW_PREFIX", &value)]), wanted, "{system:?}");
    }
}

// Breaks (bug): the order of the list is lost, so another copy of a program is typed.
#[cfg(target_os = "linux")]
#[test]
fn lookup_the_earlier_folder_wins() {
    let home = Home::new();
    home.stand_in(".nvs/default/bin", "side-twice");
    let first = home.stand_in(".local/bin", "side-twice");
    assert_eq!(found("side-twice", home.var(&[])), Some(text(&first)));
    home.assert_nothing_run();
}

// Breaks (bug): without a home the search looks below `/` or the working folder, or the `PATH` no longer answers.
#[test]
fn lookup_without_a_home_only_the_shared_folders_and_the_path_are_searched() {
    let home = Home::new();
    let on_path = home.stand_in("path", "side-on-path");
    let folder = text(on_path.parent().unwrap());
    for value in [None, Some("elsewhere")] {
        let var = |name: &str| match name {
            "PATH" => Some(OsString::from(&folder)),
            "HOME" => value.map(OsString::from),
            _ => None,
        };
        assert_eq!(usual(System::Linux, &var), SHARED.map(PathBuf::from), "{value:?}");
        assert_eq!(found("side-on-path", var), Some(text(&on_path)));
    }
    home.assert_nothing_run();
}

// Breaks (bug): a version manager's folder is not searched, or an older version comes before a newer one (text sort).
#[test]
fn lookup_versions_are_listed_newest_first() {
    let home = Home::new();
    let config = home.root.join("config");
    let versioned = [
        (System::Linux, ".nvm/versions/node", "bin"),
        (System::Linux, "config/nvm/versions/node", "bin"),
        (System::Linux, ".local/share/mise/installs/node", "bin"),
        (System::Linux, ".local/share/fnm/node-versions", "installation/bin"),
        (System::Linux, ".fnm/node-versions", "installation/bin"),
        (System::Macos, ".local/share/fnm/node-versions", "installation/bin"),
        (System::Macos, ".fnm/node-versions", "installation/bin"),
        (System::Macos, "Library/Application Support/fnm/node-versions", "installation/bin"),
        (System::Macos, "Library/Python", "bin"),
    ];
    for (system, versions, below) in versioned {
        let root = home.root.join(versions);
        for version in ["v9.11.2", "v24.1.0", "v24.0.9"] {
            fs::create_dir_all(root.join(version)).unwrap();
        }
        let listed: Vec<PathBuf> = home.paths(system, &[("XDG_CONFIG_HOME", &text(&config))]);
        let listed: Vec<PathBuf> = listed.into_iter().filter(|path| path.starts_with(&root)).collect();
        let wanted = ["v24.1.0", "v24.0.9", "v9.11.2"].map(|version| root.join(version).join(below));
        assert_eq!(listed, wanted, "{versions}");
        fs::remove_dir_all(&root).unwrap();
    }
}

// Breaks (bug): an older version wins because its fnm folder is searched first.
#[test]
fn lookup_fnm_versions_of_all_its_folders_are_one_list() {
    let home = Home::new();
    let versions = [
        ".local/share/fnm/node-versions/v20.0.0",
        ".fnm/node-versions/v24.0.0",
        "Library/Application Support/fnm/node-versions/v22.0.0",
    ]
    .map(|version| home.root.join(version));
    for version in &versions {
        fs::create_dir_all(version).unwrap();
    }
    let listed: Vec<PathBuf> = home.paths(System::Macos, &[]);
    let listed: Vec<PathBuf> = listed.into_iter().filter(|path| path.ends_with("installation/bin")).collect();
    let [oldest, newest, middle] = versions.map(|version| version.join("installation/bin"));
    assert_eq!(listed, [newest, middle, oldest]);
}

// Breaks (bug): nvm's versions are searched in one of its two places only, or `NVM_DIR` is ignored.
#[test]
fn lookup_nvm_versions_of_both_places_are_one_list() {
    let home = Home::new();
    let (nvm, config) = (home.root.join("moved-nvm"), home.root.join("config"));
    let (newer, older) = (config.join("nvm/versions/node/v24.1.0"), nvm.join("versions/node/v22.0.0"));
    for folder in [&newer, &older, &home.root.join(".nvm/versions/node/v26.0.0")] {
        fs::create_dir_all(folder).unwrap();
    }
    let moved = [("NVM_DIR", text(&nvm)), ("XDG_CONFIG_HOME", text(&config))];
    let moved = moved.each_ref().map(|(variable, value)| (*variable, value.as_str()));
    let listed: Vec<PathBuf> = home.paths(System::Linux, &moved);
    let listed: Vec<PathBuf> =
        listed.into_iter().filter(|path| path.to_string_lossy().contains("/versions/")).collect();
    assert_eq!(listed, [newer.join("bin"), older.join("bin")]);
}

// Breaks (bug): the older version is typed.
#[cfg(target_os = "linux")]
#[test]
fn lookup_the_newest_version_wins_by_number() {
    let home = Home::new();
    for (name, versions, below) in [("side-nvm", ".nvm/versions/node", "bin"), ("side-nvs", ".nvs/node", "x64/bin")] {
        home.stand_in(format!("{versions}/v9.11.2/{below}"), name);
        let newest = home.stand_in(format!("{versions}/v24.1.0/{below}"), name);
        assert_eq!(found(name, home.var(&[])), Some(text(&newest)));
    }
    home.assert_nothing_run();
}

// Breaks (bug): `NVS_HOME` moves the default version of nvs but not the other versions.
#[cfg(target_os = "linux")]
#[test]
fn lookup_nvs_home_moves_its_versions() {
    let home = Home::new();
    let file = home.stand_in("moved-nvs/node/v24.1.0/x64/bin", "side-moved");
    let value = text(&home.root.join("moved-nvs"));
    assert_eq!(found("side-moved", home.var(&[("NVS_HOME", &value)])), Some(text(&file)));
    home.assert_nothing_run();
}

// Breaks (bug): one odd entry hides every version, or comes before them.
#[test]
fn lookup_an_odd_entry_among_the_versions_hides_none() {
    let home = Home::new();
    let versions = home.root.join(".nvm/versions/node");
    for folder in ["v24.1.0", "current", "v9.11.2"] {
        fs::create_dir_all(versions.join(folder)).unwrap();
    }
    fs::write(versions.join("v30.0.0"), "").unwrap();
    std::os::unix::fs::symlink(home.root.join("nothing"), versions.join("v31.0.0")).unwrap();
    fs::create_dir_all(home.root.join(".nvs")).unwrap();
    fs::write(home.root.join(".nvs/node"), "").unwrap();
    let listed: Vec<PathBuf> = home.paths(System::Linux, &[]);
    let listed: Vec<PathBuf> = listed.into_iter().filter(|path| path.starts_with(&versions)).collect();
    assert_eq!(listed, ["v24.1.0", "v9.11.2", "current"].map(|version| versions.join(version).join("bin")));
}

// Breaks (bug): which of two versions that are no numbers is typed depends on the file system.
#[test]
fn lookup_names_that_are_no_version_are_listed_by_name() {
    let home = Home::new();
    let versions = home.root.join(".nvm/versions/node");
    let names = [3, 7, 1, 8, 5, 2, 6, 4].map(|n| format!("v24.0.0-rc.{n}"));
    for name in &names {
        fs::create_dir_all(versions.join(name)).unwrap();
    }
    let listed: Vec<PathBuf> = home.paths(System::Linux, &[]);
    let listed: Vec<PathBuf> = listed.into_iter().filter(|path| path.starts_with(&versions)).collect();
    let wanted = [8, 7, 6, 5, 4, 3, 2, 1].map(|n| versions.join(format!("v24.0.0-rc.{n}")).join("bin"));
    assert_eq!(listed, wanted);
}

type HomeCase<'a> = (System, &'a [(&'a str, &'a str)], Option<&'a str>);

// Breaks (bug): a drawn path shows the user's name instead of `~`, or `~` in front of a path that is not below a home.
#[test]
fn lookup_the_home_is_the_one_the_usual_folders_are_below() {
    let both = [("HOME", "/one"), ("USERPROFILE", "/two")];
    let profile = [("USERPROFILE", "/two")];
    let cases: [HomeCase; 6] = [
        (System::Linux, &both, Some("/one")),
        (System::Macos, &profile, Some("/two")),
        (System::Windows, &both, Some("/two")),
        (System::Windows, &[("HOME", "/one")], None),
        (System::Linux, &[("HOME", "")], None),
        (System::Linux, &[("HOME", "relative")], None),
    ];
    for (system, variables, expected) in cases {
        let var = |name: &str| variables.iter().find(|(variable, _)| *variable == name).map(|(_, value)| value.into());
        assert_eq!(home(system, &var), expected.map(PathBuf::from), "{system:?} {variables:?}");
    }
}

// Breaks (bug): the page says that the shell is asked where no shell is.
#[test]
fn lookup_a_shell_is_asked_only_outside_windows_and_with_a_whole_home() {
    let whole = Some(std::ffi::OsStr::new("/one"));
    assert_eq!(shell_home(System::Linux, whole), Some(Path::new("/one")));
    assert_eq!(shell_home(System::Macos, whole), Some(Path::new("/one")));
    assert_eq!(shell_home(System::Windows, whole), None);
    assert_eq!(shell_home(System::Linux, Some(std::ffi::OsStr::new("one"))), None);
    assert_eq!(shell_home(System::Linux, None), None);
}
