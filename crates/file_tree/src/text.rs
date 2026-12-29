//! The tree's words (AR-6).

use crate::ops::Lack;

/// The tree area of an empty open folder.
pub const EMPTY_FOLDER: [&str; 2] = ["This folder is empty.", "Files you create in the terminal appear here."];

/// `[feature, cannot, lacks, kept]` of the notice that says `lack`.
pub fn not_built(lack: Lack) -> [&'static str; 4] {
    match lack {
        Lack::Trash => {
            ["Trash", "delete or replace", "cannot use the Recycle Bin", "Nothing was deleted or replaced."]
        }
        Lack::LinkCopy => {
            ["Copying a link", "paste a symbolic link", "cannot copy such links", "The copy stopped at the link."]
        }
    }
}

/// The loading text, with the count as "4,210".
pub fn reading_folder(count: usize) -> String {
    let digits = count.to_string();
    let mut grouped = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let unit = if count == 1 { "entry" } else { "entries" };
    format!("Reading folder… {grouped} {unit}")
}

/// The tooltip of a link row.
pub fn link_tooltip(target: &str) -> String {
    format!("Link to {target}")
}

/// The tooltip of a broken link row.
pub fn broken_link_tooltip(target: &str) -> String {
    format!("Broken link: {target} (target does not exist)")
}

/// The one row below an expanded folder that cannot be read.
pub fn cannot_read(kind: std::io::ErrorKind) -> String {
    format!("Cannot read: {}", io_reason(kind))
}

/// The row below an expanded folder, or the line in the tree, that holds hidden entries only.
pub fn only_hidden(count: usize) -> String {
    format!("{count} hidden {}", if count == 1 { "entry" } else { "entries" })
}

/// The kind's text in lower case; `workbench` has the same line for the frame's own notices (AR-1: a shared home
/// would need a workspace dependency for one line).
fn io_reason(kind: std::io::ErrorKind) -> String {
    kind.to_string().to_lowercase()
}
