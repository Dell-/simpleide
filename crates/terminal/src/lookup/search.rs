//! The search for each agent's program, by steps and names.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::{System, command_of, folders_of, is_all_absolute, is_typable, path_variable, program_in, usual};

pub struct Program {
    pub name: &'static str,
    /// The ends of the folders in which alone the name counts (`Path::ends_with`); empty: everywhere. For a name
    /// that anybody's program may have. The caller's table holds them: this crate names no maker.
    pub only_in: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    AppPath,
    ShellPath,
    Usual,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub program: &'static str,
    pub file: PathBuf,
    pub step: Step,
    /// What is typed: the bare name or `file` as one shell word.
    pub command: String,
}

/// What a search reads besides the disk.
pub struct Env<'a> {
    pub system: System,
    pub var: &'a dyn Fn(&str) -> Option<OsString>,
    /// The `PATH` of the user's shell, once there is an answer.
    pub shell_path: Option<&'a OsStr>,
}

/// For each agent, its programs with the newest name first. Reads the disk; starts nothing.
pub fn search(agents: &[&[Program]], env: &Env) -> Vec<Option<Found>> {
    let app = path_variable(env.system, env.var);
    #[cfg_attr(not(feature = "test-support"), allow(unused_mut))]
    let mut folders = Folders {
        system: env.system,
        shell: env.shell_path.map(|path| SearchPath::new(env.system, path)),
        app: folders_of(env.system, &app),
        usual: usual(env.system, env.var),
    };
    // Every step's folders: the shell's own `PATH` has `/usr/local/bin` too.
    #[cfg(feature = "test-support")]
    {
        let shell = folders.shell.iter_mut().map(|shell| &mut shell.folders);
        for list in shell.chain([&mut folders.app, &mut folders.usual]) {
            super::folders::leave_out_system_folders(env.var, list);
        }
    }
    agents.iter().map(|programs| folders.find(programs)).collect()
}

struct Folders {
    system: System,
    shell: Option<SearchPath>,
    app: Vec<PathBuf>,
    usual: Vec<PathBuf>,
}

struct SearchPath {
    folders: Vec<PathBuf>,
    all_absolute: bool,
}

impl SearchPath {
    fn new(system: System, value: &OsStr) -> SearchPath {
        SearchPath { folders: folders_of(system, value), all_absolute: is_all_absolute(value) }
    }
}

impl Folders {
    /// The step decides before the order of the names.
    fn find(&self, programs: &[Program]) -> Option<Found> {
        let on_shell_path = || {
            let shell = self.shell.as_ref()?;
            let (program, file, command) =
                self.on_path(programs, &shell.folders, |name, file| self.word(shell, name, file))?;
            // Under the shell's rule for a typed word, or a file it passes over would make an unchanged path look new.
            let app = self.on_path(programs, &self.app, |name, file| self.word(shell, name, file));
            let step = if app.is_some_and(|(_, other, _)| other == file) { Step::AppPath } else { Step::ShellPath };
            Some(Found { program, file, step, command })
        };
        // Never a bare name: without the shell's answer nothing tells what its start files put before this path, and
        // with one the program is not on the shell's.
        let on_app_path = || {
            let (program, file, command) = self.on_path(programs, &self.app, |_, file| self.whole(file))?;
            Some(Found { program, file, step: Step::AppPath, command })
        };
        let in_usual = || {
            let (program, file, command) = programs.iter().find_map(|program| {
                let counts = |folder: &&PathBuf| {
                    program.only_in.is_empty() || program.only_in.iter().any(|end| folder.ends_with(end))
                };
                let folders = self.usual.iter().filter(counts);
                self.in_folders(program.name, folders, |_, file| self.whole(file))
            })?;
            Some(Found { program, file, step: Step::Usual, command })
        };
        on_shell_path().or_else(on_app_path).or_else(in_usual)
    }

    /// The word for `file`, found on `path`.
    fn word(&self, path: &SearchPath, name: &str, file: &Path) -> Option<String> {
        // PowerShell takes `name.ps1` before `name.cmd`, from any folder of its path, and an alias of the name too:
        // there only the whole path surely starts `file`.
        if self.system != System::Windows && path.all_absolute {
            return Some(name.to_string());
        }
        self.whole(file)
    }

    /// The word for `file` typed by its whole path; none when a terminal would not take that path as it is.
    fn whole(&self, file: &Path) -> Option<String> {
        file.to_str().is_some_and(is_typable).then(|| command_of(self.system, file))
    }

    /// A name that counts only in some folders is never looked for on a path.
    fn on_path<T>(
        &self,
        programs: &[Program],
        folders: &[PathBuf],
        typed: impl Fn(&'static str, &Path) -> Option<T>,
    ) -> Option<(&'static str, PathBuf, T)> {
        let mut everywhere = programs.iter().filter(|program| program.only_in.is_empty());
        everywhere.find_map(|program| self.in_folders(program.name, folders, &typed))
    }

    /// The first file of `name` that `typed` has a word for.
    fn in_folders<'a, T>(
        &self,
        name: &'static str,
        folders: impl IntoIterator<Item = &'a PathBuf>,
        typed: impl Fn(&'static str, &Path) -> Option<T>,
    ) -> Option<(&'static str, PathBuf, T)> {
        folders.into_iter().find_map(|folder| {
            let file = program_in(self.system, folder, name)?;
            let word = typed(name, &file)?;
            Some((name, file, word))
        })
    }
}
