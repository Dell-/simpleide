//! A program's file and how a line of the shell names it.

use std::path::{Path, PathBuf};

use super::System;
use crate::os;

pub(crate) const WINDOWS_ENDINGS: [&str; 3] = [".exe", ".cmd", ".bat"];

/// The file of `program` in `folder`, when a shell would start it from there by its bare name.
pub(crate) fn program_in(system: System, folder: &Path, program: &str) -> Option<PathBuf> {
    if system == System::Windows {
        let files = WINDOWS_ENDINGS.map(|ending| folder.join(format!("{program}{ending}")));
        return files.into_iter().find(|file| file.is_file());
    }
    Some(folder.join(program)).filter(|file| os::is_executable(file))
}

/// Whether a terminal takes `text` as it is: no control character, line or paragraph break, or sign that turns the
/// direction of the text.
pub fn is_typable(text: &str) -> bool {
    !text.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '\u{2028}' | '\u{2029}' | '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            )
    })
}

/// `file` as one word of the system's shell.
pub fn command_of(system: System, file: &Path) -> String {
    let text = file.to_string_lossy();
    // PowerShell needs the call sign before a text in quotes.
    if system == System::Windows {
        // It takes the curly single quotes for quotes too, and each is doubled by itself.
        let is_quote = |c: char| matches!(c, '\'' | '\u{2018}'..='\u{201b}');
        let quoted: String = text.chars().flat_map(|c| std::iter::repeat_n(c, 1 + usize::from(is_quote(c)))).collect();
        return format!("& '{quoted}'");
    }
    let is_plain = text.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
    if is_plain { text.into_owned() } else { format!("'{}'", text.replace('\'', r"'\''")) }
}
