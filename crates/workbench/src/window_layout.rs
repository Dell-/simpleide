//! The window layout's value and its one text encoding. Pure: no file, no window, no GPUI.
//!
//! The body is the lines from `window` to the end; the `.side` store and the window record put their own header
//! (comment, `format`, record keys) around it. Unknown keys stay with the known line they follow. The value
//! knows kinds only as text and has no field that names a program, a command or a path.

mod decode;
mod encode;
mod sanitise;
mod shares;

use crate::keyvalue::Line;

/// The comment that opens `.side/layout` (the store's, not the body's).
#[allow(dead_code)] // the mapping to `side::Document` uses it
pub(crate) const HEADER_COMMENT: &str = "# simple-ide: this project's window layout";

/// The keys the layout owns; any other key is an unknown line carried with the line it follows. Not `restore`.
pub(crate) const OWNED_KEYS: [&str; 9] =
    ["window", "maximized", "side", "split", "panel", "hidden", "tab", "active", "focus"];

/// Every split's children share this many parts.
pub const SHARE_TOTAL: u32 = 10_000;
/// Deepest nesting of the work-area tree (the root is depth 1).
pub const MAX_DEPTH: usize = 32;
/// Splits and panels in all.
pub const MAX_NODES: usize = 512;
/// Tabs in one panel.
pub const MAX_TABS_PER_PANEL: usize = 64;
/// Tabs in all.
pub const MAX_TABS: usize = 256;
/// Bytes of a tab label.
pub const MAX_LABEL: usize = 128;
/// Bytes of a kind id.
pub const MAX_KIND: usize = 32;
/// Largest window width, window height and side width.
pub const MAX_DIMENSION: u32 = 65_535;
/// Bytes of a restore key.
pub const MAX_RESTORE_KEY: usize = 256;
/// Unknown lines in all.
pub const MAX_UNKNOWN_LINES: usize = 1024;
/// Bytes of one unknown line (key and value).
pub const MAX_UNKNOWN_LINE: usize = 4096;

/// Which store the value is written for: `.side/layout` holds no restore key, the window record does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// `.side/layout`: no `restore` line, ever.
    Project,
    /// The window record's last block: each tab line is followed by its `restore` line when it has a key.
    Record,
}

/// A line of a newer build's, kept as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownLine {
    /// The key.
    pub(crate) key: String,
    /// The unescaped value, raw bytes.
    pub(crate) value: Vec<u8>,
}

/// The way a split lays out its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Side by side.
    Row,
    /// One above the other.
    Column,
}

/// The layout as plain values.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowLayout {
    /// Restore width in logical pixels.
    pub width: u32,
    /// Restore height in logical pixels.
    pub height: u32,
    /// Whether the window is maximised.
    pub maximized: bool,
    /// The side view's width.
    pub side: u32,
    /// The work area; none when the layout has no panel.
    pub root: Option<Node>,
    /// The focused panel (0-based, pre-order) and tab; none when nothing is focused.
    pub focus: Option<Focus>,
    /// Unknown lines after `window`.
    pub window_unknown: Vec<UnknownLine>,
    /// Unknown lines after `maximized`.
    pub maximized_unknown: Vec<UnknownLine>,
    /// Unknown lines after `side`.
    pub side_unknown: Vec<UnknownLine>,
    /// Unknown lines after `focus` (the end of the body, also when `focus` itself is none).
    pub focus_unknown: Vec<UnknownLine>,
}

/// A node of the work-area tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// Children in a row or a column.
    Split(Split),
    /// A panel with tabs.
    Panel(Panel),
}

impl Node {
    /// The node's share of its split out of [`SHARE_TOTAL`].
    pub fn share(&self) -> u32 {
        match self {
            Node::Split(split) => split.share,
            Node::Panel(panel) => panel.share,
        }
    }
}

/// A split with at least one child.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    /// Row or column.
    pub axis: Axis,
    /// Share of the parent split; the root's is [`SHARE_TOTAL`].
    pub share: u32,
    /// The children in order.
    pub children: Vec<Node>,
    /// Unknown lines after the `split` line.
    pub unknown: Vec<UnknownLine>,
}

