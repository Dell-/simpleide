//! A program's file and how a line of the shell names it.

use std::path::{Path, PathBuf};

use super::is_executable;

/// The file of `program` in `folder`, when a shell would start it from there by its bare name.
pub(crate) fn program_in(folder: &Path, program: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        let files = [".exe", ".cmd", ".bat"].map(|ending| folder.join(format!("{program}{ending}")));
        return files.into_iter().find(|file| file.is_file());
    }
    Some(folder.join(program)).filter(|file| is_executable(file))
}

/// The program at `path` as a line of the system's usual shell starts it: PowerShell needs the call sign before a text in quotes.
pub(crate) fn shell_word(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        return format!("& '{}'", text.replace('\'', "''"));
    }
    let is_plain = text.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
    if is_plain { text.into_owned() } else { format!("'{}'", text.replace('\'', r"'\''")) }
}
