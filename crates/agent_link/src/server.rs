//! The window's side. One thread accepts and one per connection reads; an answer is written by the thread that has it.
//! All of them sleep while nothing happens. A connection starts with a line that holds the key of the server's file, so a
//! web page, whose first line is an HTTP request, is never let in.

use std::io::{self, BufRead as _, BufReader, Read, Write as _};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use local_link::entry::{Entry, Keys};
use serde_json::Value;

use crate::protocol::{self, Asked, Tool};

/// More connections than this at once are refused.
const MOST_CLIENTS: usize = 32;
/// More calls than this without an answer are refused.
const MOST_CALLS: usize = 32;
const LONGEST_LINE: u64 = 1 << 20;

/// One connection of an agent; never used twice by a server.
pub type ClientId = usize;

/// What the window hears, on the connection's thread: it must not block.
pub enum Event {
    /// An agent connected and told its name.
    Joined(ClientId, String),
    Call(Call),
    /// Several windows hold the agent's folder and it wants to use one: the user is asked in each. Heard
    /// again when nobody chose for a while: the new question takes the place of the old one.
    Choose(Choice),
    /// An agent that joined, or that the user was asked about, is gone.
    Left(ClientId),
}

/// The question whether an agent uses this window. Without `take` nothing happens.
pub struct Choice {
    pub client: ClientId,
    pub name: String,
    connection: Weak<Connection>,
    on_event: OnEvent,
}

impl Choice {
    /// The user chose this window; `Joined` follows. May write to the network: not on the UI thread.
    pub fn take(self) {
        if let Some(connection) = self.connection.upgrade() {
            // Joined first: the calls that waited for the choice come as soon as the bridge hears of it.
            connection.join(self.client, &self.on_event);
            let mut line = protocol::notice(protocol::CHOSEN);
            line.pop();
            connection.send(&String::from_utf8_lossy(&line));
        }
    }
}

/// An agent waits for the answer. Dropped without one, the agent is told that the window did not answer.
pub struct Call {
    pub client: ClientId,
    pub tool: String,
    pub arguments: Value,
    id: Value,
    connection: Weak<Connection>,
    answered: bool,
}

impl Call {
    /// The text for the agent, or what went wrong. May write to the network: not on the UI thread.
    pub fn answer(mut self, outcome: &Result<String, String>) {
        self.reply(outcome);
    }

    fn reply(&mut self, outcome: &Result<String, String>) {
        self.answered = true;
        if let Some(connection) = self.connection.upgrade() {
            connection.waiting.fetch_sub(1, Ordering::SeqCst);
            connection.send(&protocol::called(&self.id, outcome));
        }
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        if !self.answered {
            self.reply(&Err("The window did not answer.".into()));
        }
    }
}

struct Connection {
    stream: TcpStream,
    writing: Mutex<()>,
    waiting: AtomicUsize,
    /// What the agent calls itself; empty before it said so.
    name: Mutex<String>,
    /// Another window may be the one: the user has not chosen.
    undecided: AtomicBool,
    joined: AtomicBool,
    asked: AtomicBool,
}

impl Connection {
    /// A connection that does not take a line is ended.
    fn send(&self, line: &str) {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        if (&self.stream).write_all(format!("{line}\n").as_bytes()).is_err() {
            self.close();
        }
    }

    fn close(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }

    fn name(&self) -> MutexGuard<'_, String> {
        self.name.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn join(&self, id: ClientId, on_event: &OnEvent) {
        self.undecided.store(false, Ordering::SeqCst);
        let name = self.name().clone();
        if !name.is_empty() && !self.joined.swap(true, Ordering::SeqCst) {
            on_event(Event::Joined(id, name));
        }
    }
}

type OnEvent = Arc<dyn Fn(Event) + Send + Sync>;

struct Shared {
    keys: Keys,
    tools: Vec<Tool>,
    on_event: OnEvent,
    /// The open connections; none are added once it is `None`.
    clients: Mutex<Option<Vec<(ClientId, TcpStream)>>>,
    stopped: AtomicBool,
}

/// The server of one open folder. Dropping it ends the connections and removes its file.
pub struct Server {
    address: SocketAddr,
    shared: Arc<Shared>,
    entry: Option<Entry>,
}

