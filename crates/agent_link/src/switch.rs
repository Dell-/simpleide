//! Whether the user switched the tools on: a file in the folder of the servers, there or not.

use std::io;
use std::path::Path;

use local_link::os;

const NAME: &str = "on";

pub fn is_on(dir: &Path) -> bool {
    dir.join(NAME).is_file()
}

/// Kept until the next call.
pub fn set(dir: &Path, on: bool) -> io::Result<()> {
    os::private_dir(dir)?;
    let path = dir.join(NAME);
    let done = if on { os::private_file(&path).map(drop) } else { std::fs::remove_file(&path) };
    match done {
        Err(error) if is_on(dir) != on => Err(error),
        _ => Ok(()),
    }
}
