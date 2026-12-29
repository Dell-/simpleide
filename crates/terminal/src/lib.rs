//! Terminal sessions: a shell in a pseudo terminal, its screen as our own frame type, key and paste encoding.
//! No `alacritty_terminal` type appears in the public interface (AR-3).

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
pub use link::{HostLink, LinkError, OPEN_LIMIT, StartFault};
pub use names::TerminalNames;
pub use opener::{Gone, Opener, Ticket};
pub use os::{MACOS, default_shell, shell_path};
pub use screen::{BackgroundRun, Cursor, CursorShape, Frame, Palette, Rgb, Scroll, Span, Style, TextRun};
pub use session::{ForegroundProbe, Session, SessionConfig, StartError, TextReader};
pub use title::session_name;
pub use values::{Foreground, Running, ShellPath, Size};
