//! The folders where installers and version managers put a user's programs. An app started from the desktop may
//! lack them in its `PATH`: a shell's own files add them.

use std::cmp::Reverse;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::os;

/// Whose folders are meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Linux,
    Macos,
    Windows,
}

impl System {
    pub fn running() -> System {
        os::running_system()
    }
}

const HOMEBREW_AND_LOCAL: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
const AFTER_HOMEBREW_PREFIX: [&str; 2] = ["/opt/local/bin", "/snap/bin"];
/// A variable and a folder below the one it names.
const WINDOWS_FOLDERS: [(&str, &str); 20] = [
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
];
/// Below `USERPROFILE`: not in the list of the installers' places, kept so that no agent found before is lost.
const WINDOWS_KEPT: [&str; 5] = [".claude/local", ".npm-global/bin", ".volta/bin", ".cargo/bin", "bin"];

/// For the window's tests, whose facts set the variable: what is installed on the computer that runs them must not show
/// in their exact lists.
#[cfg(feature = "test-support")]
pub(super) fn leave_out_system_folders(var: &dyn Fn(&str) -> Option<OsString>, folders: &mut Vec<PathBuf>) {
    if var("SIMPLE_IDE_NO_SYSTEM_FOLDERS").is_some() {
        let system = || HOMEBREW_AND_LOCAL.iter().chain(&AFTER_HOMEBREW_PREFIX);
        folders.retain(|folder| !system().any(|left_out| folder == Path::new(left_out)));
    }
}

/// The usual folders of `system` in the order they are tried. Lists a few folders of versions; starts nothing.
/// `var` reads the environment.
pub fn usual(system: System, var: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    match system {
        System::Windows => windows(var),
        System::Linux | System::Macos => {
            let mut paths = home(system, var).map(|home| below_home(system, &home, var)).unwrap_or_default();
            paths.extend(HOMEBREW_AND_LOCAL.map(PathBuf::from));
            paths.extend(absolute(var, "HOMEBREW_PREFIX").map(|prefix| prefix.join("bin")));
            paths.extend(AFTER_HOMEBREW_PREFIX.map(PathBuf::from));
            paths
        }
    }
}

/// The user's home on `system`, the one the usual folders are below.
pub fn home(system: System, var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    match system {
        System::Windows => absolute(var, "USERPROFILE"),
        System::Linux | System::Macos => {
            var("HOME").or_else(|| var("USERPROFILE")).map(PathBuf::from).filter(|home| home.is_absolute())
        }
    }
}

/// The folder `variable` names. Only an absolute path: a relative one would be taken below the working folder, which
/// can be a project.
fn absolute(var: &dyn Fn(&str) -> Option<OsString>, variable: &str) -> Option<PathBuf> {
    var(variable).map(PathBuf::from).filter(|folder| folder.is_absolute())
}

fn below_home(system: System, home: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let moved = |variable: &str, default: &str| absolute(var, variable).unwrap_or_else(|| home.join(default));
    // fnm takes the first of these that exists; the last is its old place on macOS.
    let mut fnm = vec![home.join(".local/share/fnm"), home.join(".fnm")];
    if system == System::Macos {
        fnm.push(home.join("Library/Application Support/fnm"));
    }
    let pnpm = home.join(if system == System::Macos { "Library/pnpm" } else { ".local/share/pnpm" });
    let nvs = moved("NVS_HOME", ".nvs");
    // Added, not moved: most installers write to `~/.local/bin` whatever the variable says.
    let mut paths: Vec<PathBuf> = absolute(var, "XDG_BIN_HOME").into_iter().collect();
    paths.extend([
        home.join(".local/bin"),
        home.join("bin"),
        home.join(".claude/local"),
        home.join(".opencode/bin"),
        moved("AMP_HOME", ".amp").join("bin"),
        moved("GROK_HOME", ".grok").join("bin"),
        home.join(".npm-global/bin"),
        moved("BUN_INSTALL", ".bun").join("bin"),
        moved("VOLTA_HOME", ".volta").join("bin"),
        home.join(".cargo/bin"),
        nvs.join("default/bin"),
        moved("ASDF_DATA_DIR", ".asdf").join("shims"),
        home.join(".local/share/mise/shims"),
        moved("N_PREFIX", "n").join("bin"),
        home.join(".yarn/bin"),
    ]);
    paths.extend(fnm.iter().map(|fnm| fnm.join("aliases/default/bin")));
    paths.extend([pnpm.clone(), pnpm.join("bin")]);
    let mut nvm = vec![moved("NVM_DIR", ".nvm")];
    nvm.extend(absolute(var, "XDG_CONFIG_HOME").map(|config| config.join("nvm")));
    paths.extend(nvm_versions(&nvm));
    let nvs_architectures = newest_first(&[nvs.join("node")]).into_iter().flat_map(|version| folders_in(&version));
    paths.extend(nvs_architectures.map(|architecture| architecture.join("bin")));
    let mise = newest_first(&[home.join(".local/share/mise/installs/node")]);
    paths.extend(mise.into_iter().map(|version| version.join("bin")));
    let fnm_roots: Vec<PathBuf> = fnm.iter().map(|fnm| fnm.join("node-versions")).collect();
    let fnm_versions = newest_first(&fnm_roots);
    paths.extend(fnm_versions.into_iter().map(|version| version.join("installation/bin")));
    if system == System::Macos {
        let python = newest_first(&[home.join("Library/Python")]);
        paths.extend(python.into_iter().map(|version| version.join("bin")));
    }
    paths
}

fn windows(var: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    // Part by part: a `/` inside one joined text would stay in the typed word on Windows.
    let below = |variable: &str, folder: &str| {
        let parts = folder.split_terminator('/');
        absolute(var, variable).map(|base| parts.fold(base, |path, part| path.join(part)))
    };
    let mut paths: Vec<PathBuf> = WINDOWS_FOLDERS.iter().filter_map(|(variable, folder)| below(variable, folder)).collect();
    let nvs = newest_first(below("LOCALAPPDATA", "nvs/node").as_slice());
    paths.extend(nvs.into_iter().flat_map(|version| folders_in(&version)));
    let fnm = newest_first(below("APPDATA", "fnm/node-versions").as_slice());
    paths.extend(fnm.into_iter().map(|version| version.join("installation")));
    paths.extend(WINDOWS_KEPT.iter().filter_map(|folder| below("USERPROFILE", folder)));
    paths
}

fn nvm_versions(homes: &[PathBuf]) -> impl Iterator<Item = PathBuf> {
    let roots: Vec<PathBuf> = homes.iter().map(|nvm| nvm.join("versions/node")).collect();
    newest_first(&roots).into_iter().map(|version| version.join("bin"))
}

/// The folders in all of `roots` as one list, the newest version first: the newest is most likely the one in use.
/// A name that is no version comes last. The name settles a tie, or the disk's order would.
fn newest_first(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = roots.iter().flat_map(|root| folders_in(root)).collect();
    folders.sort_by_cached_key(|folder| Reverse((version(folder), folder.file_name().map(OsString::from))));
    folders
}

/// Empty when `folder` cannot be read.
fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(|path| path.is_dir()).collect()
}

/// The numbers of a folder named as a version, as `v24.1.0` or `3.12`: compared as numbers, 24 is after 9.
fn version(folder: &Path) -> Option<Vec<u64>> {
    let name = folder.file_name()?.to_str()?;
    name.strip_prefix('v').unwrap_or(name).split('.').map(|part| part.parse().ok()).collect()
}
