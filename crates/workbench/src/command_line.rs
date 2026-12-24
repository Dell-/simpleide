//! The command line of the app: `--version`, `--restart-file <path>` and at most one folder; or `mcp`
//! alone, which an agent starts.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandLine {
    Version,
    /// `--keeps`: what the components of this build keep alive across an update.
    Keeps,
    /// Pass an agent's messages on to the window of its folder.
    Mcp,
    Open {
        folder: Option<OsString>,
        restart_file: Option<PathBuf>,
    },
    /// The message for the terminal: what is wrong and the usage line; the process exits with 2.
    Invalid(String),
}

const USAGE: &str = "usage: simple-ide [--version] [--restart-file <path>] [<folder>]\n       simple-ide mcp";

pub fn parse(args: impl IntoIterator<Item = OsString>) -> CommandLine {
    let mut args = args.into_iter().peekable();
    // A folder of that name is opened as `./mcp`.
    if args.next_if(|first| first == "mcp").is_some() {
        return if args.next().is_none() { CommandLine::Mcp } else { invalid("mcp takes no arguments") };
    }
    let mut folder = None;
    let mut restart_file = None;
    while let Some(arg) = args.next() {
        if arg == "--version" {
            return CommandLine::Version;
        }
        if arg == "--keeps" {
            return CommandLine::Keeps;
        }
        if arg == "--restart-file" {
            let Some(path) = args.next() else {
                return invalid("--restart-file needs a path");
            };
            restart_file = Some(PathBuf::from(path));
        } else if arg.to_string_lossy().starts_with("--") {
            return invalid(&format!("unknown option {}", arg.to_string_lossy()));
        } else if folder.is_some() {
            return invalid(&format!("more than one folder: {}", arg.to_string_lossy()));
        } else {
            folder = Some(arg);
        }
    }
    CommandLine::Open { folder, restart_file }
}

fn invalid(problem: &str) -> CommandLine {
    CommandLine::Invalid(format!("simple-ide: {problem}\n{USAGE}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> CommandLine {
        parse(list.iter().map(OsString::from))
    }

    fn open(folder: Option<&str>, restart_file: Option<&str>) -> CommandLine {
        CommandLine::Open { folder: folder.map(OsString::from), restart_file: restart_file.map(PathBuf::from) }
    }

    fn invalid(command: CommandLine) -> String {
        match command {
            CommandLine::Invalid(message) => message,
            other => panic!("expected Invalid, got {other:?}"),
        }
    }

    #[test]
    fn no_arguments_open_a_window_without_a_folder() {
        assert_eq!(args(&[]), open(None, None));
    }

    #[test]
    fn one_argument_is_the_folder() {
        assert_eq!(args(&["proj"]), open(Some("proj"), None));
    }

    #[test]
    fn version_asks_for_the_version() {
        assert_eq!(args(&["--version"]), CommandLine::Version);
    }

    // Breaks (bug): an agent's `simple-ide mcp` opens a window; or a folder named `mcp` can no longer be opened.
    #[test]
    fn mcp_alone_is_the_agents_bridge() {
        assert_eq!(args(&["mcp"]), CommandLine::Mcp);
        assert!(invalid(args(&["mcp", "proj"])).contains("mcp"));
        assert_eq!(args(&["./mcp"]), open(Some("./mcp"), None));
    }

    #[test]
    fn the_restart_file_comes_before_the_folder() {
        assert_eq!(args(&["--restart-file", "r.json", "proj"]), open(Some("proj"), Some("r.json")));
        assert_eq!(args(&["--restart-file", "r.json"]), open(None, Some("r.json")));
    }

    #[test]
    fn a_restart_file_option_without_its_path_is_an_error() {
        assert!(invalid(args(&["--restart-file"])).contains("--restart-file"));
    }

    #[test]
    fn an_unknown_option_is_an_error_with_the_usage_line() {
        let message = invalid(args(&["--bogus"]));
        assert!(message.contains("--bogus"), "{message}");
        assert!(message.contains("usage: simple-ide [--version] [--restart-file <path>] [<folder>]"), "{message}");
    }

    #[test]
    fn a_second_folder_is_an_error() {
        assert!(invalid(args(&["one", "two"])).contains("two"));
    }
}
