//! What a session reports to its owner; the screen and the session both use it.

/// Reported from the PTY thread through the callback given to `Session::start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// The screen changed.
    Output,
    /// The shell ended or the PTY closed.
    Exited,
}
