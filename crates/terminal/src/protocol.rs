//! The host protocol: length-prefixed frames, the one module the app and the host both compile.
//! Frame: `u32` little-endian length (of kind byte + fields), a kind byte, the fields.

use std::io::{self, Read, Write};

use crate::values::{Running, Size};

/// Raised by any change of the messages or their encoding (MC-11 records it with the file's hash).
pub const PROTOCOL: u32 = 2;

/// The largest side of a terminal's size, in columns or rows.
pub const MAX_SIDE: u16 = 2048;
/// The most parts an `Attached` may announce.
pub const MAX_PARTS: usize = 64;
/// The most bytes the parts of an `Attached` may add up to.
pub const MAX_REPLAY: u64 = 64 * 1024 * 1024;
/// The longest path, in bytes.
pub const MAX_PATH: usize = 4096;

/// What a connection wants from the host (`Hello`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Open,
    Attach,
    Inspect,
}

/// Why a `Spawn` started no shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotStartedReason {
    NotFound,
    Denied,
    /// The host has as many sessions as it takes.
    Limit,
    Other,
}

/// One run of replayed output after an `Attached`, written at this size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub cols: u16,
    pub rows: u16,
    pub length: u32,
}

/// One row of `Sessions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: u32,
    /// The bytes of the path, as the system gives it.
    pub folder: Vec<u8>,
    pub shell_pid: u32,
    pub log_cut: bool,
}

/// Every control message, both directions. A data connection opens with `Data` and is raw bytes after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    // App to host.
    Hello {
        protocol: u32,
        role: Role,
    },
    Spawn {
        session: u32,
        shell: String,
        folder: Vec<u8>,
        env: Vec<(String, String)>,
        size: Size,
    },
    Resize {
        session: u32,
        size: Size,
    },
    End {
        session: u32,
    },
    EndAll,
    /// `question`: the asker's number, repeated by the answer.
    AskRunning {
        session: u32,
        question: u32,
    },
    AskFolders {
        session: u32,
        question: u32,
    },
    AskSessions,
    /// The sender takes the shells: it becomes the owner.
    Take,
    /// `owner`: the number `HostHello` gave the owner's control connection.
    Data {
        session: u32,
        owner: u64,
    },
    // Host to app.
    /// `connection`: the host's number of this connection.
    HostHello {
        protocol: u32,
        connection: u64,
    },
    Spawned {
        session: u32,
        shell_pid: u32,
    },
    NotStarted {
        session: u32,
        reason: NotStartedReason,
    },
    /// `status`: the exit code the shell reported (0..=255), 128 + n when signal n killed it, negative when the host
    /// was lost and nothing is known.
    Exited {
        session: u32,
        status: i32,
    },
    /// A `Front` or `Background` name the system does not report is sent empty and read as `None`.
    Running {
        session: u32,
        question: u32,
        kind: Running,
    },
    /// At most two paths, the program in front first.
    Folders {
        session: u32,
        question: u32,
        folders: Vec<Vec<u8>>,
    },
    Sessions(Vec<SessionInfo>),
    /// Sent to the owner whose shells were taken.
    Taken,
    /// `size`: the shell's terminal now. `parts`: the replayed output that follows this frame; what follows the
    /// parts is live.
    Attached {
        session: u32,
        log_cut: bool,
        size: Size,
        parts: Vec<Part>,
    },
}

/// The longest frame (kind byte and fields) a peer may announce; a longer length is refused before anything is allocated.
pub const MAX_FRAME: usize = 1024 * 1024;

/// Why a frame was refused. Never a panic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    /// The bytes end before the frame does (more may come).
    Truncated,
    /// The length is above the bound (nothing is allocated for it).
    TooLarge,
    /// The length is 0: no kind byte.
    Empty,
    /// The kind byte names no message.
    UnknownKind(u8),
    /// The kind is known, its fields are cut, over-long or not UTF-8.
    Malformed,
}

