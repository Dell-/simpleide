//! The WebSocket server. One thread accepts, one per connection reads and answers, and one sends what the editor shows
//! to all of them, so that a newer state never arrives before an older one. All of them sleep while nothing happens.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use local_link::same;
use serde_json::Value;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::http::{HeaderValue, StatusCode};
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

use crate::{Change, ChatRequest, HANDED, Input, Shown, os};
use crate::message::{self, Asked, Diff};

const TOKEN_HEADER: &str = "x-claude-code-ide-authorization";
const SUBPROTOCOL_HEADER: &str = "sec-websocket-protocol";
/// The subprotocol an MCP client asks for; it refuses a server that does not name it back.
const SUBPROTOCOL: &str = "mcp";
/// How long a connection may take to present its token, from its first byte to its last, and to take a message.
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);
/// Claude Code says that it is connected before it listens to notifications (seen in 2.1.355) and names no later
/// moment, so a new client gets the state again after each of these times.
const REPEATS: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(2)];
/// More connections than this at once are refused.
const MOST_CLIENTS: usize = 32;
/// A proposed change brings the whole file: 1.5 MB were seen in one message.
const LONGEST_MESSAGE: usize = 32 << 20;

/// Hears what a chat asks of the window.
pub(crate) type OnRequest = Arc<dyn Fn(ChatRequest) + Send + Sync>;

pub(crate) enum Event {
    Joined(usize, Socket),
    /// With the processes the chat runs under, its own first.
    Ready(usize, Vec<u32>),
    Left(usize),
    Show(Option<Shown>),
    Prompted(usize),
    /// A message for the chat of the first of these shells that has one, else for the chat used last.
    Mention(String, Vec<u32>),
    /// A late answer to one client.
    Answer(usize, String),
    /// The request of this client is answered with this text.
    Accepted(usize, Value, Arc<str>),
    Stop,
}

/// Answers one `openDiff`. Dropped without an answer, it leaves the question in the terminal. Never blocks.
pub struct Reply {
    chat: usize,
    id: Value,
    events: Sender<Event>,
    answered: bool,
}

impl Reply {
    /// The user accepted the change with this text, which Claude Code then writes into the file.
    pub fn accept(mut self, text: Arc<str>) {
        self.answered = true;
        // The message is made on the sending thread: the text can be large.
        let _ = self.events.send(Event::Accepted(self.chat, self.id.clone(), text));
    }

    pub fn reject(self) {
        let answer = message::rejected(&self.id);
        self.send(answer);
    }

    fn send(mut self, answer: String) {
        self.answered = true;
        let _ = self.events.send(Event::Answer(self.chat, answer));
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if !self.answered {
            let _ = self.events.send(Event::Answer(self.chat, message::not_answered(&self.id)));
        }
    }
}

pub(crate) struct Server {
    pub(crate) address: SocketAddr,
    events: Sender<Event>,
    stopped: Arc<AtomicBool>,
    /// The clients that take notifications.
    ready: Arc<AtomicUsize>,
    /// A second descriptor of the accepting thread's listener, to hand over.
    listener: TcpListener,
    token: String,
    /// The ends that stay here of the streams to the links that got the port; the accepting thread closes them as it
    /// ends, which tells those links that this one accepts no more.
    given: Arc<Mutex<Vec<os::Stream>>>,
    /// The stream from the link before, while this one waits for that to end.
    before: Option<os::Stream>,
}

/// What a link whose port came from another does before it accepts.
pub(crate) struct After {
    pub(crate) before: os::Stream,
    pub(crate) announce: Box<dyn FnOnce() + Send>,
}

