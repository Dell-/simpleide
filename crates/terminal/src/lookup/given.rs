//! The check of a path the user gave for an agent's program.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::program::WINDOWS_ENDINGS;
use super::{System, is_typable};
use crate::os;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    NotWhole,
    Nothing,
    Folder,
    NotRunnable,
    WrongEnding,
    CannotLook(String),
    Unseen,
}

/// A path as the user gave it; `~` is `home`. Looks at the disk; starts nothing.
pub fn given(system: System, text: &str, home: Option<&Path>) -> Result<PathBuf, Fault> {
    if !is_typable(text) {
        return Err(Fault::Unseen);
    }
    let path = whole_path(system, text, home).ok_or(Fault::NotWhole)?;
    let lower = text.to_ascii_lowercase();
    if system == System::Windows && !WINDOWS_ENDINGS.iter().any(|ending| lower.ends_with(ending)) {
        return Err(Fault::WrongEnding);
    }
    let found = fs::metadata(&path).map_err(|error| match error.kind() {
        // Text after a program makes it a folder of the path.
        ErrorKind::NotFound | ErrorKind::NotADirectory => Fault::Nothing,
        kind => Fault::CannotLook(kind.to_string().to_lowercase()),
    })?;
    if found.is_dir() {
        return Err(Fault::Folder);
    }
    // Windows has no right to run: the ending says it.
    if system != System::Windows && !os::is_executable(&path) {
        return Err(Fault::NotRunnable);
    }
    // `~` brings the home into the typed line too.
    if !path.to_str().is_some_and(is_typable) {
        return Err(Fault::Unseen);
    }
    Ok(path)
}

/// `text` as a path that does not depend on the working folder.
fn whole_path(system: System, text: &str, home: Option<&Path>) -> Option<PathBuf> {
    let windows = system == System::Windows;
    let below = text.strip_prefix("~/").or_else(|| text.strip_prefix(r"~\").filter(|_| windows));
    let path = match below {
        Some(below) => {
            let below = below.trim_start_matches(|c| c == '/' || windows && c == '\\');
            home.map(|home| home.join(below))
        }
        None if text == "~" => home.map(Path::to_path_buf),
        // Judged on the text: the running system's rule would not know a drive letter everywhere.
        None if windows => return is_whole_on_windows(text).then(|| PathBuf::from(text)),
        None => Some(PathBuf::from(text)),
    };
    path.filter(|path| path.is_absolute())
}

fn is_whole_on_windows(text: &str) -> bool {
    let on_a_drive = matches!(text.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic());
    on_a_drive || text.starts_with(r"\\")
}
