//! The terminals' helper, `simple-ide-terminal-host`: the host of one window's shells, with no window code.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use terminal::host::{self, HELPER_NAME, HostConfig};

/// How long after a stop signal the helper ends itself. The host's own end takes at most 2.5 s, and whoever sends the
/// signal waits 4 s before it says that the helper cannot be ended.
const HARD_END: Duration = Duration::from_secs(3);

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [option] if option == "--version" => {
            println!("{HELPER_NAME} {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        [option, runtime] if option == "--runtime" => serve(runtime.into()),
        _ => {
            eprintln!("usage: {HELPER_NAME} --version | --runtime <dir>");
            ExitCode::from(2)
        }
    }
}

fn serve(runtime: PathBuf) -> ExitCode {
    // SAFETY: this program has one thread here and has opened nothing of its own.
    unsafe { host::close_inherited_descriptors() };
    host::raise_open_files();
    let config = HostConfig::new(runtime);
    // Before `run`: the handlers are in place before the socket exists.
    let served = host::stop_on_signals(&config.stop, Some(HARD_END))
        .map_err(|error| error.to_string())
        .and_then(|()| host::run(config).map_err(|error| error.to_string()));
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("{HELPER_NAME}: {reason}");
            ExitCode::FAILURE
        }
    }
}
