//! The installation key and the signatures made with it.

use super::{KEY_FILE, from_hex, lock, to_hex};
use crate::places::Places;
use crate::private_file::{move_aside, write_file};
use crate::side::{Found, Kind, SideError, write_error};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// It has no `Debug`, so that it reaches no log.
pub(super) struct Key([u8; 32]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Signature(pub(super) [u8; 16]);

/// What is signed; a signature of one kind never passes for another.
#[derive(Clone, Copy)]
pub(super) enum Message<'a> {
    /// A file that the app reads.
    Concern { concern: &'a str, found: Found<'a> },
    /// Anything else in `.side`: `content` is its bytes or its link's target.
    Other { kind: Kind, path: &'a Path, content: &'a [u8] },
}

fn key_file(places: &Places) -> PathBuf {
    places.state().join(KEY_FILE)
}

/// The key, made under the lock when it is missing; a damaged one is set aside first.
pub(super) fn make(places: &Places) -> Result<Key, SideError> {
    if let Ok(key) = load(places) {
        return Ok(key);
    }
    let _lock = lock(places)?;
    let file = key_file(places);
    // Looked at again: another window may have made it while this one waited.
    match load(places) {
        Err(SideError::Read { kind: io::ErrorKind::NotFound, .. }) => {}
        Err(SideError::Format { reason, .. }) => {
            let kept = move_aside(&file).map_err(|error| write_error(&file, &error))?;
            eprintln!("simple-ide: {}: {reason}; kept as {}, a new key is made", file.display(), kept.display());
        }
        found => return found,
    }
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|error| write_error(&file, &io::Error::other(error)))?;
    write_file(&file, to_hex(&key)).map_err(|error| write_error(&file, &error))?;
    Ok(Key(key))
}

/// The key as it is on the disk; it makes none.
pub(super) fn load(places: &Places) -> Result<Key, SideError> {
    let path = key_file(places);
    match fs::read(&path) {
        // The reason never quotes the file: what is damaged may be nearly the key.
        Ok(text) => from_hex(&text).map(Key).ok_or_else(|| {
            let reason = "it is not an installation key".to_string();
            SideError::Format { path, line: 0, reason }
        }),
        Err(error) => Err(SideError::Read { path, kind: error.kind() }),
    }
}

impl Key {
    pub(super) fn sign(&self, message: Message) -> Signature {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.0).expect("HMAC takes a key of any length");
        // No concern, kind or path holds a zero byte, so the parts cannot run into one another.
        let mut part = |bytes: &[u8]| {
            mac.update(bytes);
            mac.update(&[0]);
        };
        match message {
            Message::Concern { concern, found } => {
                part(b"concern");
                part(concern.as_bytes());
                match found {
                    Found::Lines(bytes) => {
                        part(b"lines");
                        part(&with_lf(bytes));
                    }
                    Found::Unreadable(bytes) => {
                        part(b"unreadable");
                        part(&with_lf(bytes));
                    }
                    Found::NoBytes(reason) => {
                        part(b"no bytes");
                        part(reason.as_bytes());
                    }
                }
            }
            Message::Other { kind, path, content } => {
                part(b"other");
                part(match kind {
                    Kind::File => b"file",
                    Kind::Link => b"link",
                    Kind::Pipe => b"pipe",
                    Kind::Socket => b"socket",
                    Kind::Device => b"device",
                });
                part(path.as_os_str().as_encoded_bytes());
                part(content);
            }
        }
        let mut signature = [0; 16];
        signature.copy_from_slice(&mac.finalize().into_bytes()[..16]);
        Signature(signature)
    }
}

/// CRLF read as LF: a checkout changes the line endings, not the settings.
fn with_lf(bytes: &[u8]) -> Vec<u8> {
    let cr_of_crlf = |at: usize| bytes[at] == b'\r' && bytes.get(at + 1) == Some(&b'\n');
    (0..bytes.len()).filter(|&at| !cr_of_crlf(at)).map(|at| bytes[at]).collect()
}
