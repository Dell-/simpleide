//! Starting another instance of the app; the window's icon.

use std::io;
use std::path::{Path, PathBuf};

/// `own_exe` (captured at start: after an update the system names the running file differently) with the
/// folder; a thread collects its exit so it never stays a zombie.
pub fn start_instance(own_exe: &Path, folder: &Path) -> io::Result<()> {
    let mut child = update::start_detached(own_exe, &[folder.into()])?;
    std::thread::spawn(move || drop(child.wait()));
    Ok(())
}

/// The file that `executable` leads to: macOS may name a link to the program, and the helpers lie beside the program.
/// `None` where that cannot be told.
#[cfg(unix)]
pub(crate) fn program_file(executable: &Path) -> Option<PathBuf> {
    executable.canonicalize().ok()
}

/// Windows has no such arm: `canonicalize` there answers in the `\\?\` form.
#[cfg(not(unix))]
pub(crate) fn program_file(executable: &Path) -> Option<PathBuf> {
    Some(executable.to_path_buf())
}

/// The picture an X11 window carries itself. Wayland takes it from the desktop entry, macOS from the app's bundle and
/// Windows from the program.
#[cfg(target_os = "linux")]
pub fn window_icon() -> Option<std::sync::Arc<image::RgbaImage>> {
    let picture = image::load_from_memory(include_bytes!("../icon/x11.png")).ok()?;
    Some(std::sync::Arc::new(picture.into_rgba8()))
}

#[cfg(not(target_os = "linux"))]
pub fn window_icon<T>() -> Option<T> {
    None
}
