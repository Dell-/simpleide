use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, Stdio};

/// The per-user install folder; `None` where updates are off.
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

/// Put `new` in place of `installed`. The rename is the one atomic step; a running process keeps the old file.
pub fn replace_program(new: &Path, installed: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        std::fs::rename(new, installed)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (new, installed);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Makes `to` another name of `from`'s file, atomically (a temporary link, then a rename over `to`).
pub fn link_over(from: &Path, to: &Path) -> io::Result<()> {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let temporary = to.with_file_name(format!(".{name}.link-{}", process::id()));
    let _ = std::fs::remove_file(&temporary);
    std::fs::hard_link(from, &temporary)?;
    let renamed = std::fs::rename(&temporary, to);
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
    let mut command = Command::new(exe);
    command.args(args).stdin(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn()
}
