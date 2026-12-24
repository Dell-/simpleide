//! The test seam of `save`: in unit tests a slot the test fills with a function called just BEFORE each step of a save;
//! an `Err` it returns is the failure of that step. A step that has a hook slot filled and is not reached is a bug of
//! the save. Outside unit tests `before` does nothing.

use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// The question whether the target may be written: an `Err` is the system's refusal.
    Access,
    /// Writing the bytes into the temporary file.
    Write,
    /// Syncing the temporary file.
    SyncFile,
    /// The stamp check of the target just before the rename, and before each further try of a replace that another
    /// program's hold on the file refused (the hook may change the target, or let it go, here).
    Recheck,
    /// The rename of the temporary file over the target (the temporary file is written and synced).
    Rename,
    /// Syncing the folder after the rename.
    SyncFolder,
    /// Each `chown` call of `os::copy_attributes` (called from there, not from `save`): an `Err` is that call failing.
    Chown,
}

#[cfg(test)]
type Hook = Box<dyn FnMut(Step) -> io::Result<()>>;

#[cfg(test)]
thread_local! {
    static SLOT: std::cell::RefCell<Option<Hook>> = const { std::cell::RefCell::new(None) };
}

/// Sets (or clears) the hook of the calling thread.
#[cfg(test)]
pub(crate) fn set(hook: Option<Hook>) {
    SLOT.with(|slot| *slot.borrow_mut() = hook);
}

/// Called by `save` before each step.
#[cfg(test)]
pub(crate) fn before(step: Step) -> io::Result<()> {
    SLOT.with(|slot| slot.borrow_mut().as_mut().map_or(Ok(()), |hook| hook(step)))
}

#[cfg(not(test))]
pub(crate) fn before(_step: Step) -> io::Result<()> {
    Ok(())
}
