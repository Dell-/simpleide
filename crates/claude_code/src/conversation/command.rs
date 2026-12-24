//! Commands Claude proposes: shell code blocks and the commands of shell tool calls, with their exact text.

use crate::record::Span;

/// Fence languages that are a shell: a block of any other language is source code, never offered to run.
const SHELLS: &[&str] = &["bash", "sh", "shell", "zsh"];

/// Where a command came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandSource {
    /// A fenced code block of a reply whose language is a shell (`bash`).
    Block,
    /// The command of a shell tool call (`Bash`): its whole text, not cut like a tool line's target.
    ToolCall,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The text between the fences (without the line break before the closing fence), or the tool input's command:
    /// newlines and trailing spaces kept.
    pub text: String,
    pub source: CommandSource,
    /// The line the command is in.
    pub span: Span,
}

/// The texts of the shell blocks of Markdown `text`, in order; empty and blank blocks and a block never closed are left out.
pub(super) fn shell_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut open: Option<(bool, Vec<&str>)> = None;
    for line in text.split('\n') {
        let fence = line.trim().strip_prefix("```");
        open = match (open, fence) {
            (None, Some(language)) => Some((SHELLS.contains(&language.trim()), Vec::new())),
            (Some((shell, body)), Some(_)) => {
                if shell && !body.iter().all(|line| line.trim().is_empty()) {
                    blocks.push(body.join("\n"));
                }
                None
            }
            (Some((shell, mut body)), None) => {
                body.push(line);
                Some((shell, body))
            }
            (None, None) => None,
        };
    }
    blocks
}
