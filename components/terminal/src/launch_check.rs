//! Whether Terminal can run in this launch.

use contract::CannotRun;
use workbench::TERMINAL_CANNOT_RUN;

pub(crate) fn check(starts_shells: bool) -> Result<(), CannotRun> {
    if starts_shells {
        // Chosen here, before the first frame: on Windows it looks through the disk, and the answer is kept.
        terminal::default_shell();
        return Ok(());
    }
    let (reason, fix) = TERMINAL_CANNOT_RUN;
    Err(CannotRun { reason: reason.into(), fix: fix.into(), not_on_this_system: true, said_at_start: true })
}
