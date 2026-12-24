//! `simple-ide mcp`, the program an agent starts: it passes lines between the agent and the window of its folder.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::path::Path;
use std::thread;
use std::time::Duration;

use local_link::entry::found;

use crate::several;

/// Connects the agent to the window whose folder holds `within` and returns when either side ends. When several windows do,
/// the one of the process `inside`, in whose terminal the agent runs, is taken, and without it
/// the user chooses one once a tool is called; a call waits `wait` for that, by default 50 s.
/// `dir` is where the windows announce themselves. The error is for the user, who sees it in the agent's list of servers.
/// `input` may still be waited for on another thread afterwards: the process should end.
pub fn bridge(
    dir: &Path,
    within: &Path,
    inside: Option<u32>,
    input: impl Read + Send + 'static,
    output: &mut impl Write,
    wait: Option<Duration>,
) -> Result<(), String> {
    let within = std::fs::canonicalize(within).map_err(|error| format!("{}: {error}", within.display()))?;
    let found = found(dir, &within);
    let own = found.iter().filter(|found| inside.is_some() && found.process == inside).find_map(|own| own.enter().ok());
    let mut windows = match own {
        Some(own) => vec![own],
        None => found.iter().filter_map(|found| found.enter().ok()).collect(),
    };
    if windows.len() > 1 {
        return several::pass(windows, input, output, wait).map_err(|error| error.to_string());
    }
    let window = windows.pop().ok_or_else(|| {
        let folder = within.display();
        format!("no Simple IDE window with agent tools switched on has {folder} open")
    })?;
    let sending = window.try_clone().map_err(|error| error.to_string())?;
    thread::spawn(move || {
        let _ = pass(input, &mut &sending);
        // An agent that ends its input leaves: the window ends the connection and gives no more answers.
        let _ = sending.shutdown(Shutdown::Write);
    });
    pass(&window, output).map_err(|error| error.to_string())
}

/// Copies until the end, each piece at once.
fn pass(mut from: impl Read, to: &mut impl Write) -> io::Result<()> {
    let mut buffer = [0; 16 * 1024];
    loop {
        match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(read) => {
                to.write_all(&buffer[..read])?;
                to.flush()?;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}