mod kind {
    pub const HELLO: u8 = 1;
    pub const SPAWN: u8 = 2;
    pub const RESIZE: u8 = 3;
    pub const END: u8 = 4;
    pub const END_ALL: u8 = 5;
    pub const ASK_SESSIONS: u8 = 8;
    pub const DATA: u8 = 9;
    pub const ASK_RUNNING: u8 = 10;
    pub const ASK_FOLDERS: u8 = 11;
    pub const TAKE: u8 = 12;
    pub const HOST_HELLO: u8 = 16;
    pub const SPAWNED: u8 = 17;
    pub const EXITED: u8 = 18;
    pub const SESSIONS: u8 = 20;
    pub const ATTACHED: u8 = 21;
    pub const NOT_STARTED: u8 = 22;
    pub const RUNNING: u8 = 23;
    pub const FOLDERS: u8 = 24;
    pub const TAKEN: u8 = 25;
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_bytes(out: &mut Vec<u8>, value: &[u8]) {
    put_u32(out, u32::try_from(value.len()).expect("a string longer than a frame"));
    out.extend_from_slice(value);
}

fn put_str(out: &mut Vec<u8>, value: &str) {
    put_bytes(out, value.as_bytes());
}

fn put_size(out: &mut Vec<u8>, size: Size) {
    for side in [size.cols, size.lines, size.cell_width, size.cell_height] {
        put_u16(out, side);
    }
}

fn put_bool(out: &mut Vec<u8>, value: bool) {
    out.push(u8::from(value));
}

/// The first frame of `reader`, or `None` when the peer has gone or sent what is no frame (also a read that times
/// out): a bad connection is closed. Reads exactly one frame, so raw bytes after it stay unread.
pub(crate) fn read_message(reader: &mut impl Read) -> Option<Message> {
    read_message_up_to(reader, MAX_FRAME)
}

/// `read_message` with a tighter bound on the announced length, refused before anything is allocated for it.
pub(crate) fn read_message_up_to(reader: &mut impl Read, limit: usize) -> Option<Message> {
    let mut frame = vec![0; 4];
    reader.read_exact(&mut frame).ok()?;
    let length = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
    if length > limit {
        return None;
    }
    frame.resize(4 + length, 0);
    reader.read_exact(&mut frame[4..]).ok()?;
    decode(&frame).ok().map(|(message, _)| message)
}

/// Writes the frame of `message`.
pub(crate) fn write_message(writer: &mut impl Write, message: &Message) -> io::Result<()> {
    let frame = encode(message).map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, format!("{error:?}")))?;
    writer.write_all(&frame)
}

/// The bounds on a message's values, the same for its writer and its reader.
fn check(message: &Message) -> Result<(), ProtocolError> {
    let side = |side: u16| (1..=MAX_SIDE).contains(&side);
    let size = |size: &Size| side(size.cols) && side(size.lines);
    let path = |path: &Vec<u8>| path.len() <= MAX_PATH;
    let within = match message {
        Message::Spawn { folder, size: now, .. } => path(folder) && size(now),
        Message::Resize { size: now, .. } => size(now),
        Message::Folders { folders, .. } => folders.len() <= 2 && folders.iter().all(path),
        Message::Sessions(sessions) => sessions.iter().all(|info| path(&info.folder)),
        Message::Attached { size: now, parts, .. } => {
            size(now)
                && parts.len() <= MAX_PARTS
                && parts.iter().all(|part| side(part.cols) && side(part.rows))
                && parts.iter().map(|part| u64::from(part.length)).sum::<u64>() <= MAX_REPLAY
        }
        _ => true,
    };
    within.then_some(()).ok_or(ProtocolError::Malformed)
}

