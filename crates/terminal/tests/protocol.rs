//! The host protocol: every message round-trips as a length-prefixed frame; hostile input is refused.

use terminal::protocol::{
    MAX_FRAME, MAX_PARTS, MAX_PATH, MAX_REPLAY, MAX_SIDE, Message, NotStartedReason, PROTOCOL, Part, ProtocolError,
    Role, SessionInfo, decode, encode,
};
use terminal::{Running, Size};

fn size(cols: u16, lines: u16) -> Size {
    Size { cols, lines, cell_width: 8, cell_height: 17 }
}

fn part(cols: u16, rows: u16, length: u32) -> Part {
    Part { cols, rows, length }
}

fn spawn(folder: Vec<u8>, size: Size) -> Message {
    Message::Spawn { session: 1, shell: "abc".into(), folder, env: vec![], size }
}

fn attached(size: Size, parts: Vec<Part>) -> Message {
    Message::Attached { session: 6, log_cut: false, size, parts }
}

fn info(folder: Vec<u8>) -> SessionInfo {
    SessionInfo { id: 1, folder, shell_pid: 100, log_cut: false }
}

fn folders(folders: Vec<Vec<u8>>) -> Message {
    Message::Folders { session: 5, question: 1, folders }
}

fn every_message() -> Vec<Message> {
    let env = vec![
        ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        ("LANG".to_string(), "uk_UA.UTF-8".to_string()),
        ("EMPTY".to_string(), String::new()),
    ];
    // 0xFF is in no UTF-8 text.
    let not_utf8 = vec![b'/', 0xFF, 0xFE];
    let mut all = vec![
        Message::Hello { protocol: PROTOCOL, role: Role::Open },
        Message::Hello { protocol: PROTOCOL, role: Role::Attach },
        // Another protocol's `Hello` is read for its number alone.
        Message::Hello { protocol: 0xDEAD_BEEF, role: Role::Inspect },
        Message::Spawn {
            session: 7,
            shell: "/bin/bash".into(),
            folder: "/home/ann/projét".into(),
            env,
            size: size(120, 40),
        },
        Message::Spawn {
            session: u32::MAX,
            shell: String::new(),
            folder: not_utf8.clone(),
            env: vec![],
            size: size(MAX_SIDE, 1),
        },
        Message::Resize { session: 3, size: Size { cols: 80, lines: 24, cell_width: u16::MAX, cell_height: 0 } },
        Message::End { session: 9 },
        Message::EndAll,
        Message::AskRunning { session: 4, question: 2 },
        Message::AskFolders { session: 4, question: u32::MAX },
        Message::AskSessions,
        Message::Take,
        Message::Taken,
        Message::Data { session: 1, owner: u64::MAX },
        Message::HostHello { protocol: PROTOCOL, connection: 1 << 40 },
        Message::Spawned { session: 12, shell_pid: 4_194_304 },
        Message::Exited { session: 2, status: 0 },
        Message::Exited { session: 2, status: -9 },
        folders(vec![]),
        folders(vec![not_utf8.clone(), b"/b".to_vec()]),
        Message::Sessions(vec![]),
        Message::Sessions(vec![
            info(not_utf8),
            SessionInfo { id: 2, folder: b"/b/c d".to_vec(), shell_pid: 101, log_cut: true },
        ]),
        attached(size(80, 24), vec![]),
        attached(size(1, MAX_SIDE), vec![part(80, 24, 0), part(1, 1, 4096)]),
    ];
    for reason in
        [NotStartedReason::NotFound, NotStartedReason::Denied, NotStartedReason::Limit, NotStartedReason::Other]
    {
        all.push(Message::NotStarted { session: 8, reason });
    }
    let kinds = [
        Running::Idle,
        Running::Front(Some("vim".into())),
        Running::Front(None),
        Running::Background(Some("sleep".into())),
        Running::Background(None),
        Running::Unknown,
    ];
    all.extend(kinds.map(|kind| Message::Running { session: 5, question: 3, kind }));
    all
}

// Breaks: a field order or width that differs between encode and decode, a field dropped, a variant mapped to
// another kind byte (bugs).
// Bug caught: the app and the host read each other's frames differently.
#[test]
fn every_message_round_trips_as_one_frame() {
    for m in every_message() {
        let bytes = encode(&m).unwrap();
        let (back, used) = decode(&bytes).unwrap_or_else(|e| panic!("{m:?}: {e:?}"));
        assert_eq!(back, m);
        assert_eq!(used, bytes.len(), "{m:?}: the frame is the whole encoding");
    }
}

