//! What a session reports to its owner; the screen and the session both use it.

/// Reported from the PTY thread through the callback given to `Session::start`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// The screen changed.
    Output,
    /// A program named the terminal's window; empty when it took the name back.
    Title(String),
    /// The shell ended or the PTY closed.
    Exited,
}