/// The frame of `message`; an error, and no frame, for a message the reader would refuse.
pub fn encode(message: &Message) -> Result<Vec<u8>, ProtocolError> {
    check(message)?;
    let mut body = Vec::new();
    match message {
        Message::Hello { protocol, role } => {
            body.push(kind::HELLO);
            put_u32(&mut body, *protocol);
            body.push(match role {
                Role::Open => 0,
                Role::Attach => 1,
                Role::Inspect => 2,
            });
        }
        Message::Spawn { session, shell, folder, env, size } => {
            body.push(kind::SPAWN);
            put_u32(&mut body, *session);
            put_str(&mut body, shell);
            put_bytes(&mut body, folder);
            put_u32(&mut body, u32::try_from(env.len()).expect("more variables than a frame holds"));
            for (name, value) in env {
                put_str(&mut body, name);
                put_str(&mut body, value);
            }
            put_size(&mut body, *size);
        }
        Message::Resize { session, size } => {
            body.push(kind::RESIZE);
            put_u32(&mut body, *session);
            put_size(&mut body, *size);
        }
        Message::End { session } => {
            body.push(kind::END);
            put_u32(&mut body, *session);
        }
        Message::EndAll => body.push(kind::END_ALL),
        Message::AskRunning { session, question } => {
            body.push(kind::ASK_RUNNING);
            put_u32(&mut body, *session);
            put_u32(&mut body, *question);
        }
        Message::AskFolders { session, question } => {
            body.push(kind::ASK_FOLDERS);
            put_u32(&mut body, *session);
            put_u32(&mut body, *question);
        }
        Message::Take => body.push(kind::TAKE),
        Message::Taken => body.push(kind::TAKEN),
        Message::AskSessions => body.push(kind::ASK_SESSIONS),
        Message::Data { session, owner } => {
            body.push(kind::DATA);
            put_u32(&mut body, *session);
            put_u64(&mut body, *owner);
        }
        Message::HostHello { protocol, connection } => {
            body.push(kind::HOST_HELLO);
            put_u32(&mut body, *protocol);
            put_u64(&mut body, *connection);
        }
        Message::Spawned { session, shell_pid } => {
            body.push(kind::SPAWNED);
            put_u32(&mut body, *session);
            put_u32(&mut body, *shell_pid);
        }
        Message::NotStarted { session, reason } => {
            body.push(kind::NOT_STARTED);
            put_u32(&mut body, *session);
            body.push(match reason {
                NotStartedReason::NotFound => 0,
                NotStartedReason::Denied => 1,
                NotStartedReason::Limit => 2,
                NotStartedReason::Other => 3,
            });
        }
        Message::Exited { session, status } => {
            body.push(kind::EXITED);
            put_u32(&mut body, *session);
            body.extend_from_slice(&status.to_le_bytes());
        }
        Message::Running { session, question, kind: running } => {
            body.push(kind::RUNNING);
            put_u32(&mut body, *session);
            put_u32(&mut body, *question);
            let (tag, name) = match running {
                Running::Idle => (0, None),
                Running::Front(name) => (1, Some(name)),
                Running::Background(name) => (2, Some(name)),
                Running::Unknown => (3, None),
            };
            body.push(tag);
            if let Some(name) = name {
                put_str(&mut body, name.as_deref().unwrap_or_default());
            }
        }
        Message::Folders { session, question, folders } => {
            body.push(kind::FOLDERS);
            put_u32(&mut body, *session);
            put_u32(&mut body, *question);
            put_u32(&mut body, u32::try_from(folders.len()).expect("more folders than a frame holds"));
            folders.iter().for_each(|folder| put_bytes(&mut body, folder));
        }
        Message::Sessions(sessions) => {
            body.push(kind::SESSIONS);
            put_u32(&mut body, u32::try_from(sessions.len()).expect("more sessions than a frame holds"));
            for info in sessions {
                put_u32(&mut body, info.id);
                put_bytes(&mut body, &info.folder);
                put_u32(&mut body, info.shell_pid);
                put_bool(&mut body, info.log_cut);
            }
        }
        Message::Attached { session, log_cut, size, parts } => {
            body.push(kind::ATTACHED);
            put_u32(&mut body, *session);
            put_bool(&mut body, *log_cut);
            put_size(&mut body, *size);
            put_u32(&mut body, u32::try_from(parts.len()).expect("more parts than a frame holds"));
            for part in parts {
                put_u16(&mut body, part.cols);
                put_u16(&mut body, part.rows);
                put_u32(&mut body, part.length);
            }
        }
    }
    if body.len() > MAX_FRAME {
        return Err(ProtocolError::TooLarge);
    }
    let mut frame = Vec::with_capacity(4 + body.len());
    put_u32(&mut frame, u32::try_from(body.len()).expect("a frame longer than u32"));
    frame.extend_from_slice(&body);
    Ok(frame)
}

/// The fields of one frame; every read fails with `Malformed` instead of running past the end.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], ProtocolError> {
        if count > self.0.len() {
            return Err(ProtocolError::Malformed);
        }
        let (taken, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ProtocolError> {
        let mut array = [0; N];
        array.copy_from_slice(self.take(N)?);
        Ok(array)
    }

    fn skip(&mut self) {
        self.0 = &[];
    }

    fn u8(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, ProtocolError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32, ProtocolError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64, ProtocolError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn i32(&mut self) -> Result<i32, ProtocolError> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    fn bool(&mut self) -> Result<bool, ProtocolError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(ProtocolError::Malformed),
        }
    }

    fn bytes(&mut self) -> Result<Vec<u8>, ProtocolError> {
        let length = self.u32()? as usize;
        Ok(self.take(length)?.to_vec())
    }

    fn string(&mut self) -> Result<String, ProtocolError> {
        String::from_utf8(self.bytes()?).map_err(|_| ProtocolError::Malformed)
    }

    fn name(&mut self) -> Result<Option<String>, ProtocolError> {
        Ok(Some(self.string()?).filter(|name| !name.is_empty()))
    }

    fn size(&mut self) -> Result<Size, ProtocolError> {
        Ok(Size { cols: self.u16()?, lines: self.u16()?, cell_width: self.u16()?, cell_height: self.u16()? })
    }

    /// A count of items that each take at least `least` bytes: a count the rest cannot hold is refused before any
    /// allocation.
    fn count(&mut self, least: usize) -> Result<usize, ProtocolError> {
        let count = self.u32()? as usize;
        if count > self.0.len() / least {
            return Err(ProtocolError::Malformed);
        }
        Ok(count)
    }
}

