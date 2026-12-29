//! The link with Claude Code's `/ide` command: a WebSocket server on the loopback interface that Claude Code
//! finds through a lock file, and which tells it the file and the selection shown in the editor.

mod lock;
mod message;
mod server;

use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lock::Lock;
pub use local_link::os::HOME_VARIABLE;
pub use server::Reply;
use server::Server;

/// What the user is told when Claude Code asks about a change without showing it: it takes the change to be shown here.
pub const DIFF_TITLE: &str = "Claude Code asks about a change it does not show";
pub const DIFF_DETAIL: &str = "To see changes in the terminal, run /config in Claude Code and set Diff tool to terminal.";

/// What a connected chat asks of the window. A chat has a number of its own while the link lives.
pub enum ChatRequest {
    /// Show this change and let the user answer.
    Show(Change),
    /// The question of this tab is over: it was answered, here or in the terminal.
    Close { chat: usize, tab: String },
    /// No question of the chat is open: it is gone, or it takes a new prompt.
    CloseAll { chat: usize },
    /// The chat asks about a change that it does not describe, so nobody sees it.
    NotShown,
    /// `Link::mention` went to a chat that runs in this shell.
    Mentioned { shell: u32 },
}

/// A change of a file that the chat waits to have answered.
pub struct Change {
    pub chat: usize,
    /// Names the change in `ChatRequest::Close`; not for the user's eyes.
    pub tab: String,
    /// Absolute.
    pub path: PathBuf,
    /// The whole text the file is to have.
    pub text: Arc<str>,
    pub reply: Reply,
}

/// A 0-based place in a text; `character` counts UTF-16 units, as the protocol does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub line: u32,
    pub character: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub start: Place,
    pub end: Place,
    /// None when it is too long to go into a chat; the place is told without it.
    pub text: Option<Arc<str>>,
}

/// What the editor shows: a file and what is selected in it, if anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub path: PathBuf,
    pub selection: Option<Selection>,
}

/// The variable that tells `claude` the port of the link it connects to at its start; empty, it counts as none.
pub const PORT_VARIABLE: &str = "CLAUDE_CODE_SSE_PORT";

/// A free loopback port for a link that starts later. Who connects before that waits; the port goes with this value.
pub struct Reserved {
    listener: TcpListener,
    port: u16,
}

impl Reserved {
    /// Touches no file and waits for nothing.
    pub fn new() -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        Ok(Self { listener, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

/// A running link for one open folder. Dropping it closes the connections and removes the lock file.
pub struct Link {
    server: Server,
    lock: Option<Lock>,
}

impl Link {
    /// Listens on the reserved port and announces it in `<claude_dir>/ide`. Blocking (files). `on_request`
    /// is called on other threads, one per chat. It must not block.
    pub fn start(
        reserved: Reserved,
        claude_dir: &Path,
        folder: &Path,
        on_request: impl Fn(ChatRequest) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let Reserved { listener, port } = reserved;
        let token = local_link::token()?;
        let lock = Lock::write(&claude_dir.join("ide"), port, folder, &token)?;
        let server = Server::start(listener, token, Arc::new(on_request))?;
        Ok(Self { server, lock: Some(lock) })
    }

    /// Tells every connected Claude Code, and each one that connects later, what the editor shows now. Never blocks: the
    /// message is made on the sending thread, and only while a chat is connected.
    pub fn show(&self, shown: Option<&Shown>) {
        self.server.show(shown.cloned());
    }

    /// Puts `@path` into the prompt of one chat: that of the first of `shells` (process numbers) in which one runs, else
    /// the one that connected or sent a prompt last. `lines` count from 0, both included. Never blocks; without a chat
    /// nothing happens.
    pub fn mention(&self, path: &Path, lines: Option<(u32, u32)>, shells: Vec<u32>) {
        self.server.mention(message::at_mentioned(path, lines), shells);
    }

    /// Whether a chat is connected.
    pub fn has_chat(&self) -> bool {
        self.server.has_chat()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // First, so that a chat finds no link that is ending.
        self.lock.take();
        self.server.stop();
    }
}

#[cfg(test)]
mod server_tests;
