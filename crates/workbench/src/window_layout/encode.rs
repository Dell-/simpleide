//! The value as body lines. The value is first brought inside the limits (`sanitise`), so the text always decodes.

use super::{
    sanitise, shares, Axis, Form, Node, OWNED_KEYS, Panel, SHARE_TOTAL, MAX_UNKNOWN_LINE, MAX_UNKNOWN_LINES,
    UnknownLine, WindowLayout,
};
use crate::keyvalue::Line;

struct Out {
    lines: Vec<Line>,
    unknown_left: usize,
}

pub(super) fn encode(layout: &WindowLayout, form: Form) -> Vec<Line> {
    let layout = sanitise::within_limits(layout);
    let mut out = Out { lines: Vec::new(), unknown_left: MAX_UNKNOWN_LINES };
    out.known("window", format!("{} {}", layout.width, layout.height), &layout.window_unknown);
    out.known("maximized", yes_no(layout.maximized).to_string(), &layout.maximized_unknown);
    out.known("side", layout.side.to_string(), &layout.side_unknown);
    if let Some(root) = &layout.root {
        out.tree(root, form);
    }
    if let Some(focus) = layout.focus {
        out.known("focus", format!("{} {}", focus.panel, focus.tab), &layout.focus_unknown);
    } else {
        out.unknown(&layout.focus_unknown);
    }
    out.lines
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

/// A key the decoder would read back as an unknown line.
fn readable_key(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('#')
        && !key.ends_with(' ')
        && !key.contains(['=', '\n', '\r'])
        && !OWNED_KEYS.contains(&key)
        && key != "restore"
}

impl Out {
    fn known(&mut self, key: &str, value: String, after: &[UnknownLine]) {
        self.lines.push(Line::Pair { key: key.to_string(), value: value.into_bytes() });
        self.unknown(after);
    }

    /// Unknown lines past the limits, or that could not be read back, are not written.
    fn unknown(&mut self, lines: &[UnknownLine]) {
        for line in lines {
            if self.unknown_left == 0 {
                return;
            }
            if line.key.len() + line.value.len() > MAX_UNKNOWN_LINE || !readable_key(&line.key) {
                continue;
            }
            self.unknown_left -= 1;
            self.lines.push(Line::Pair { key: line.key.clone(), value: line.value.clone() });
        }
    }

    /// Pre-order, one line per fact; a split's children are written with their shares rounded as a decode would.
    fn tree(&mut self, root: &Node, form: Form) {
        let mut stack = vec![(root, SHARE_TOTAL)];
        while let Some((current, share)) = stack.pop() {
            match current {
                Node::Split(split) => {
                    let axis = match split.axis {
                        Axis::Row => "row",
                        Axis::Column => "column",
                    };
                    self.known("split", format!("{axis} {share} {}", split.children.len()), &split.unknown);
                    let mut rounded: Vec<u32> = split.children.iter().map(Node::share).collect();
                    shares::round(&mut rounded);
                    stack.extend(split.children.iter().zip(rounded).rev());
                }
                Node::Panel(panel) => self.panel(panel, share, form),
            }
        }
    }

    /// The unknown lines of a line that is not written (`hidden`, `active`) go to the line before it.
    fn panel(&mut self, panel: &Panel, share: u32, form: Form) {
        self.known("panel", format!("{} {share}", panel.kind), &panel.unknown);
        if panel.hidden {
            self.known("hidden", "yes".to_string(), &panel.hidden_unknown);
        } else {
            self.unknown(&panel.hidden_unknown);
        }
        for tab in &panel.tabs {
            self.known("tab", tab.label.clone(), &tab.unknown);
            if let (Some(key), Form::Record) = (&tab.restore, form) {
                self.lines.push(Line::Pair { key: "restore".to_string(), value: key.clone() });
            }
            self.unknown(&tab.restore_unknown);
        }
        if panel.tabs.is_empty() {
            self.unknown(&panel.active_unknown);
        } else {
            self.known("active", panel.active.to_string(), &panel.active_unknown);
        }
    }
}
