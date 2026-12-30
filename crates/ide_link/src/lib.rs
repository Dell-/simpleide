//! The link with Claude Code's `/ide` command: a WebSocket server on the loopback interface that Claude Code
//! finds through a lock file, and which tells it the file and the selection shown in the editor.

mod lock;
mod message;
mod os;
mod server;

use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use lock::Lock;
pub use local_link::os::HOME_VARIABLE;
pub use os::{Held, Input};
pub use server::Reply;
use server::{After, Server};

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

/// The first byte of what `Link::hand` sends, before the token, a zero byte and the link's folder.
const HANDED: u8 = 1;

/// A loopback port for a link that starts later. Who connects before that waits; the port goes with this value.
pub struct Reserved {
    listener: TcpListener,
    port: u16,
    /// The token of the link the port comes from, and the stream that ends when that link does.
    from: Option<(String, os::Stream)>,
    /// The folder of that link, as its bytes.
    folder: Vec<u8>,
}

impl Reserved {
    /// Touches no file and waits for nothing.
    pub fn new() -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        Ok(Self { listener, port, from: None, folder: Vec::new() })
    }

    /// The port that `Link::hand` gave, from what came as `input`; an error when it does not read. Waits for nothing.
    /// Whatever the outcome, the port is taken as long as the first value lives.
    pub fn handed(input: Input) -> (Held, io::Result<Self>) {
        let (held, came) = os::receive(input);
        let reserved = came.and_then(|(listener, message, stream)| {
            let unread = || io::Error::new(io::ErrorKind::InvalidData, "not what a link hands over");
            let mut parts = match message.split_first() {
                Some((&HANDED, rest)) => rest.splitn(2, |byte| *byte == 0),
                _ => return Err(unread()),
            };
            let token = parts.next().filter(|token| !token.is_empty());
            let token = token.and_then(|token| std::str::from_utf8(token).ok());
            let folder = parts.next().unwrap_or_default().to_vec();
            let token = token.ok_or_else(unread)?.to_string();
            let port = listener.local_addr()?.port();
            Ok(Self { listener, port, from: Some((token, stream)), folder })
        });
        (held, reserved)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Whether the port comes from a link of `folder`.
    pub fn is_for(&self, folder: &Path) -> bool {
        self.folder == folder.as_os_str().as_encoded_bytes()
    }
}

/// A running link for one open folder. Dropping it closes the connections and removes the lock file.
pub struct Link {
    server: Server,
    folder: PathBuf,
    announced: Arc<Mutex<Announced>>,
}

/// The lock file of a link. One that waits for the link before writes it from another thread, and not after the drop.
#[derive(Default)]
struct Announced {
    lock: Option<Lock>,
    dropped: bool,
}

impl Link {
    /// Listens on the reserved port and announces it in `<claude_dir>/ide`; on a port that came from another link,
    /// both once that link has ended. Blocking (files). `on_request` is called on other threads, one per chat. It must
    /// not block.
    pub fn start(
        reserved: Reserved,
        claude_dir: &Path,
        folder: &Path,
        on_request: impl Fn(ChatRequest) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let Reserved { listener, port, from, .. } = reserved;
        let dir = claude_dir.join("ide");
        let announced = Arc::new(Mutex::new(Announced::default()));
        let (token, after) = match from {
            None => {
                let token = local_link::token()?;
                let lock = Lock::write(&dir, port, folder, &token)?;
                announced.lock().unwrap_or_else(PoisonError::into_inner).lock = Some(lock);
                (token, None)
            }
            Some((token, before)) => {
                let (announced, folder, written) = (announced.clone(), folder.to_path_buf(), token.clone());
                let announce = Box::new(move || {
                    let mut announced = announced.lock().unwrap_or_else(PoisonError::into_inner);
                    if announced.dropped {
                        return;
                    }
                    match Lock::write(&dir, port, &folder, &written) {
                        Ok(lock) => announced.lock = Some(lock),
                        // A chat that had the link before still finds the port.
                        Err(error) => log::warn!("Claude Code's /ide does not list this window: {error}"),
                    }
                });
                (token, Some(After { before, announce }))
            }
        };
        let server = Server::start(listener, token, Arc::new(on_request), after)?;
        Ok(Self { server, folder: folder.into(), announced })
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

    /// What a new program takes this link's port over by, as its standard input; `None` on a system that has no way.
    /// The new program's link serves once this one has ended.
    pub fn hand(&self) -> io::Result<Option<Input>> {
        self.server.hand(&self.folder)
    }

    /// Whether a chat is connected.
    pub fn has_chat(&self) -> bool {
        self.server.has_chat()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // First, so that a chat finds no link that is ending.
        {
            let mut announced = self.announced.lock().unwrap_or_else(PoisonError::into_inner);
            announced.dropped = true;
            announced.lock.take();
        }
        self.server.stop();
    }
}

#[cfg(test)]
mod server_tests;