impl Server {
    pub(crate) fn start(
        listener: TcpListener,
        token: String,
        on_request: OnRequest,
        after: Option<After>,
    ) -> io::Result<Self> {
        let address = listener.local_addr()?;
        let (events, received) = channel();
        let stopped = Arc::new(AtomicBool::new(false));
        let ready = Arc::new(AtomicUsize::new(0));
        thread::Builder::new().name("ide-send".into()).spawn({
            let (ready, on_request) = (ready.clone(), on_request.clone());
            move || send_all(&received, &ready, &on_request)
        })?;
        let (stop, sender) = (stopped.clone(), events.clone());
        let given = Arc::new(Mutex::new(Vec::new()));
        let kept = listener.try_clone()?;
        let before = after.as_ref().map(|after| after.before.try_clone()).transpose()?;
        let (ends, secret) = (given.clone(), token.clone());
        thread::Builder::new().name("ide-accept".into()).spawn(move || {
            if let Some(After { before, announce }) = after {
                before.wait_for_end();
                if !stop.load(Ordering::SeqCst) {
                    announce();
                }
            }
            // A stop during the wait made no connection that would end the loop.
            if !stop.load(Ordering::SeqCst) {
                accept(&listener, &secret, &sender, &on_request, &stop);
            }
            ends.lock().unwrap_or_else(PoisonError::into_inner).clear();
        })?;
        Ok(Self { address, events, stopped, ready, listener: kept, token, given, before })
    }

    pub(crate) fn hand(&self, folder: &Path) -> io::Result<Option<Input>> {
        let message = [&[HANDED], self.token.as_bytes(), &[0], folder.as_os_str().as_encoded_bytes()].concat();
        let Some((stays, input)) = os::hand(&self.listener, &message)? else { return Ok(None) };
        self.given.lock().unwrap_or_else(PoisonError::into_inner).push(stays);
        Ok(Some(input))
    }

    pub(crate) fn show(&self, shown: Option<Shown>) {
        let _ = self.events.send(Event::Show(shown));
    }

    pub(crate) fn mention(&self, message: String, shells: Vec<u32>) {
        let _ = self.events.send(Event::Mention(message, shells));
    }

    pub(crate) fn has_chat(&self) -> bool {
        self.ready.load(Ordering::Relaxed) > 0
    }

    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = self.events.send(Event::Stop);
        if let Some(before) = &self.before {
            before.stop_waiting();
        }
        // Wakes the accepting thread.
        local_link::wake(self.address);
    }
}

