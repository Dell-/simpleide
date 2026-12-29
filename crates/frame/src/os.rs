//! Starting another instance of the app; the window's icon.

use std::io;
use std::path::Path;

use workbench::shortcuts::System;

/// The keys of the window itself are the app's there; elsewhere the system has them.
pub const MACOS: bool = cfg!(target_os = "macos");

/// Whose default keys are bound.
pub const SYSTEM: System = if MACOS {
    System::Macos
} else if cfg!(target_os = "windows") {
    System::Windows
} else {
    System::Linux
};

/// `own_exe` (captured at start: after an update the system names the running file differently) with the
/// folder; a thread collects its exit so it never stays a zombie.
pub fn start_instance(own_exe: &Path, folder: &Path) -> io::Result<()> {
    let mut child = update::start_detached(own_exe, &[folder.into()])?;
    std::thread::spawn(move || drop(child.wait()));
    Ok(())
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
