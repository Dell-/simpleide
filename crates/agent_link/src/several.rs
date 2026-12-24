//! The bridge when several windows hold the agent's folder: the user chooses. Every window hears the agent, one of them
//! answers it, and a call of a tool makes each window ask. The calls wait here until the user pressed in one.

use std::io::{self, BufRead as _, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::protocol::{self, ASK, CHOSEN, SETTLED, SEVERAL};

/// An agent gives up a call after a minute or later; the question in the windows stays.
const WAIT: Duration = Duration::from_secs(50);
const NOT_CHOSEN: &str = "Several Simple IDE windows have this folder open, and each of them asks the user which one to \
                          use. Ask the user to press \"Use This Window\" in one of them, then call the tool again.";

enum Heard {
    Agent(Vec<u8>),
    AgentLeft,
    Window(usize, Vec<u8>),
    WindowLeft(usize),
}

struct Held {
    id: Value,
    line: Vec<u8>,
    until: Instant,
}

/// Passes the lines until the agent or the chosen window ends, or no window is left.
pub(crate) fn pass(
    windows: Vec<TcpStream>,
    input: impl Read + Send + 'static,
    output: &mut impl Write,
    wait: Option<Duration>,
) -> io::Result<()> {
    let wait = wait.unwrap_or(WAIT);
    let (tell, heard) = channel();
    let mut windows: Vec<Option<TcpStream>> = windows.into_iter().map(Some).collect();
    for (number, window) in windows.iter().flatten().enumerate() {
        let (window, tell) = (window.try_clone()?, tell.clone());
        thread::spawn(move || read(window, &tell, |line| Heard::Window(number, line), Heard::WindowLeft(number)));
    }
    thread::spawn(move || read(input, &tell, Heard::Agent, Heard::AgentLeft));

    send_all(&windows, &protocol::notice(SEVERAL));
    let mut chosen = None;
    let mut held: Vec<Held> = Vec::new();
    loop {
        let next = match held.first() {
            Some(first) => heard.recv_timeout(first.until.saturating_duration_since(Instant::now())),
            None => heard.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(Heard::Agent(line)) => match (chosen, protocol::call_of(&line)) {
                (Some(window), _) => send(&windows, window, &line),
                (None, None) => send_all(&windows, &line),
                (None, Some(id)) => {
                    // Again after calls that nobody chose for: the user may have closed the question.
                    if held.is_empty() {
                        send_all(&windows, &protocol::notice(ASK));
                    }
                    held.push(Held { id, line, until: Instant::now() + wait });
                }
            },
            // The window ends the connection and gives no more answers.
            Ok(Heard::AgentLeft) => match chosen.and_then(|window: usize| windows[window].as_ref()) {
                Some(window) => drop(window.shutdown(Shutdown::Write)),
                None => break,
            },
            Ok(Heard::Window(window, line)) => {
                if chosen.is_none() && protocol::is(&line, CHOSEN) {
                    chosen = Some(window);
                    settle(&mut windows, window, &mut held);
                } else if chosen.or(first(&windows)) == Some(window) {
                    output.write_all(&line)?;
                    output.flush()?;
                }
            }
            Ok(Heard::WindowLeft(window)) => {
                windows[window] = None;
                let left = windows.iter().flatten().count();
                if left == 0 || chosen == Some(window) {
                    break;
                }
                // Nothing is left to choose from.
                if let (None, 1, Some(last)) = (chosen, left, first(&windows)) {
                    chosen = Some(last);
                    send(&windows, last, &protocol::notice(SETTLED));
                    settle(&mut windows, last, &mut held);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let late = held.remove(0);
                writeln!(output, "{}", protocol::called(&late.id, &Err(NOT_CHOSEN.into())))?;
                output.flush()?;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    for window in windows.iter().flatten() {
        let _ = window.shutdown(Shutdown::Both);
    }
    Ok(())
}

/// The other windows go, so their questions go too, and the waiting calls are made.
fn settle(windows: &mut [Option<TcpStream>], chosen: usize, held: &mut Vec<Held>) {
    for (number, window) in windows.iter_mut().enumerate() {
        if number != chosen
            && let Some(window) = window.take()
        {
            let _ = window.shutdown(Shutdown::Both);
        }
    }
    for held in held.drain(..) {
        send(windows, chosen, &held.line);
    }
}

fn first(windows: &[Option<TcpStream>]) -> Option<usize> {
    windows.iter().position(Option::is_some)
}

/// A window that does not take a line is about to be heard leaving.
fn send(windows: &[Option<TcpStream>], window: usize, line: &[u8]) {
    if let Some(mut window) = windows[window].as_ref() {
        let _ = window.write_all(line);
    }
}

fn send_all(windows: &[Option<TcpStream>], line: &[u8]) {
    (0..windows.len()).for_each(|window| send(windows, window, line));
}

fn read(from: impl Read, tell: &Sender<Heard>, line: impl Fn(Vec<u8>) -> Heard, end: Heard) {
    let mut from = BufReader::new(from);
    loop {
        let mut read = Vec::new();
        match from.read_until(b'\n', &mut read) {
            Ok(1..) if read.ends_with(b"\n") => {
                if tell.send(line(read)).is_err() {
                    return;
                }
            }
            _ => break,
        }
    }
    let _ = tell.send(end);
}
