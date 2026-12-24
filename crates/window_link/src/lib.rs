//! `simple-ide <file>` hands the file to the window that has its project open. Each window with a folder
//! listens on the loopback interface as the /ide link does; its one thread sleeps until a file comes.

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use local_link::entry::{Entry, Keys, PATIENCE, admit, found};

/// The folder in the program's own one where the windows announce themselves.
pub const FOLDER: &str = "windows";
const LONGEST_PATH: u64 = 64 * 1024;
const TAKEN: &[u8] = b"taken\n";

/// The listener of one open folder; dropping it ends it.
pub struct Listener {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    entry: Option<Entry>,
}

impl Listener {
    /// `on_file` hears each file, on the listener's thread. Blocking (files).
    pub fn start(dir: &Path, folder: &Path, on_file: impl Fn(PathBuf) + Send + 'static) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let keys = Keys::new()?;
        let entry = Entry::write(dir, address.port(), folder, &keys)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let ending = stopped.clone();
        thread::Builder::new().name("files".into()).spawn(move || {
            for stream in listener.incoming() {
                if ending.load(Ordering::SeqCst) {
                    return;
                }
                if let Err(error) = stream.and_then(|stream| take(&stream, &keys, &on_file)) {
                    log::debug!("a file was not taken: {error}");
                    // Out of descriptors, for one: the next try would fail at once.
                    thread::sleep(std::time::Duration::from_millis(100));
                }
            }
        })?;
        Ok(Self { address, stopped, entry: Some(entry) })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.entry.take();
        self.stopped.store(true, Ordering::SeqCst);
        local_link::wake(self.address);
    }
}

fn take(stream: &TcpStream, keys: &Keys, on_file: &impl Fn(PathBuf)) -> io::Result<()> {
    admit(stream, keys)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    let mut path = Vec::new();
    BufReader::new(stream).take(LONGEST_PATH).read_until(0, &mut path)?;
    let path = path.strip_suffix(&[0]).and_then(|path| std::str::from_utf8(path).ok());
    let path = path.map(PathBuf::from).filter(|path| path.is_absolute()).ok_or(io::ErrorKind::InvalidData)?;
    on_file(path);
    let mut stream = stream;
    stream.write_all(TAKEN)
}

/// Whether a window took the file: the one with the closest folder above it. `file` has its real name (`canonicalize`).
pub fn open(dir: &Path, file: &Path) -> bool {
    let Some(name) = file.to_str() else { return false };
    let mut windows = found(dir, file);
    windows.sort_by_key(|window| std::cmp::Reverse(window.folder.components().count()));
    windows.iter().any(|window| {
        let give = || {
            let mut stream = window.enter()?;
            stream.set_read_timeout(Some(PATIENCE))?;
            stream.write_all(name.as_bytes())?;
            stream.write_all(&[0])?;
            let mut answer = [0; TAKEN.len()];
            stream.read_exact(&mut answer)?;
            Ok::<_, io::Error>(answer == TAKEN)
        };
        give().unwrap_or(false)
    })
}
