//! The coding agents that work in a terminal and are installed in the system.

use std::ffi::OsString;

/// Each agent's program and name, in the order they are offered.
const KNOWN: [(&str, &str); 9] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("gemini", "Gemini CLI"),
    ("copilot", "GitHub Copilot"),
    ("cursor-agent", "Cursor"),
    ("opencode", "OpenCode"),
    ("qwen", "Qwen Code"),
    ("amp", "Amp"),
    ("aider", "Aider"),
];

pub(crate) struct Agent {
    pub(crate) name: &'static str,
    /// What starts it in a shell.
    pub(crate) command: String,
}

/// Looks on the disk, so not on the UI thread.
pub(crate) fn installed(var: impl Fn(&str) -> Option<OsString>) -> Vec<Agent> {
    let commands = terminal::lookup::commands(&KNOWN.map(|(program, _)| program), var);
    let agents = KNOWN.iter().zip(commands);
    agents.filter_map(|((_, name), command)| Some(Agent { name, command: command? })).collect()
}