fn decode_fields(kind: u8, fields: &mut Fields) -> Result<Message, ProtocolError> {
    Ok(match kind {
        // The layout of `Hello` and the start of `HostHello` never change: another protocol's frame is read for its
        // number alone, so that its peer is told the true number.
        kind::HELLO => match fields.u32()? {
            PROTOCOL => Message::Hello {
                protocol: PROTOCOL,
                role: match fields.u8()? {
                    0 => Role::Open,
                    1 => Role::Attach,
                    2 => Role::Inspect,
                    _ => return Err(ProtocolError::Malformed),
                },
            },
            protocol => {
                fields.skip();
                Message::Hello { protocol, role: Role::Inspect }
            }
        },
        kind::SPAWN => {
            let session = fields.u32()?;
            let shell = fields.string()?;
            let folder = fields.bytes()?;
            let mut env = Vec::new();
            for _ in 0..fields.count(8)? {
                env.push((fields.string()?, fields.string()?));
            }
            Message::Spawn { session, shell, folder, env, size: fields.size()? }
        }
        kind::RESIZE => Message::Resize { session: fields.u32()?, size: fields.size()? },
        kind::END => Message::End { session: fields.u32()? },
        kind::END_ALL => Message::EndAll,
        kind::ASK_RUNNING => Message::AskRunning { session: fields.u32()?, question: fields.u32()? },
        kind::ASK_FOLDERS => Message::AskFolders { session: fields.u32()?, question: fields.u32()? },
        kind::TAKE => Message::Take,
        kind::TAKEN => Message::Taken,
        kind::ASK_SESSIONS => Message::AskSessions,
        kind::DATA => Message::Data { session: fields.u32()?, owner: fields.u64()? },
        kind::HOST_HELLO => match fields.u32()? {
            PROTOCOL => Message::HostHello { protocol: PROTOCOL, connection: fields.u64()? },
            protocol => {
                fields.skip();
                Message::HostHello { protocol, connection: 0 }
            }
        },
        kind::SPAWNED => Message::Spawned { session: fields.u32()?, shell_pid: fields.u32()? },
        kind::NOT_STARTED => Message::NotStarted {
            session: fields.u32()?,
            reason: match fields.u8()? {
                0 => NotStartedReason::NotFound,
                1 => NotStartedReason::Denied,
                2 => NotStartedReason::Limit,
                3 => NotStartedReason::Other,
                _ => return Err(ProtocolError::Malformed),
            },
        },
        kind::EXITED => Message::Exited { session: fields.u32()?, status: fields.i32()? },
        kind::RUNNING => Message::Running {
            session: fields.u32()?,
            question: fields.u32()?,
            kind: match fields.u8()? {
                0 => Running::Idle,
                1 => Running::Front(fields.name()?),
                2 => Running::Background(fields.name()?),
                3 => Running::Unknown,
                _ => return Err(ProtocolError::Malformed),
            },
        },
        kind::FOLDERS => {
            let (session, question) = (fields.u32()?, fields.u32()?);
            let mut folders = Vec::new();
            for _ in 0..fields.count(4)? {
                folders.push(fields.bytes()?);
            }
            Message::Folders { session, question, folders }
        }
        kind::SESSIONS => {
            let mut sessions = Vec::new();
            for _ in 0..fields.count(13)? {
                sessions.push(SessionInfo {
                    id: fields.u32()?,
                    folder: fields.bytes()?,
                    shell_pid: fields.u32()?,
                    log_cut: fields.bool()?,
                });
            }
            Message::Sessions(sessions)
        }
        kind::ATTACHED => {
            let (session, log_cut, size) = (fields.u32()?, fields.bool()?, fields.size()?);
            let mut parts = Vec::new();
            for _ in 0..fields.count(8)? {
                parts.push(Part { cols: fields.u16()?, rows: fields.u16()?, length: fields.u32()? });
            }
            Message::Attached { session, log_cut, size, parts }
        }
        other => return Err(ProtocolError::UnknownKind(other)),
    })
}

/// The first frame of `bytes` and the number of bytes it took; `Truncated` while the frame is incomplete.
pub fn decode(bytes: &[u8]) -> Result<(Message, usize), ProtocolError> {
    let Some(prefix) = bytes.first_chunk::<4>() else {
        return Err(ProtocolError::Truncated);
    };
    let length = u32::from_le_bytes(*prefix) as usize;
    if length > MAX_FRAME {
        return Err(ProtocolError::TooLarge);
    }
    if length == 0 {
        return Err(ProtocolError::Empty);
    }
    let Some(body) = bytes[4..].get(..length) else {
        return Err(ProtocolError::Truncated);
    };
    let mut fields = Fields(&body[1..]);
    let message = decode_fields(body[0], &mut fields)?;
    if !fields.0.is_empty() {
        return Err(ProtocolError::Malformed);
    }
    check(&message)?;
    Ok((message, 4 + length))
}
