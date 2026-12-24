//! What the links with programs of the same user share: the key a program proves itself with, and the
//! files only the user can read.

use std::io;
use std::net::{SocketAddr, TcpStream};
use std::thread;
use std::time::Duration;

pub mod entry;
pub mod os;
#[cfg(test)]
mod os_tests;

/// 128 random bits in hex: only who can read the file it is written to knows it.
pub fn token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// `==` whose time does not tell how much of the token was right.
pub fn same(given: &[u8], token: &[u8]) -> bool {
    given.len() == token.len() && given.iter().zip(token).fold(0, |differs, (a, b)| differs | (a ^ b)) == 0
}

/// Makes the thread that waits for connections at `address` look around once more, so that it can end. Tried again a few
/// times: a program out of descriptors would keep the thread and the port until it exits.
pub fn wake(address: SocketAddr) {
    for _ in 0..5 {
        if TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    log::warn!("the port {address} stays open until the program ends");
}