/// A panel of one kind with its tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    /// The kind id as text (`[a-z][a-z0-9-]*`); a kind nobody registered is kept as it is.
    pub kind: String,
    /// Share of the parent split.
    pub share: u32,
    /// Whether the panel is hidden.
    pub hidden: bool,
    /// The tabs in order.
    pub tabs: Vec<Tab>,
    /// The active tab; meaningful when the panel has a tab.
    pub active: usize,
    /// Unknown lines after the `panel` line.
    pub unknown: Vec<UnknownLine>,
    /// Unknown lines after the `hidden` line (written only while the panel is hidden).
    pub hidden_unknown: Vec<UnknownLine>,
    /// Unknown lines after the `active` line.
    pub active_unknown: Vec<UnknownLine>,
}

/// A tab: a label and, in the record only, the key its item restores from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    /// The label: at most [`MAX_LABEL`] bytes, no control character.
    pub label: String,
    /// The restore key (Record form only).
    pub restore: Option<Vec<u8>>,
    /// Unknown lines after the `tab` line.
    pub unknown: Vec<UnknownLine>,
    /// Unknown lines after the `restore` line.
    pub restore_unknown: Vec<UnknownLine>,
}

/// The focused tab of the focused panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    /// The panel's 0-based pre-order number.
    pub panel: usize,
    /// The tab's 0-based index.
    pub tab: usize,
}

/// A body that cannot be read as a layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutError {
    /// 1-based within the lines given; the caller adds its own offset.
    pub line: usize,
    /// What is wrong, for the notice.
    pub reason: String,
}

impl WindowLayout {
    /// The panels in pre-order (the numbering of `focus`).
    pub fn panels(&self) -> impl Iterator<Item = &Panel> {
        let mut stack: Vec<&Node> = self.root.iter().collect();
        std::iter::from_fn(move || {
            while let Some(node) = stack.pop() {
                match node {
                    Node::Split(split) => stack.extend(split.children.iter().rev()),
                    Node::Panel(panel) => return Some(panel),
                }
            }
            None
        })
    }

    /// A copy without restore keys (what `.side/layout` may hold).
    pub fn for_project(&self) -> WindowLayout {
        let mut copy = self.clone();
        if let Some(root) = &mut copy.root {
            visit_panels(root, &mut |panel| {
                for tab in &mut panel.tabs {
                    tab.restore = None;
                    tab.unknown.append(&mut tab.restore_unknown);
                }
                false
            });
        }
        copy
    }

    /// Show or hide the panel with this 0-based pre-order panel number (the numbering of `focus`). A number past
    /// the last panel changes nothing. Un-hiding moves the `hidden` line's unknown lines to the `panel` line.
    pub fn set_panel_hidden(&mut self, panel: usize, hidden: bool) {
        let Some(root) = &mut self.root else { return };
        let mut number = 0;
        visit_panels(root, &mut |found| {
            if number != panel {
                number += 1;
                return false;
            }
            found.hidden = hidden;
            if !hidden {
                found.unknown.append(&mut found.hidden_unknown);
            }
            true
        });
    }
}

/// Visit the panels in pre-order until `visit` returns true (recursion depth is the tree's, at most [`MAX_DEPTH`]
/// for a decoded value).
fn visit_panels(node: &mut Node, visit: &mut impl FnMut(&mut Panel) -> bool) -> bool {
    match node {
        Node::Panel(panel) => visit(panel),
        Node::Split(split) => split.children.iter_mut().any(|child| visit_panels(child, visit)),
    }
}

/// The body alone: from the `window` line to the end, no comment, no `format` line.
pub fn encode_body_bytes(layout: &WindowLayout, form: Form) -> Vec<u8> {
    crate::keyvalue::encode(&encode_body(layout, form))
}

/// Read the body alone from exactly the bytes given; a first line that is not `window` is an error.
pub fn decode_body_bytes(bytes: &[u8], form: Form) -> Result<WindowLayout, LayoutError> {
    let lines = crate::keyvalue::decode(bytes)
        .map_err(|unreadable| LayoutError { line: unreadable.line, reason: "unreadable line".to_string() })?;
    decode_body(&lines, form)
}

/// The body as lines (the Line pair is `pub(crate)`: `keyvalue` stays private).
pub(crate) fn encode_body(layout: &WindowLayout, form: Form) -> Vec<Line> {
    encode::encode(layout, form)
}

/// Read the body from the lines given.
pub(crate) fn decode_body(lines: &[Line], form: Form) -> Result<WindowLayout, LayoutError> {
    decode::decode(lines, form)
}

#[cfg(test)]
mod window_layout_hostile_tests;
#[cfg(test)]
mod window_layout_shares_tests;
#[cfg(test)]
mod window_layout_test_support;
#[cfg(test)]
mod window_layout_tests;
#[cfg(test)]
mod window_layout_unknown_tests;
