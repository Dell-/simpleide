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