// Breaks: no length prefix, a big-endian prefix, a prefix that counts itself (the protocol says `u32`
// little-endian length of kind byte + fields; pinned once, it is the wire format).
// Bug caught: a host and an app of the same protocol number that frame differently.
#[test]
fn a_frame_starts_with_its_little_endian_length() {
    for m in every_message() {
        let bytes = encode(&m).unwrap();
        let len = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        assert_eq!(len, bytes.len() - 4, "{m:?}");
        assert!(len >= 1, "{m:?}: a kind byte at least");
    }
}

// Breaks: decode that reads past its frame or returns the whole buffer length (a bug).
// Bug caught: two frames in one read (control connections coalesce) lose the second.
#[test]
fn frames_in_one_buffer_decode_one_at_a_time() {
    let all = every_message();
    let mut buf = Vec::new();
    for m in &all {
        buf.extend_from_slice(&encode(m).unwrap());
    }
    let mut rest = &buf[..];
    for want in &all {
        let (got, used) = decode(rest).unwrap();
        assert_eq!(&got, want);
        rest = &rest[used..];
    }
    assert!(rest.is_empty());
}

// Breaks: decoding a partial frame as a message, a panic on a short slice, or an error that says "refused" for
// "wait for more" (bugs).
// Bug caught: a read that ends inside a frame crashes the host or drops the connection.
#[test]
fn every_truncation_of_every_frame_is_truncated_not_a_panic() {
    for m in every_message() {
        let bytes = encode(&m).unwrap();
        for cut in 0..bytes.len() {
            assert_eq!(decode(&bytes[..cut]), Err(ProtocolError::Truncated), "{m:?} cut at {cut}");
        }
    }
}

// Breaks: trusting the length (allocating it), or a bound above what any message needs (bugs).
// Bug caught: a hostile or newer peer sends a 4 GB length and the host allocates it or waits for it.
#[test]
fn an_oversized_length_is_refused_with_only_the_header() {
    for len in [u32::MAX, 0x8000_0000, 0x7FFF_FFFF, 0x1000_0000] {
        assert_eq!(decode(&len.to_le_bytes()), Err(ProtocolError::TooLarge), "length {len:#x}");
        let mut with_kind = len.to_le_bytes().to_vec();
        with_kind.push(1);
        assert_eq!(decode(&with_kind), Err(ProtocolError::TooLarge), "length {len:#x} and a kind");
    }
}

// Breaks: reading a kind byte out of the next frame, or treating length 0 as a message (bugs).
// Bug caught: a zero-length frame desyncs the stream or panics on an empty slice.
#[test]
fn a_zero_length_frame_is_refused() {
    assert_eq!(decode(&[0, 0, 0, 0]), Err(ProtocolError::Empty));
    let mut two = vec![0, 0, 0, 0];
    two.extend_from_slice(&encode(&Message::EndAll).unwrap());
    assert_eq!(decode(&two), Err(ProtocolError::Empty));
}

// Breaks: mapping an unknown kind to a default message (a bug).
// Bug caught: a newer peer's message is misread as one of ours.
#[test]
fn an_unknown_kind_is_refused() {
    assert_eq!(decode(&[1, 0, 0, 0, 0xEE]), Err(ProtocolError::UnknownKind(0xEE)));
    assert_eq!(decode(&[3, 0, 0, 0, 0xFF, 1, 2]), Err(ProtocolError::UnknownKind(0xFF)));
}

// Breaks: decoding fields past the frame's length, or lossy UTF-8 (bugs).
// Bug caught: a frame whose fields are cut (inside a complete length) or hold invalid UTF-8 panics or yields a
// message with invented data.
#[test]
fn a_known_kind_with_cut_or_invalid_fields_is_malformed() {
    // Resize: kind + fields; claim only kind + 1 byte of them.
    let resize = encode(&Message::Resize { session: 3, size: size(80, 24) }).unwrap();
    let mut short = vec![2, 0, 0, 0];
    short.extend_from_slice(&resize[4..6]);
    assert_eq!(decode(&short), Err(ProtocolError::Malformed));
    // Spawn with a shell name of invalid UTF-8.
    let mut bad = encode(&spawn(b"f".to_vec(), size(1, 1))).unwrap();
    let at = bad.windows(3).position(|w| w == b"abc").expect("the shell name is in the frame as UTF-8");
    bad[at] = 0xFF;
    assert_eq!(decode(&bad), Err(ProtocolError::Malformed));
    // A string whose length prefix is far beyond its frame.
    let mut lying = encode(&spawn(b"f".to_vec(), size(1, 1))).unwrap();
    let at = lying.windows(3).position(|w| w == b"abc").unwrap();
    lying[at - 4..at].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
    assert_eq!(decode(&lying), Err(ProtocolError::Malformed));
    // A count of parts that the frame cannot hold; the count is the last field of an `Attached` without parts.
    let mut counted = encode(&attached(size(1, 1), vec![])).unwrap();
    let at = counted.len() - 4;
    counted[at..].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(decode(&counted), Err(ProtocolError::Malformed));
}

