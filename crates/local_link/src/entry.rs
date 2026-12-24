//! How a server of a window is found and entered: the file `<port>.json` in a folder of the program's, for the user only,
//! names the window's folder and the two secrets: the key of who connects and the answer of the server.

use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::{os, same, token};

/// A refusal on the loopback interface comes at once.
const CONNECT: Duration = Duration::from_secs(1);
/// How long a connection may take to name the key, from its first byte to its last, and a server to let it in: another
/// program on a dead window's port may never answer.
pub const PATIENCE: Duration = Duration::from_secs(5);

/// What the two sides prove themselves with, both from the file. Without the server's answer, a program of another user on
/// the port of a crashed window would pass for the window.
#[derive(Clone)]
pub struct Keys {
    key: String,
    answer: String,
}

impl Keys {
    pub fn new() -> io::Result<Self> {
        Ok(Self { key: token()?, answer: token()? })
    }
}

/// The file on disk; it goes with the value.
pub struct Entry(PathBuf);

impl Entry {
    pub fn write(dir: &Path, port: u16, folder: &Path, keys: &Keys) -> io::Result<Self> {
        os::private_dir(dir)?;
        remove_dead(dir);
        let path = dir.join(format!("{port}.json"));
        // The port is ours, so a file of that name is what a program that crashed left.
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let folder = std::fs::canonicalize(folder)?;
        let folder = folder.to_str().ok_or_else(|| io::Error::other("the folder's name is not text"))?;
        let mut file = os::private_file(&path)?;
        let entry = Self(path);
        let content = json!({
            "folder": folder, "key": keys.key, "answer": keys.answer, "process": std::process::id(),
        });
        file.write_all(content.to_string().as_bytes())?;
        Ok(entry)
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.0) {
            log::warn!("the file {} stays: {error}", self.0.display());
        }
    }
}

/// A server some window announced.
pub struct Found {
    pub port: u16,
    pub folder: PathBuf,
    /// The process of the window.
    pub process: Option<u32>,
    keys: Keys,
}

impl Found {
    /// Names the key and lets nobody pass for the window who does not know its answer.
    pub fn enter(&self) -> io::Result<TcpStream> {
        let mut stream = connect(self.port)?;
        stream.set_nodelay(true)?;
        stream.write_all(format!("{}\n", self.keys.key).as_bytes())?;
        if !same(&first_line(&stream, self.keys.answer.len())?, self.keys.answer.as_bytes()) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        stream.set_read_timeout(None)?;
        Ok(stream)
    }
}

fn connect(port: u16) -> io::Result<TcpStream> {
    TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), CONNECT)
}

fn port_of(path: &Path) -> Option<u16> {
    path.file_name()?.to_str()?.strip_suffix(".json")?.parse().ok()
}

fn files(dir: &Path) -> impl Iterator<Item = (u16, PathBuf)> {
    let paths = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path());
    paths.filter_map(|path| Some((port_of(&path)?, path)))
}

/// Every announced server whose folder holds `within`.
pub fn found(dir: &Path, within: &Path) -> Vec<Found> {
    let read = |(port, path): (u16, PathBuf)| {
        let content: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let folder = PathBuf::from(content["folder"].as_str()?);
        let secret = |name: &str| content[name].as_str().filter(|secret| !secret.is_empty()).map(String::from);
        let process = content["process"].as_u64().and_then(|process| u32::try_from(process).ok());
        Some(Found { port, folder, process, keys: Keys { key: secret("key")?, answer: secret("answer")? } })
    };
    files(dir).filter_map(read).filter(|found| within.starts_with(&found.folder)).collect()
}

/// Removes what programs that crashed left. A file is written only once its server listens, so a refused port is dead.
fn remove_dead(dir: &Path) {
    for (port, path) in files(dir) {
        if connect(port).is_err_and(|error| error.kind() == io::ErrorKind::ConnectionRefused) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The server's side of `Found::enter`: an error for who does not name the key in time. A web page cannot, its first line
/// is an HTTP request.
pub fn admit(stream: &TcpStream, keys: &Keys) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(PATIENCE))?;
    if !same(&first_line(stream, keys.key.len())?, keys.key.as_bytes()) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    stream.set_read_timeout(None)?;
    let mut stream = stream;
    stream.write_all(format!("{}\n", keys.answer).as_bytes())
}

/// The first line without its end, read byte by byte within `PATIENCE`, so that nothing after it is taken.
fn first_line(mut stream: &TcpStream, longest: usize) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + PATIENCE;
    let mut line = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        if byte[0] == b'\n' {
            return Ok(line);
        }
        if line.len() == longest {
            return Err(io::ErrorKind::InvalidData.into());
        }
        line.push(byte[0]);
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, TcpListener};

    use super::*;

    // Breaks (security): a program that does not know the key, or names none, is let in.
    #[test]
    fn only_the_key_is_let_in() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let keys = Keys { key: "key".into(), answer: "answer".into() };
        for (line, let_in) in
            [("key\n", true), ("kez\n", false), ("\n", false), ("ke\n", false), ("GET / HTTP/1.1\n", false)]
        {
            let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            client.write_all(line.as_bytes()).unwrap();
            let (server, _) = listener.accept().unwrap();
            assert_eq!(admit(&server, &keys).is_ok(), let_in, "{line:?}");
        }
    }
}
