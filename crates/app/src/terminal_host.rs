//! The terminals' helper, `simple-ide-terminal-host`: the host of one window's shells, with no window code.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use terminal::host::{self, HostConfig};

const NAME: &str = "simple-ide-terminal-host";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [option] if option == "--version" => {
            println!("{NAME} {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        [option, runtime] if option == "--runtime" => serve(runtime.into()),
        _ => {
            eprintln!("usage: {NAME} --version | --runtime <dir>");
            ExitCode::from(2)
        }
    }
}

fn serve(runtime: PathBuf) -> ExitCode {
    let config = HostConfig::new(runtime);
    // Before `run`: the handlers are in place before the socket exists.
    let served = host::stop_on_signals(&config.stop)
        .map_err(|error| error.to_string())
        .and_then(|()| host::run(config).map_err(|error| error.to_string()));
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("{NAME}: {reason}");
            ExitCode::FAILURE
        }
    }
}