// Breaks: a removed kind byte given to a new message, or a number left at 1 (MC-11 compares the file's hash only).
// Bug caught: a peer of protocol 1 reads a new message as one that was removed.
#[test]
fn the_removed_kinds_name_no_message_and_the_protocol_is_2() {
    for removed in [6u8, 7, 19] {
        assert_eq!(decode(&[1, 0, 0, 0, removed]), Err(ProtocolError::UnknownKind(removed)));
    }
    assert_eq!(PROTOCOL, 2);
}

/// A frame of kind `kind` whose body is the protocol number and then `rest`.
fn foreign(kind: u8, number: u32, rest: &[u8]) -> Vec<u8> {
    let mut frame = (1 + 4 + u32::try_from(rest.len()).unwrap()).to_le_bytes().to_vec();
    frame.push(kind);
    frame.extend_from_slice(&number.to_le_bytes());
    frame.extend_from_slice(rest);
    frame
}

// Breaks: a `Hello` or `HostHello` of another protocol refused for its length. Bug caught: the user is told "the host
// did not answer" where the true answer is that it speaks another protocol.
#[test]
fn another_protocols_hello_is_read_for_its_number_whatever_its_length() {
    const HELLO: u8 = 1;
    const HOST_HELLO: u8 = 16;
    let number = PROTOCOL + 1;
    for rest in [vec![], vec![9; 3], vec![9; 40]] {
        let hello = foreign(HELLO, number, &rest);
        let want = Message::Hello { protocol: number, role: Role::Inspect };
        assert_eq!(decode(&hello), Ok((want, hello.len())), "{} more bytes", rest.len());
        let answer = foreign(HOST_HELLO, number, &rest);
        let want = Message::HostHello { protocol: number, connection: 0 };
        assert_eq!(decode(&answer), Ok((want, answer.len())), "{} more bytes", rest.len());
    }
    // This protocol's own layout stays exact.
    assert_eq!(decode(&foreign(HELLO, PROTOCOL, &[])), Err(ProtocolError::Malformed));
    assert_eq!(decode(&foreign(HOST_HELLO, PROTOCOL, &[0; 40])), Err(ProtocolError::Malformed));
}

/// Each value one over its limit, with the message that holds it at its limit.
fn limits() -> Vec<(&'static str, Message, Message)> {
    let half = u32::try_from(MAX_REPLAY / 2).unwrap();
    let path = vec![b'a'; MAX_PATH];
    let long = vec![b'a'; MAX_PATH + 1];
    let parts = |count: usize| attached(size(1, 1), vec![part(1, 1, 0); count]);
    vec![
        ("no column", spawn(vec![], size(1, 1)), spawn(vec![], size(0, 1))),
        ("no row", spawn(vec![], size(1, 1)), spawn(vec![], size(1, 0))),
        ("columns", spawn(vec![], size(MAX_SIDE, 1)), spawn(vec![], size(MAX_SIDE + 1, 1))),
        (
            "rows",
            Message::Resize { session: 1, size: size(1, MAX_SIDE) },
            Message::Resize { session: 1, size: size(1, MAX_SIDE + 1) },
        ),
        ("size now", attached(size(1, 1), vec![]), attached(size(0, 1), vec![])),
        ("a part's side", parts(1), attached(size(1, 1), vec![part(MAX_SIDE + 1, 1, 0)])),
        ("parts", parts(MAX_PARTS), parts(MAX_PARTS + 1)),
        (
            "replayed bytes",
            attached(size(1, 1), vec![part(1, 1, half), part(1, 1, half)]),
            attached(size(1, 1), vec![part(1, 1, half), part(1, 1, half + 1)]),
        ),
        // A sum made in 32 bits would wrap to a small one.
        ("a sum that wraps", parts(1), attached(size(1, 1), vec![part(1, 1, u32::MAX), part(1, 1, 2)])),
        ("spawn folder", spawn(path.clone(), size(1, 1)), spawn(long.clone(), size(1, 1))),
        ("listed folder", Message::Sessions(vec![info(path.clone())]), Message::Sessions(vec![info(long.clone())])),
        ("folder in front", folders(vec![path.clone()]), folders(vec![long])),
        ("folders", folders(vec![path.clone(), path]), folders(vec![vec![], vec![], vec![]])),
    ]
}

