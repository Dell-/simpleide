//! A session's state and the one seam that holds it.

use std::time::SystemTime;

/// Why a session waits; kept as data, never shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitingFor {
    /// `waitingFor` is `dialog open`.
    DialogOpen,
    /// `waitingFor` is `permission prompt`.
    PermissionPrompt,
    /// Any other text of `waitingFor`.
    Other(String),
    /// `status` is `waiting` and `waitingFor` is missing.
    Missing,
}

/// What a session is doing. A missing or unknown `status` text is `Idle`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Working,
    Waiting(WaitingFor),
    Idle,
}

/// One producer's report of a session's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub session: String,
    pub pid: u32,
    pub status: Status,
    pub at: SystemTime,
}

/// Each session's state with its last change (the readers' only seam).
#[derive(Debug, Clone, Default)]
pub struct States {}
