//! The page's words.

use terminal::lookup::{Fault, System};

use crate::agents::Whose;

pub(super) const HEAD_NAME: &str = "Agents";
pub(super) const HEAD_PROGRAM: &str = "Program";
pub(super) const HEAD_COMPUTER: &str = "on this computer";
pub(super) const LINE: &str =
    "Coding agents that “Open with Agent” in the file tree starts. For this computer, in every project.";
pub(super) const SHORT_LINE: &str = "Started by “Open with Agent” in the file tree. For every project.";
pub(super) const CHANGEABLE: &str = "A path in a box can be changed.";
pub(super) const LOOKED_AGAIN: &str = "The agents are looked for again each time this page is shown.";
pub(super) const HINT: &str = "Looked for again each time this page is shown.";
pub(super) const NOT_FOUND: &str = "Not found";
pub(super) const LOOKING: &str = "Looking…";
pub(super) const ASKING: &str = "Asking your shell for its PATH.";
pub(super) const NO_ANSWER: &str = "Your shell did not answer in 3 s, so its PATH is not used.";
pub(super) const NO_ANSWER_KEPT: &str = "Your shell did not answer in 3 s, so the PATH it gave before is used.";
pub(super) const ON_PATH: &str = "On the PATH";
pub(super) const ON_SHELL_PATH: &str = "On your shell's PATH";
pub(super) const IN_USUAL_PLACE: &str = "In a usual place";
pub(super) const SAVE: &str = "Save";
pub(super) const CANCEL: &str = "Cancel";
pub(super) const BROWSE: &str = "Browse…";
pub(super) const RESET: &str = "Reset to Default";
pub(super) const SAVE_OFF: &str = "Save: nothing is changed";
pub(super) const RESET_OFF: &str = "Reset to Default: nothing is changed";

pub(super) const USED: &str = "used";
pub(super) const UNDONE: &str = "The last change is undone.";
pub(super) const OTHER_PLACES: &str = "also in the folders of pnpm, Bun, Yarn, Volta, fnm, asdf, mise, n and others";

/// The heading of the places searched.
pub(super) fn looked_for(system: System, says_not_found: bool) -> String {
    let system = match system {
        System::Linux => "Linux",
        System::Macos => "macOS",
        System::Windows => "Windows",
    };
    let looked = format!("Looked for on {system}, in this order:");
    if says_not_found { format!("Not found. {looked}") } else { looked }
}

pub(super) fn paths_searched(system: System) -> &'static str {
    // On Windows the shell is not asked.
    match system {
        System::Windows => "on the PATH",
        System::Linux | System::Macos => "on your shell's PATH, then on the app's PATH",
    }
}

pub(super) fn whose(whose: Whose) -> &'static str {
    match whose {
        Whose::OwnInstaller => "its own installer",
        Whose::Npm => "npm",
        Whose::NpmWithNvs => "npm with nvs",
        Whose::NpmWithNvm => "npm with nvm",
        Whose::Homebrew => "Homebrew",
        Whose::Winget => "winget",
    }
}

/// Every program name, in the order they are tried.
fn names(programs: &[&str]) -> String {
    match programs {
        [rest @ .., last] if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => programs.concat(),
    }
}

/// The line under "Not found".
pub(super) fn not_found(programs: &[&str], short: bool) -> String {
    let names = names(programs);
    let places = if short { "in the usual places" } else { "on the PATH or in the usual places" };
    format!("No {names} {places}.")
}

pub(super) fn fault(fault: &Fault, programs: &[&str]) -> String {
    match fault {
        Fault::NotWhole if System::running() == System::Windows => "Give the whole path, from the drive on.".into(),
        Fault::NotWhole => "Give the whole path, from / or ~ on.".into(),
        // Not the edit field's sentence: the path was good when it was given.
        Fault::Nothing => "There is no file here any more.".into(),
        Fault::Folder => format!("This is a folder. Give the program in it, {}.", names(programs)),
        Fault::NotRunnable => "This file is not a program: it has no permission to run.".into(),
        Fault::WrongEnding => "This file is not a program: it ends in none of .exe, .cmd, .bat.".into(),
        Fault::CannotLook(reason) => format!("Cannot look here: {reason}."),
        Fault::Unseen => "This path has a character that cannot be typed in a terminal.".into(),
    }
}

/// Under the field: unlike the row's sentence, there never was a file.
pub(super) fn typed_fault(refused: &Fault, programs: &[&str]) -> String {
    match refused {
        Fault::Nothing => "There is no file here.".into(),
        other => fault(other, programs),
    }
}

pub(super) fn placeholder(found: Option<&str>, programs: &[&str]) -> String {
    match found {
        Some(path) => format!("Found: {path}"),
        None => format!("The whole path of {}", names(programs)),
    }
}

/// A save refused after its row was closed.
pub(super) fn refused(agent: &str, why: &str) -> String {
    format!("“{agent}”: {why}")
}

/// After a save (`given`) or a reset, with the path the row has now.
pub(super) fn changed(agent: &str, path: Option<&str>, given: bool) -> String {
    match path {
        Some(path) if given => format!("“{agent}” is now {path}."),
        Some(path) => format!("“{agent}” is {path} again."),
        None => format!("“{agent}” is not found now."),
    }
}

pub(super) fn changed_since(agent: &str) -> String {
    format!("“{agent}” has changed since then, so nothing is undone.")
}

pub(super) fn cannot_save(path: &str, reason: &str) -> String {
    format!("Cannot save {path}: {reason}.")
}

/// Under the user's path: what would be started without it.
pub(super) fn default(path: Option<&str>) -> String {
    format!("Default: {}", path.unwrap_or("not found"))
}

pub(super) fn cannot_read(file: &str, reason: &str) -> String {
    format!("Cannot read {file}: {reason}. The defaults are used.")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Breaks (bug): on Windows, where no test runs, the row of a file with another ending says something else.
    #[test]
    fn a_file_with_another_ending_is_no_program() {
        let said = fault(&Fault::WrongEnding, &["codex"]);
        assert_eq!(said, "This file is not a program: it ends in none of .exe, .cmd, .bat.");
    }
}
