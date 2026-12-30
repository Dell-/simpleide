//! Plain values that a session, the host, the link and the protocol share; they name no other module.

/// Terminal size in cells, and the size of one cell in pixels (reported to programs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub lines: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

/// Why the file of the host's helper cannot be run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperProblem {
    Missing,
    NotAFile,
    NotExecutable,
}

/// Whether this window may have a terminal host, by the rights it runs with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowRights {
    Ordinary,
    /// Elevated, where the same user may also run programs without these rights: they must not command its shells.
    StartedAsAdministrator,
    /// Elevated, in an account whose every program is an administrator's.
    AlwaysAdministrator,
    CannotTell,
}

/// Why a host would not listen in a runtime folder that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderFault {
    Link,
    AnotherUsers,
    OpenToOthers,
    /// With the system's text of the error.
    Unreadable(String),
}

/// What runs in a terminal (the answer of `ForegroundProbe::running`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Running {
    Idle,
    Front(Option<String>),
    Background(Option<String>),
    Unknown,
}

/// Who holds the terminal: the shell itself, a program it started (with its name when the system reports one), or
/// not known (the shell ended, or this system cannot tell).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Foreground {
    Shell,
    Program(Option<String>),
    Unknown,
}
