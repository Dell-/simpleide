//! The host's connections: how many, how long the first frame may take, and what each then carries.

use std::io::{self, Read};
use std::net::Shutdown;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::registry::{Connection, Shared, send};
use crate::deadline::{SentUntil, Until};
use crate::os::{Listener, Stream, accept_until, peer, set_read_limit};
use crate::protocol::{Message, PROTOCOL, Role, read_message, read_message_up_to};

const MAX_CONNECTIONS: usize = 256;
/// How long a connection has, from its accept, to send its whole first frame.
const FIRST_FRAME_LIMIT: Duration = Duration::from_secs(2);
/// The longest first frame: a `Hello` of any protocol or a `Data`.
const FIRST_FRAME_SIZE: usize = 64;
/// The pause after a failed `accept`, so that a lasting failure does not spin.
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);

impl Shared {
    pub fn accept(self: &Arc<Self>, listener: &Listener, stopped: &Stream) {
        loop {
            let stream = match accept_until(listener, stopped) {
                Ok(Some(stream)) => stream,
                Ok(None) => return,
                Err(_) => {
                    std::thread::sleep(ACCEPT_PAUSE);
                    continue;
                }
            };
            let stream = Arc::new(stream);
            let accepted = Instant::now();
            let connection = self.next_connection.fetch_add(1, Ordering::Relaxed);
            let mut connections = self.connections.lock().unwrap();
            // Counted before a thread is made; a dropped stream is a closed connection.
            if connections.len() >= MAX_CONNECTIONS {
                continue;
            }
            connections.insert(connection, Connection { stream: stream.clone(), data: None });
            drop(connections);
            let shared = self.clone();
            std::thread::spawn(move || shared.serve(connection, stream, accepted + FIRST_FRAME_LIMIT));
        }
    }

    pub fn close_connections(&self) {
        for connection in self.connections.lock().unwrap().values() {
            // An error means the connection is closed already.
            let _ = connection.stream.shutdown(Shutdown::Both);
        }
    }

    fn serve(self: &Arc<Self>, connection: u64, stream: Arc<Stream>, deadline: Instant) {
        #[cfg(feature = "test-support")]
        crate::session::set_test_shell_arguments(self.shell_arguments.clone());
        if peer(&stream).ok().map(|(uid, _)| uid) == Some(self.uid) {
            let until = Until { stream: &stream, deadline };
            let first = read_message_up_to(&mut SentUntil(until), FIRST_FRAME_SIZE);
            if set_read_limit(&stream, None).is_ok() {
                match first {
                    Some(Message::Hello { protocol, role }) => self.control(connection, stream, protocol, role),
                    Some(Message::Data { session, owner }) => self.data(connection, stream, session, owner),
                    _ => {}
                }
            }
        }
        self.connections.lock().unwrap().remove(&connection);
    }

    fn control(self: &Arc<Self>, connection: u64, stream: Arc<Stream>, protocol: u32, role: Role) {
        let writer = Arc::new(Mutex::new(stream.clone()));
        let ours = protocol == PROTOCOL;
        // Before `HostHello`, so that whoever has read it finds the owner in place.
        let refused = ours && role == Role::Open && !self.open(connection, &writer);
        let hello = Message::HostHello { protocol: PROTOCOL, connection };
        if send(&writer, &hello).is_ok() && ours && !refused {
            let mut incoming: &Stream = &stream;
            while let Some(message) = read_message(&mut incoming) {
                let keep = match message {
                    Message::Spawn { .. } | Message::Resize { .. } | Message::End { .. } | Message::EndAll => {
                        self.command(connection, &writer, message)
                    }
                    Message::Take => self.take(connection, role, &stream, &writer),
                    Message::AskRunning { session, question } => {
                        let kind = self.running(session);
                        send(&writer, &Message::Running { session, question, kind }).is_ok()
                    }
                    Message::AskFolders { session, question } => {
                        let folders = self.folders(session);
                        send(&writer, &Message::Folders { session, question, folders }).is_ok()
                    }
                    Message::AskSessions => {
                        let sessions = self.sessions();
                        send(&writer, &Message::Sessions(sessions)).is_ok()
                    }
                    _ => false,
                };
                if !keep {
                    break;
                }
            }
        }
        self.lose(connection);
    }

    fn data(&self, connection: u64, stream: Arc<Stream>, session: u32, owner: u64) {
        let shut = Arc::new(AtomicBool::new(false));
        let Some(shell) = self.record_data(connection, session, owner, &shut) else {
            return;
        };
        if shell.attach(session, connection, &stream).is_ok() {
            match self.served(connection, session) {
                Some(status) => {
                    shell.wait_drained();
                    shell.detach(connection);
                    self.report_kept(session, status);
                    return;
                }
                None => {
                    let mut incoming: &Stream = &stream;
                    let mut buffer = [0; 16 * 1024];
                    loop {
                        match incoming.read(&mut buffer) {
                            Ok(0) => break,
                            // What a shut connection still held is not typed into the shell of the new owner.
                            Ok(_) if shut.load(Ordering::SeqCst) => break,
                            // An error means the shell has ended; its output is still the client's to drain.
                            Ok(count) => drop(shell.write(&buffer[..count])),
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                            Err(_) => break,
                        }
                    }
                }
            }
        }
        self.forget_data(connection, session);
        shell.detach(connection);
    }
}
