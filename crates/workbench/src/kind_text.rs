//! The words of a file kind in the kind strip and the work area: pure functions, no GPUI.

/// Where a file kind's icon stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconState {
    /// No file is open.
    Absent,
    Hidden,
    /// Shown, not focused.
    Shown,
    Focused,
    /// Absent or hidden with no room for the panel.
    NoRoom,
}

/// The icon's tooltip for a kind named `name` with `open` items in all its panels.
pub fn tooltip(name: &str, state: IconState, open: usize) -> String {
    match state {
        IconState::Absent => format!("{name} - no file is open"),
        IconState::Hidden => format!("Show {name} - {open} open"),
        IconState::Shown => format!("Focus {name}"),
        IconState::Focused => format!("Hide {name}"),
        IconState::NoRoom => format!("Show {name}: not enough room"),
    }
}

/// The last line of the empty state of a file kind that is absent; `tree` says the file tree is on.
pub fn absent_empty_line(tree: bool) -> &'static str {
    if tree {
        "Open a file from the tree, or use the icons in the strip below."
    } else {
        "Or use the icons in the strip below."
    }
}

/// The detail beside "Show {name}" in the empty state for a hidden file kind.
pub fn hidden_empty_count(open: usize) -> String {
    format!("{open} open")
}
