// Windows opens a console window for any other program. A debug build keeps it, for its messages.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use workbench::CommandLine;
use workbench::command_line::parse;

fn main() {
    match parse(std::env::args_os().skip(1)) {
        CommandLine::Version => {
            let version = update::Version::parse(env!("CARGO_PKG_VERSION")).expect("the package version is x.y.z");
            println!("{}", update::version_line(&version));
        }
        CommandLine::Keeps => {
            let components = simple_ide::COMPONENTS.iter();
            let mut kept: Vec<_> = components.filter_map(|component| Some((component.id, component.keeps?))).collect();
            kept.sort_unstable();
            for (id, version) in kept {
                println!("{id} {version}");
            }
        }
        CommandLine::Open { folder, restart_file } => simple_ide::run(folder, restart_file),
        // Ends the process: the thread that reads the agent's lines may still wait for one.
        CommandLine::Mcp => std::process::exit(match simple_ide::mcp() {
            Ok(()) => 0,
            Err(message) => {
                eprintln!("simple-ide: {message}");
                1
            }
        }),
        CommandLine::Invalid(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    }
}