fn accept(listener: &TcpListener, token: &str, events: &Sender<Event>, on_request: &OnRequest, stopped: &Arc<AtomicBool>) {
    let clients = Arc::new(AtomicUsize::new(0));
    for (id, stream) in listener.incoming().enumerate() {
        if stopped.load(Ordering::SeqCst) {
            return;
        }
        let stream = match stream {
            Ok(stream) => stream,
            Err(error) => {
                log::warn!("a connection to the IDE link failed: {error}");
                // Out of descriptors, for one: the next try would fail at once.
                thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        if clients.load(Ordering::SeqCst) >= MOST_CLIENTS {
            continue;
        }
        clients.fetch_add(1, Ordering::SeqCst);
        let (token, events, on_request) = (token.to_string(), events.clone(), on_request.clone());
        let (count, stopped) = (clients.clone(), stopped.clone());
        let serving = thread::Builder::new().name("ide-client".into()).spawn(move || {
            if let Err(error) = serve(id, stream, &token, &events, &on_request, &stopped) {
                log::debug!("a connection of the IDE link ended: {error}");
            }
            let _ = events.send(Event::Left(id));
            on_request(ChatRequest::CloseAll { chat: id });
            count.fetch_sub(1, Ordering::SeqCst);
        });
        if serving.is_err() {
            clients.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

pub(crate) fn serve(
    id: usize,
    stream: TcpStream,
    token: &str,
    events: &Sender<Event>,
    on_request: &OnRequest,
    stopped: &AtomicBool,
) -> Result<(), Box<dyn std::error::Error>> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let socket = Socket::new(stream)?;
    let config =
        WebSocketConfig::default().max_message_size(Some(LONGEST_MESSAGE)).max_frame_size(Some(LONGEST_MESSAGE));
    let check = |request: &Request, response| admit(request, response, token);
    let handshake = Socket { deadline: Some(Instant::now() + PATIENCE), ..socket.clone() };
    let mut client = tungstenite::accept_hdr_with_config(handshake, check, Some(config)).map_err(|e| e.to_string())?;
    client.get_mut().deadline = None;
    socket.reader.set_read_timeout(None)?;
    events.send(Event::Joined(id, socket))?;
    // A stop before this line may have been too early to close this connection; one after it finds the event above.
    if stopped.load(Ordering::SeqCst) {
        return Ok(());
    }
    loop {
        match client.read()? {
            Message::Text(text) => match message::read(&text) {
                Asked::Answer(answer) => client.send(Message::text(answer))?,
                Asked::Diff { id: request, diff: Diff { tab, path, text } } => {
                    let reply = Reply { chat: id, id: request, events: events.clone(), answered: false };
                    on_request(ChatRequest::Show(Change { chat: id, tab, path, text, reply }));
                }
                Asked::UnknownDiff(answer) => {
                    client.send(Message::text(answer))?;
                    on_request(ChatRequest::NotShown);
                }
                Asked::Close(answer, tab) => {
                    client.send(Message::text(answer))?;
                    on_request(ChatRequest::Close { chat: id, tab });
                }
                Asked::Prompted(answer) => {
                    client.send(Message::text(answer))?;
                    events.send(Event::Prompted(id))?;
                    on_request(ChatRequest::CloseAll { chat: id });
                }
                Asked::Ready(process) => {
                    let line = process.map(local_link::os::with_ancestors).unwrap_or_default();
                    events.send(Event::Ready(id, line))?;
                }
                Asked::Nothing => {}
            },
            Message::Close(_) => return Ok(()),
            _ => {}
        }
    }
}

#[allow(clippy::result_large_err, reason = "the type of tungstenite's callback")]
fn admit(request: &Request, mut response: Response, token: &str) -> Result<Response, ErrorResponse> {
    let given = request.headers().get(TOKEN_HEADER).map(HeaderValue::as_bytes);
    if !given.is_some_and(|given| same(given, token.as_bytes())) {
        let mut refused = ErrorResponse::new(None);
        *refused.status_mut() = StatusCode::UNAUTHORIZED;
        return Err(refused);
    }
    let asked = request.headers().get(SUBPROTOCOL_HEADER).and_then(|value| value.to_str().ok());
    if asked.is_some_and(|asked| asked.split(',').any(|one| one.trim() == SUBPROTOCOL)) {
        response.headers_mut().insert(SUBPROTOCOL_HEADER, HeaderValue::from_static(SUBPROTOCOL));
    }
    Ok(response)
}

struct Client {
    socket: Socket,
    writer: WebSocket<Socket>,
    ready: bool,
    /// Its process and those it was started from.
    line: Vec<u32>,
    /// Greater in the client that connected or sent a prompt later.
    used: u64,
    /// When the state is sent again, the next one last.
    repeats: Vec<Instant>,
}

/// What the editor shows, and the message that says so, made when the first client takes it.
struct State {
    shown: Option<Shown>,
    message: OnceCell<String>,
}

impl State {
    fn message(&self) -> &str {
        self.message.get_or_init(|| message::selection_changed(self.shown.as_ref()))
    }
}

/// Sends the latest state to every client that is ready, and to one that becomes ready.
fn send_all(events: &Receiver<Event>, ready: &AtomicUsize, on_request: &OnRequest) {
    let mut clients: HashMap<usize, Client> = HashMap::new();
    let mut uses = 0;
    let mut state: Option<State> = None;
    loop {
        let next = clients.values().filter_map(|client| client.repeats.last()).min();
        let event = match next {
            Some(next) => events.recv_timeout(next.saturating_duration_since(Instant::now())),
            None => events.recv().map_err(RecvTimeoutError::from),
        };
        match event {
            Ok(Event::Joined(id, socket)) => {
                let writer = WebSocket::from_raw_socket(socket.clone(), Role::Server, None);
                clients.insert(id, Client { socket, writer, ready: false, line: Vec::new(), used: 0, repeats: Vec::new() });
            }
            Ok(Event::Left(id)) => {
                clients.remove(&id);
            }
            Ok(Event::Ready(id, line)) => {
                let Some(client) = clients.get_mut(&id) else { continue };
                client.ready = true;
                if !line.is_empty() {
                    client.line = line;
                }
                uses += 1;
                client.used = uses;
                client.repeats = REPEATS.iter().rev().map(|after| Instant::now() + *after).collect();
                if let Some(state) = &state {
                    client.send(state.message());
                }
            }
            Ok(Event::Show(shown)) => {
                let new = state.insert(State { shown, message: OnceCell::new() });
                clients.values_mut().filter(|client| client.ready).for_each(|client| client.send(new.message()));
            }
            Err(RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                for client in clients.values_mut() {
                    if client.repeats.pop_if(|due| *due <= now).is_some()
                        && let Some(state) = &state
                    {
                        client.send(state.message());
                    }
                }
            }
            Ok(Event::Prompted(id)) => {
                uses += 1;
                clients.entry(id).and_modify(|client| client.used = uses);
            }
            Ok(Event::Mention(message, shells)) => {
                let runs_in = |client: &Client, shell: &u32| client.ready && client.line.contains(shell);
                let shell = shells.into_iter().find(|shell| clients.values().any(|client| runs_in(client, shell)));
                let wanted = clients.values_mut().filter(|client| client.ready);
                let wanted = wanted.filter(|client| shell.is_none_or(|shell| client.line.contains(&shell)));
                if let Some(client) = wanted.max_by_key(|client| client.used) {
                    client.send(&message);
                    if let Some(shell) = shell {
                        on_request(ChatRequest::Mentioned { shell });
                    }
                }
            }
            Ok(Event::Answer(id, message)) => {
                if let Some(client) = clients.get_mut(&id) {
                    client.send(&message);
                }
            }
            Ok(Event::Accepted(id, request, text)) => {
                if let Some(client) = clients.get_mut(&id) {
                    client.send(&message::accepted(&request, &text));
                }
            }
            Ok(Event::Stop) | Err(RecvTimeoutError::Disconnected) => break,
        }
        ready.store(clients.values().filter(|client| client.ready).count(), Ordering::Relaxed);
    }
    for client in clients.values() {
        client.socket.close();
    }
}

impl Client {
    /// A client that does not take the message is dropped: its reader ends and reports it as left.
    fn send(&mut self, message: &str) {
        if self.writer.send(Message::text(message)).is_err() {
            self.socket.close();
        }
    }
}

/// One connection for two threads: a write is passed on whole, so the frames of both never mix.
#[derive(Clone)]
pub(crate) struct Socket {
    reader: Arc<TcpStream>,
    writer: Arc<Mutex<TcpStream>>,
    /// When reading ends, however slowly the bytes come; none for a connection that is let in.
    deadline: Option<Instant>,
}

impl Socket {
    fn new(stream: TcpStream) -> io::Result<Self> {
        let writer = stream.try_clone()?;
        Ok(Self { reader: Arc::new(stream), writer: Arc::new(Mutex::new(writer)), deadline: None })
    }

    fn close(&self) {
        let _ = self.reader.shutdown(Shutdown::Both);
    }
}

impl Read for Socket {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if let Some(deadline) = self.deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.reader.set_read_timeout(Some(left))?;
        }
        (&*self.reader).read(buffer)
    }
}

impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.writer.lock().unwrap_or_else(PoisonError::into_inner).write_all(bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
