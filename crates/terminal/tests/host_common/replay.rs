//! Helpers of the replay's tests: the window that comes after (`adopt`, `Session::attach`), what its
//! screen shows, and the waits that tell that the host has kept a program's output.

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use terminal::protocol::{Message, SessionInfo, decode};
use terminal::{HostLink, Palette, Rgb, Scroll, Session, SessionConfig, SessionEvent, Size};

use super::owner::{Folder, close_and_wait, raw_data, socket_name};
use super::{BIG_OUTPUT_LIMIT, Control, Host, LIMIT, find};
use crate::temp_home::temp_home_env;

/// A line of 60 columns, this many times: 5.5 MB through a terminal, more than a ring of 4 MB.
pub const FLOOD: &str = "yes \"$(printf '%060d\\r' 0)\" | head -n 90000";

pub fn palette() -> Palette {
    let grey = Rgb(0x80, 0x80, 0x80);
    Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) }
}

/// A terminal of a window of this process, its shell the script `shell` of `folder`.
pub fn start_window(host: &Host, folder: &Folder, shell: &str, size: Size) -> Session {
    let config = SessionConfig {
        shell: shell.into(),
        folder: folder.path().into(),
        size,
        palette: palette(),
        host: Some(host.link()),
        env: temp_home_env(folder.path()),
        deadline: None,
    };
    let session = Session::start(config, |_| {}).expect("the script starts");
    host.track(session.shell_pid().unwrap());
    session
}

/// The window after a restart: it takes the shells over.
pub fn adopt(host: &Host) -> (Arc<HostLink>, Vec<SessionInfo>) {
    HostLink::adopt(host.runtime.path(), &socket_name(host), std::process::id(), Instant::now() + LIMIT, &|| true)
        .expect("the running host is adopted")
}

pub fn attach(link: &Arc<HostLink>, session: u32) -> (Session, Receiver<SessionEvent>) {
    let (tell, events) = channel();
    let attached = Session::attach(link, session, palette(), Instant::now() + BIG_OUTPUT_LIMIT, move |event| {
        let _ = tell.send(event);
    })
    .expect("the listed session is attached");
    (attached, events)
}

/// The visible rows, column for column, without trailing blanks.
pub fn rows(session: &Session) -> Vec<String> {
    let frame = session.frame();
    let mut rows = vec![vec![' '; frame.cols]; frame.lines];
    for run in &frame.text {
        for (offset, ch) in run.text.chars().enumerate() {
            rows[run.row][run.col + offset] = ch;
        }
    }
    rows.into_iter().map(|row| row.into_iter().collect::<String>().trim_end().to_string()).collect()
}

/// The screen and, above it, up to 200 lines of history, each taken as the view scrolls to it.
pub fn history(session: &Session) -> Vec<String> {
    session.scroll(Scroll::Bottom);
    let mut lines = rows(session);
    for _ in 0..200 {
        session.scroll(Scroll::Lines(1));
        lines.insert(0, rows(session).remove(0));
    }
    session.scroll(Scroll::Bottom);
    lines
}

pub fn shows(session: &Session, needle: &str) -> bool {
    rows(session).iter().any(|row| row.contains(needle))
}

pub fn wait_shows(session: &Session, needle: &str) {
    let started = Instant::now();
    while !shows(session, needle) {
        assert!(started.elapsed() < LIMIT, "timed out waiting for {needle:?} on the screen: {:?}", rows(session));
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Reads until `marker` is there.
pub fn read_marker(stream: &mut UnixStream, marker: &[u8]) {
    stream.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    let started = Instant::now();
    let mut tail = Vec::new();
    loop {
        assert!(started.elapsed() < BIG_OUTPUT_LIMIT, "no {:?} from the host", String::from_utf8_lossy(marker));
        let mut chunk = [0u8; 65536];
        match stream.read(&mut chunk) {
            Ok(0) => panic!("the host closed the data connection before {:?}", String::from_utf8_lossy(marker)),
            Ok(count) => {
                tail.extend_from_slice(&chunk[..count]);
                if find(&tail, marker).is_some() {
                    return;
                }
                let keep = tail.len().saturating_sub(marker.len());
                tail.drain(..keep);
            }
            Err(_) => {}
        }
    }
}

/// Returns once the host has kept the output of `session` up to `marker`: a data connection of the owner `former`
/// gets it, then goes. It answers no query.
pub fn wait_kept(host: &Host, former: &Control, session: u32, marker: &[u8]) {
    let mut data = raw_data(host, session, former.connection);
    read_marker(&mut data, marker);
    close_and_wait(&mut data);
}

/// A data connection of the owner `former` that has read its whole replay, so that the attach is over in the host.
pub fn replayed(host: &Host, former: &Control, session: u32) -> UnixStream {
    replay_of(host, former, session).0
}

/// The same, with the bytes of the replay.
pub fn replay_of(host: &Host, former: &Control, session: u32) -> (UnixStream, Vec<u8>) {
    let mut stream = raw_data(host, session, former.connection);
    stream.set_read_timeout(Some(BIG_OUTPUT_LIMIT)).unwrap();
    let mut frame = vec![0; 4];
    stream.read_exact(&mut frame).expect("an Attached frame");
    let length = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
    frame.resize(4 + length, 0);
    stream.read_exact(&mut frame[4..]).expect("the whole Attached frame");
    let Ok((Message::Attached { parts, .. }, _)) = decode(&frame) else { panic!("no Attached frame") };
    let mut replay = vec![0; parts.iter().map(|part| part.length as usize).sum()];
    stream.read_exact(&mut replay).expect("the whole replay");
    (stream, replay)
}
