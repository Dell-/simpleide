//! The tools an agent (Claude Code, Codex, ...) uses the program with. The window runs a `Server` on the
//! loopback interface; the agent starts `simple-ide mcp`, whose `bridge` finds the server of the agent's folder and passes
//! the lines of the Model Context Protocol on. What the tools do is the caller's.

mod bridge;
mod protocol;
mod server;
mod several;
pub mod switch;

/// The folder in the program's own one where the windows announce their servers.
pub const FOLDER: &str = "agents";

pub use bridge::bridge;
pub use local_link::os::variable_of_terminal;
pub use protocol::Tool;
pub use server::{Call, Choice, ClientId, Event, Server};

/// `path` as one word of a command for a POSIX shell.
pub fn quoted(path: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._+@:-".contains(c);
    if !path.is_empty() && path.chars().all(plain) { path.into() } else { format!("'{}'", path.replace('\'', "'\\''")) }
}
