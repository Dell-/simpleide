//! The lock file `/ide` finds the program by: `<port>.lock` in Claude Code's `ide` folder.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde_json::json;

use local_link::os;

/// The name `/ide` lists.
const NAME: &str = "Simple IDE";

/// The lock file on disk; it goes with the value, unless another link of the port has written it since.
pub(crate) struct Lock {
    path: PathBuf,
    content: String,
}

impl Lock {
    pub(crate) fn write(dir: &Path, port: u16, folder: &Path, token: &str) -> io::Result<Self> {
        os::private_dir(dir)?;
        let path = dir.join(format!("{port}.lock"));
        // The port is ours, so a file of that name is what a program that crashed left.
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        // Claude Code compares its own working directory, which has no links in it.
        let mut folders = vec![folder.to_path_buf()];
        folders.extend(std::fs::canonicalize(folder).ok().filter(|real| real != folder));
        let content = json!({
            "pid": std::process::id(),
            "workspaceFolders": folders.iter().map(|folder| folder.to_string_lossy()).collect::<Vec<_>>(),
            "ideName": NAME,
            "transport": "ws",
            "runningInWindows": os::WINDOWS,
            "authToken": token,
        })
        .to_string();
        let mut file = os::private_file(&path)?;
        if let Err(error) = file.write_all(content.as_bytes()) {
            // Cut, it would not count as this link's own at a drop.
            if let Err(error) = std::fs::remove_file(&path) {
                log::warn!("the lock file {} stays: {error}", path.display());
            }
            return Err(error);
        }
        Ok(Self { path, content })
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if std::fs::read_to_string(&self.path).is_ok_and(|content| content != self.content) {
            return;
        }
        if let Err(error) = std::fs::remove_file(&self.path) {
            log::warn!("the lock file {} stays: {error}", self.path.display());
        }
    }
}
