//! Windows: which shell a terminal starts and how it is written for the pseudoconsole. Pure, so every system tests it.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
#[cfg(any(windows, test))]
use std::sync::OnceLock;

use crate::lookup::{System, folders_of, path_variable};

/// What the pseudoconsole is given to start.
#[derive(Debug, PartialEq, Eq)]
pub struct ShellCommand {
    pub program: String,
    pub args: Vec<String>,
    pub escape_args: bool,
}

/// PowerShell 7 from its own folder, then from `Path`; else Windows PowerShell, whether it is there or not, so that a
/// failed start names it.
pub fn windows_shell(
    var: &dyn Fn(&str) -> Option<OsString>,
    is_file: &dyn Fn(&Path) -> bool,
    system_folder: &Path,
) -> PathBuf {
    let program_files = var("ProgramFiles").map(PathBuf::from).filter(|folder| folder.is_absolute());
    let installed = program_files.map(|folder| folder.join("PowerShell").join("7"));
    let on_path = folders_of(System::Windows, &path_variable(System::Windows, var));
    installed
        .into_iter()
        .chain(on_path)
        .map(|folder| folder.join("pwsh.exe"))
        .find(|file| is_file(file))
        .unwrap_or_else(|| system_folder.join("WindowsPowerShell").join("v1.0").join("powershell.exe"))
}

/// The choice reads the disk, which the UI thread must not do for each terminal, and a tab's name and its program
/// must come from one answer.
#[cfg(any(windows, test))]
pub(crate) fn kept_shell<'a>(
    kept: &'a OnceLock<PathBuf>,
    var: &dyn Fn(&str) -> Option<OsString>,
    is_file: &dyn Fn(&Path) -> bool,
    system_folder: &Path,
) -> &'a Path {
    kept.get_or_init(|| windows_shell(var, is_file, system_folder))
}

/// The folder a shell is started in. On Windows the app holds its folders as `canonicalize` answers, in the `\\?\` form,
/// which `cmd.exe`, and so every `.cmd`, refuses: it moves to the Windows folder. A folder that only the long form
/// names stays as it is, so that no shell starts in another folder than the one asked for.
pub(crate) fn shell_folder(system: System, folder: &Path) -> PathBuf {
    let plain = match system {
        System::Windows => folder.to_str().and_then(plain_form),
        System::Linux | System::Macos => None,
    };
    plain.map_or_else(|| folder.into(), PathBuf::from)
}

fn plain_form(folder: &str) -> Option<String> {
    /// What a process takes for its current folder: MAX_PATH without the closing backslash and NUL.
    const LONGEST: usize = 258;
    let rest = folder.strip_prefix(r"\\?\")?;
    let (plain, names) = match rest.strip_prefix(r"UNC\") {
        Some(share) => (format!(r"\\{share}"), share),
        None => match rest.as_bytes() {
            [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic() => (rest.into(), &rest[3..]),
            _ => return None,
        },
    };
    let same = plain.encode_utf16().count() <= LONGEST && names.split('\\').all(reads_the_same_in_the_plain_form);
    same.then_some(plain)
}

/// The plain form drops a closing dot or space and takes a device's name, with or without an ending, for the device.
fn reads_the_same_in_the_plain_form(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_uppercase();
    let port = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(port, Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"));
    !device && !name.ends_with(['.', ' '])
}

/// Refused for Windows: a shell with a quote or a NUL, or without a whole path. It comes from a caller, and the quotes
/// round it hold only such a path.
pub fn shell_command(system: System, shell: &str, args: Vec<String>) -> io::Result<ShellCommand> {
    if system == System::Windows && !is_whole_windows_path(shell) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(match system {
        // alacritty writes the program into the command line as it is and names no application, so Windows would try
        // `C:\Program.exe` first for a path below `C:\Program Files`. A Windows path holds no quote.
        System::Windows => ShellCommand { program: format!("\"{shell}\""), args, escape_args: true },
        System::Linux | System::Macos => ShellCommand { program: shell.into(), args, escape_args: false },
    })
}

/// By the string, so that every system gives the same answer: a drive with its root, or a share.
fn is_whole_windows_path(path: &str) -> bool {
    let is_separator = |c: u8| c == b'\\' || c == b'/';
    let whole = match path.as_bytes() {
        [drive, b':', root, ..] => drive.is_ascii_alphabetic() && is_separator(*root),
        [first, second, ..] => is_separator(*first) && is_separator(*second),
        _ => false,
    };
    whole && !path.contains(['"', '\0'])
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn the_shell_is_looked_for_once_and_later_questions_ask_for_no_file() {
        let program_files = std::env::temp_dir().into_os_string();
        let var = |name: &str| (name == "ProgramFiles").then(|| program_files.clone());
        let asked = Cell::new(0);
        let is_file = |_: &Path| {
            asked.set(asked.get() + 1);
            true
        };
        let kept = OnceLock::new();
        let first = kept_shell(&kept, &var, &is_file, Path::new("/system32"));
        let looks = asked.get();
        assert!(looks > 0);
        assert_eq!(kept_shell(&kept, &var, &is_file, Path::new("/system32")), first);
        assert_eq!(asked.get(), looks);
    }

    #[test]
    fn a_shell_gets_a_long_form_folder_in_the_plain_form_where_that_names_the_same_folder() {
        let at_the_limit = format!(r"C:\{}", "a".repeat(255));
        let too_long = format!(r"\\?\C:\{}", "a".repeat(256));
        let given = |folder: &str| shell_folder(System::Windows, Path::new(folder));
        for (long, plain) in [
            (r"\\?\C:\work\app", r"C:\work\app"),
            (r"\\?\c:\", r"c:\"),
            (r"\\?\UNC\server\share\dir", r"\\server\share\dir"),
            (r"\\?\C:\console\com10\lpt\a.nul", r"C:\console\com10\lpt\a.nul"),
            (&format!(r"\\?\{at_the_limit}"), at_the_limit.as_str()),
        ] {
            assert_eq!(given(long), Path::new(plain), "{long}");
        }
        for kept in [
            r"C:\work\app",
            r"\\server\share",
            r"\\?\Volume{b75e2c83-0000-0000-0000-602f00000000}\work",
            r"\\?\C:\work\nul",
            r"\\?\C:\Con\app",
            r"\\?\C:\work\aux.old",
            r"\\?\C:\work\com1 .txt",
            r"\\?\C:\work\LPT9",
            r"\\?\UNC\server\share\prn",
            r"\\?\C:\work\dot.",
            r"\\?\C:\work \app",
            &too_long,
        ] {
            assert_eq!(given(kept), Path::new(kept), "{kept}");
        }
        let other = r"\\?\C:\work";
        assert_eq!(shell_folder(System::Linux, Path::new(other)), Path::new(other));
    }
}