impl Server {
    /// Listens on a free loopback port and announces it in `dir`. Blocking (files).
    pub fn start(
        dir: &Path,
        folder: &Path,
        tools: Vec<Tool>,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let keys = Keys::new()?;
        let shared = Arc::new(Shared {
            keys: keys.clone(),
            tools,
            on_event: Arc::new(on_event),
            clients: Mutex::new(Some(Vec::new())),
            stopped: AtomicBool::new(false),
        });
        let entry = Entry::write(dir, address.port(), folder, &keys)?;
        let accepting = shared.clone();
        thread::Builder::new().name("agent-accept".into()).spawn(move || accept(&listener, &accepting))?;
        Ok(Self { address, shared, entry: Some(entry) })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // First, so that no agent finds a server that is ending.
        self.entry.take();
        self.shared.stopped.store(true, Ordering::SeqCst);
        for (_, stream) in self.shared.clients().take().into_iter().flatten() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        // Wakes the accepting thread.
        local_link::wake(self.address);
    }
}

impl Shared {
    fn clients(&self) -> MutexGuard<'_, Option<Vec<(ClientId, TcpStream)>>> {
        self.clients.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for (id, stream) in listener.incoming().enumerate() {
        if shared.stopped.load(Ordering::SeqCst) {
            return;
        }
        let kept = stream.and_then(|stream| Ok((stream.try_clone()?, stream)));
        let (kept, stream) = match kept {
            Ok(both) => both,
            Err(error) => {
                log::warn!("a connection of an agent failed: {error}");
                // Out of descriptors, for one: the next try would fail at once.
                thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        match &mut *shared.clients() {
            Some(clients) if clients.len() < MOST_CLIENTS => clients.push((id, kept)),
            Some(_) => continue,
            None => return,
        }
        let serving = shared.clone();
        let started = thread::Builder::new().name("agent-client".into()).spawn(move || {
            let mut known = None;
            if let Err(error) = serve(id, stream, &serving, &mut known) {
                log::debug!("a connection of an agent ended: {error}");
            }
            serving.forget(id);
            let known = known.is_some_and(|known: Arc<Connection>| {
                known.joined.load(Ordering::SeqCst) || known.asked.load(Ordering::SeqCst)
            });
            if known {
                (serving.on_event)(Event::Left(id));
            }
        });
        if started.is_err() {
            shared.forget(id);
        }
    }
}

impl Shared {
    fn forget(&self, id: ClientId) {
        if let Some(clients) = &mut *self.clients() {
            clients.retain(|(client, _)| *client != id);
        }
    }
}

fn serve(id: ClientId, stream: TcpStream, shared: &Shared, known: &mut Option<Arc<Connection>>) -> io::Result<()> {
    local_link::entry::admit(&stream, &shared.keys)?;
    let mut lines = BufReader::new(stream.try_clone()?);
    let connection = Arc::new(Connection {
        stream,
        writing: Mutex::new(()),
        waiting: AtomicUsize::new(0),
        name: Mutex::default(),
        undecided: AtomicBool::new(false),
        joined: AtomicBool::new(false),
        asked: AtomicBool::new(false),
    });
    *known = Some(connection.clone());
    let mut line = Vec::new();
    loop {
        line.clear();
        lines.by_ref().take(LONGEST_LINE).read_until(b'\n', &mut line)?;
        if line.last() != Some(&b'\n') {
            return if line.len() as u64 == LONGEST_LINE { Err(io::Error::other("a line too long")) } else { Ok(()) };
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        match protocol::read(&line, &shared.tools) {
            Asked::Answer(answer) => connection.send(&answer),
            Asked::Hello { name, answer } => {
                *connection.name() = if name.is_empty() { "an agent".into() } else { name };
                if !connection.undecided.load(Ordering::SeqCst) {
                    connection.join(id, &shared.on_event);
                }
                connection.send(&answer);
            }
            Asked::Call { id: call, tool, arguments } => {
                let joined = connection.joined.load(Ordering::SeqCst);
                if !joined || connection.waiting.load(Ordering::SeqCst) >= MOST_CALLS {
                    let why = if joined { "Too many calls wait for an answer." } else { "Send initialize first." };
                    connection.send(&protocol::called(&call, &Err(why.into())));
                    continue;
                }
                connection.waiting.fetch_add(1, Ordering::SeqCst);
                let connection = Arc::downgrade(&connection);
                let call = Call { client: id, tool, arguments, id: call, connection, answered: false };
                (shared.on_event)(Event::Call(call));
            }
            Asked::Several => connection.undecided.store(true, Ordering::SeqCst),
            Asked::Ask => {
                if connection.undecided.load(Ordering::SeqCst) {
                    connection.asked.store(true, Ordering::SeqCst);
                    let (name, on_event) = (connection.name().clone(), shared.on_event.clone());
                    let choice = Choice { client: id, name, connection: Arc::downgrade(&connection), on_event };
                    (shared.on_event)(Event::Choose(choice));
                }
            }
            Asked::Settled => connection.join(id, &shared.on_event),
            Asked::Nothing => {}
        }
    }
}
