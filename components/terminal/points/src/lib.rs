//! The point the Terminal hosts: variables another part gives the shells.

use std::rc::Rc;

use contract::{Point, PointId, WindowParts};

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
