use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, Stdio};

/// The per-user install folder that the install script makes; `None` where there is no such script.
pub fn user_install_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let data_home = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")))?;
        Some(data_home.join("simple-ide"))
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// Whether an install script makes the copy that is updated; elsewhere a copy updates itself where it lies.
pub fn has_installer() -> bool {
    cfg!(target_os = "linux")
}

/// The helpers that a build of this system is complete only with, by the list it was built with.
pub fn build_helpers() -> Vec<&'static str> {
    // The Windows build ships no helper.
    if cfg!(windows) {
        return Vec::new();
    }
    include_str!("../../../tools/install/helpers").lines().collect()
}

/// The file name of the executable `name` on this system.
pub fn program_file(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// A command for a program whose window nobody wants to see: this one has no console on Windows, which would open one for
/// each console program it starts.
pub fn background(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[cfg_attr(not(windows), expect(unused_mut))]
    let mut command = Command::new(program);
    // CREATE_NO_WINDOW
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command
}

/// The system's `tar`. On Windows by its path: another one earlier on PATH takes the `C:` of a path for a host.
pub fn tar() -> PathBuf {
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        return Path::new(&root).join("System32").join("tar.exe");
    }
    "tar".into()
}

/// Puts `from` in place of `to`, which may be a running program: that process keeps the old file. On Unix the rename is
/// the one atomic step. Windows refuses it over a running program but lets that be renamed, so the old file goes aside
/// first and comes back when the second rename fails.
pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(not(windows))]
    {
        std::fs::rename(from, to)
    }
    #[cfg(windows)]
    {
        let Err(refused) = std::fs::rename(from, to) else { return Ok(()) };
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        let aside = to.with_file_name(format!(".{name}{ASIDE}{}-{now}", process::id()));
        if std::fs::rename(to, &aside).is_err() {
            return Err(refused);
        }
        if let Err(error) = std::fs::rename(from, to) {
            let _ = std::fs::rename(&aside, to);
            return Err(error);
        }
        // Fails while the program runs; `Install::adopt` removes it at a later start.
        let _ = std::fs::remove_file(&aside);
        Ok(())
    }
}

/// What the names contain that `replace` gives to the old file on Windows and an install to the links it can undo with.
const ASIDE: &str = ".old-";
pub const UNDO: &str = ".undo-";

/// Whether a file is a name of a program that Windows did not let go while it ran.
pub fn is_left_over(file_name: &str) -> bool {
    file_name.starts_with(".simple-ide") && [ASIDE, UNDO].iter().any(|part| file_name.contains(part))
}

/// Makes `to` another name of `from`'s file, atomically (a temporary link, then a rename over `to`).
pub fn link_over(from: &Path, to: &Path) -> io::Result<()> {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let temporary = to.with_file_name(format!(".{name}.link-{}", process::id()));
    let _ = std::fs::remove_file(&temporary);
    std::fs::hard_link(from, &temporary)?;
    let renamed = replace(&temporary, to);
    // A rename over a name of the same file does nothing and leaves both.
    let _ = std::fs::remove_file(&temporary);
    renamed
}

/// A copied program must run: mode 755.
pub fn make_executable(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Starts `exe` with `args` in its own process group, so a hang-up of this instance's terminal does not reach it,
/// and with no standard input.
pub fn start_detached(exe: &Path, args: &[OsString]) -> io::Result<Child> {
    start_with_input(exe, args, None)
}

/// `start_detached` with `input` as the program's standard input.
pub fn start_with_input(exe: &Path, args: &[OsString], input: Option<Stdio>) -> io::Result<Child> {
    let mut command = Command::new(exe);
    command.args(args).stdin(input.unwrap_or_else(Stdio::null));
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    // CREATE_NEW_PROCESS_GROUP: Ctrl+C in the console of this instance does not end it.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x200);
    command.spawn()
}
