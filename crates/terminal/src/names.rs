//! The names of the terminal tabs: the shell's file name and the smallest number no open tab uses.

use std::borrow::Cow;
use std::path::Path;

/// The names of the open terminals.
#[derive(Debug, Default)]
pub struct TerminalNames {
    used: Vec<String>,
}

impl TerminalNames {
    pub fn new() -> Self {
        Self::default()
    }

    /// The name of a new terminal running `shell`, e.g. "bash 1"; it stays taken until `release`.
    pub fn take(&mut self, shell: &str) -> String {
        self.take_besides(shell, &[])
    }

    /// As `take`, leaving the names in `kept` free.
    pub fn take_besides(&mut self, shell: &str, kept: &[String]) -> String {
        let program = program(shell);
        let name = (1..)
            .map(|number| format!("{program} {number}"))
            .find(|name| !self.used.contains(name) && !kept.contains(name))
            .expect("an unbounded range has a free number");
        self.used.push(name.clone());
        name
    }

    /// Takes `name` itself, the one a kept terminal had; false when an open terminal has it.
    pub fn claim(&mut self, name: &str) -> bool {
        let free = !self.used.iter().any(|used| used == name);
        if free {
            self.used.push(name.to_string());
        }
        free
    }

    /// Whether `name` is one `take` gives for `shell`.
    pub fn is_own(name: &str, shell: &str) -> bool {
        let number = name.strip_prefix(&*program(shell)).and_then(|rest| rest.strip_prefix(' '));
        number.is_some_and(|number| !number.starts_with(['0', '+']) && number.parse::<usize>().is_ok())
    }

    /// The terminal called `name` is closed: its number is free again.
    pub fn release(&mut self, name: &str) {
        self.used.retain(|used| used != name);
    }
}

/// Without a last ".exe", as the questions name a running program.
fn program(shell: &str) -> Cow<'_, str> {
    let path = Path::new(shell);
    let windows_program = path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("exe"));
    let name = if windows_program { path.file_stem() } else { path.file_name() };
    name.map_or(shell.into(), |name| name.to_string_lossy())
}
