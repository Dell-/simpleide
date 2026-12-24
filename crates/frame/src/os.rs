//! Starting another instance of the app.

use std::io;
use std::path::Path;

/// `own_exe` (captured at start: after an update the system names the running file differently) with the
/// folder; a thread collects its exit so it never stays a zombie.
pub fn start_instance(own_exe: &Path, folder: &Path) -> io::Result<()> {
    let mut child = update::start_detached(own_exe, &[folder.into()])?;
    std::thread::spawn(move || drop(child.wait()));
    Ok(())
}
