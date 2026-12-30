//! The points the Terminal hosts: variables another part gives the shells, and the program that runs them.

use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use contract::{LaunchFacts, Point, PointId, WindowParts};

/// The variables of a shell that starts now, by name. Called on the UI thread for each shell, also after Restart
/// Terminal: it must not block.
pub type Variables = Rc<dyn Fn() -> Vec<(&'static str, String)>>;

/// Who gives the window's shells variables. Every program the user runs there can read them: no secret goes here. An
/// empty value hides one that the program itself was started with.
pub struct ShellVariables;

impl Point for ShellVariables {
    const ID: PointId = PointId { host: "terminal", name: "shell-variables" };
    /// Makes the window's `Variables`, once, before its first shell. One that holds the `WindowParts` itself keeps the
    /// window's parts alive for ever.
    type Contribution = fn(&WindowParts) -> Variables;
}

/// A program beside the window that runs its shells and outlives it. The window uses the first contribution.
/// The contributor is trusted with the window's environment and with everything typed and shown in its terminals.
pub struct ShellHost;

impl Point for ShellHost {
    const ID: PointId = PointId { host: "terminal", name: "shell-host" };
    type Contribution = HostProgram;
}

#[derive(Clone, Copy)]
pub struct HostProgram {
    /// Whose `keeps` row says which hosts a build can take over.
    pub component: &'static str,
    /// What the Terminal starts as the program; off the UI thread.
    pub command: fn(HostStart<'_>) -> io::Result<HostCommand>,
}

/// The Terminal starts `program --runtime <runtime>`, detached from the window, and the program listens there.
pub struct HostCommand {
    pub program: PathBuf,
    /// Added to the program's inherited environment.
    pub env: Vec<(String, String)>,
}

pub struct HostStart<'a> {
    pub launch: &'a dyn LaunchFacts,
    pub runtime: &'a Path,
    /// The variables the window wants its program to get.
    pub env: &'a [(String, String)],
}