/// The frame of `message` with its values unchecked, made from a frame the writer accepts: the sizes and counts are
/// patched or appended by hand.
fn unchecked(message: &Message) -> Vec<u8> {
    let mut body = Vec::new();
    let sized = |body: &mut Vec<u8>, size: Size| {
        for side in [size.cols, size.lines, size.cell_width, size.cell_height] {
            body.extend_from_slice(&side.to_le_bytes());
        }
    };
    let number =
        |body: &mut Vec<u8>, value: usize| body.extend_from_slice(&u32::try_from(value).unwrap().to_le_bytes());
    let text = |body: &mut Vec<u8>, value: &[u8]| {
        number(body, value.len());
        body.extend_from_slice(value);
    };
    match message {
        Message::Spawn { session, shell, folder, env, size } => {
            body.push(2);
            number(&mut body, *session as usize);
            text(&mut body, shell.as_bytes());
            text(&mut body, folder);
            number(&mut body, env.len());
            sized(&mut body, *size);
        }
        Message::Resize { session, size } => {
            body.push(3);
            number(&mut body, *session as usize);
            sized(&mut body, *size);
        }
        Message::Attached { session, size, parts, .. } => {
            body.push(21);
            number(&mut body, *session as usize);
            body.push(0);
            sized(&mut body, *size);
            number(&mut body, parts.len());
            for part in parts {
                body.extend_from_slice(&part.cols.to_le_bytes());
                body.extend_from_slice(&part.rows.to_le_bytes());
                body.extend_from_slice(&part.length.to_le_bytes());
            }
        }
        Message::Sessions(sessions) => {
            body.push(20);
            number(&mut body, sessions.len());
            for info in sessions {
                number(&mut body, info.id as usize);
                text(&mut body, &info.folder);
                number(&mut body, info.shell_pid as usize);
                body.push(0);
            }
        }
        Message::Folders { session, question, folders } => {
            body.push(24);
            number(&mut body, *session as usize);
            number(&mut body, *question as usize);
            number(&mut body, folders.len());
            folders.iter().for_each(|folder| text(&mut body, folder));
        }
        other => panic!("no limit is tested for {other:?}"),
    }
    let mut frame = u32::try_from(body.len()).unwrap().to_le_bytes().to_vec();
    frame.extend_from_slice(&body);
    frame
}

// Breaks: a reader that takes any value. Bug caught: a size of 0 or a huge replay takes the window down, and the
// shells with it.
#[test]
fn the_reader_takes_each_value_at_its_limit_and_refuses_one_over() {
    for (what, at, over) in limits() {
        let frame = unchecked(&at);
        assert_eq!(decode(&frame), Ok((at, frame.len())), "{what} at its limit");
        assert_eq!(decode(&unchecked(&over)), Err(ProtocolError::Malformed), "{what} over its limit");
    }
}

// Breaks: only the reader refuses. Bug caught: one `Spawn` the host refuses closes the owner's connection and ends
// every shell.
#[test]
fn the_writer_makes_no_frame_the_reader_would_refuse() {
    for (what, at, over) in limits() {
        assert_eq!(encode(&at), Ok(unchecked(&at)), "{what} at its limit");
        assert_eq!(encode(&over), Err(ProtocolError::Malformed), "{what} over its limit");
    }
    let env = |length: usize| Message::Spawn {
        session: 1,
        shell: String::new(),
        folder: vec![],
        env: vec![("A".into(), "x".repeat(length))],
        size: size(1, 1),
    };
    // The bytes of the frame around the variable's value.
    let around = encode(&env(0)).unwrap().len() - 4;
    assert_eq!(encode(&env(MAX_FRAME - around)).map(|frame| frame.len()), Ok(4 + MAX_FRAME));
    assert_eq!(encode(&env(MAX_FRAME - around + 1)), Err(ProtocolError::TooLarge));
}
