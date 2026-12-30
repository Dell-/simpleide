//! Terminal sessions: a shell in a pseudo terminal, its screen as our own frame type, key and paste encoding.
//! No `alacritty_terminal` type appears in the public interface (AR-3).

mod cut_line;
mod deadline;
mod escape;
mod event;
mod file_link;
pub mod host;
mod host_pty;
mod input;
mod kept;
mod link;
pub mod log;
pub mod lookup;
pub mod modes;
mod names;
mod opener;
mod os;
pub mod protocol;
mod replay;
mod screen;
mod session;
mod title;
mod values;

pub use event::SessionEvent;
pub use file_link::{FileName, Unanswered};
pub use input::{
    Key, Modifiers, MouseAction, MouseEncoding, MouseEvent, MouseTracking, PointerButton, encode_key, encode_mouse,
    encode_paste, encode_typed, mac_key,
};
pub use link::{HostLink, LinkError, LinkWatch, OPEN_LIMIT, StartFault};
pub use names::TerminalNames;
pub use opener::{Gone, Opener, Ticket};
pub use os::{MACOS, ShellCommand, default_shell, shell_command, starts_shells, windows_shell};
#[cfg(feature = "test-support")]
pub use os::{set_test_job_fails, set_test_library_rule_fails};
#[cfg(feature = "test-support")]
pub use os::test_transport;
pub use screen::{BackgroundRun, Cursor, CursorShape, Frame, Palette, Rgb, Scroll, Span, Style, TextRun};
pub use session::{ForegroundProbe, Session, SessionConfig, StartError, TextReader};
#[cfg(feature = "test-support")]
pub use session::set_test_shell_arguments;
pub use title::session_name;
pub use values::{Foreground, Running, Size};
