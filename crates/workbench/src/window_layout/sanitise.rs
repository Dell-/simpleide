//! The write side of the limits: the encoder brings any value the public fields admit inside the limits the decoder
//! checks, so what it writes always decodes (a refused file is unreadable as a whole). What does not fit
//! is cut: a label at a character boundary, tabs and nodes past the limits, a split without children.

use super::{
    Focus, MAX_DEPTH, MAX_DIMENSION, MAX_KIND, MAX_LABEL, MAX_NODES, MAX_RESTORE_KEY, MAX_TABS, MAX_TABS_PER_PANEL,
    Node, Panel, Split, Tab, WindowLayout,
};

/// What is left to spend while walking the tree in pre-order.
struct Budget {
    nodes: usize,
    tabs: usize,
}

pub(super) fn within_limits(layout: &WindowLayout) -> WindowLayout {
    let mut budget = Budget { nodes: MAX_NODES, tabs: MAX_TABS };
    let mut clean = WindowLayout {
        width: layout.width.clamp(1, MAX_DIMENSION),
        height: layout.height.clamp(1, MAX_DIMENSION),
        side: layout.side.min(MAX_DIMENSION),
        root: layout.root.as_ref().and_then(|root| node(root, 1, &mut budget)),
        focus: None,
        ..layout.clone()
    };
    clean.focus = layout.focus.filter(|focus| names_a_tab(&clean, *focus));
    clean
}

fn names_a_tab(layout: &WindowLayout, focus: Focus) -> bool {
    layout.panels().nth(focus.panel).is_some_and(|panel| focus.tab < panel.tabs.len())
}

fn node(source: &Node, depth: usize, budget: &mut Budget) -> Option<Node> {
    if budget.nodes == 0 {
        return None;
    }
    budget.nodes -= 1;
    match source {
        Node::Panel(panel) => Some(Node::Panel(panel_within_limits(panel, budget))),
        Node::Split(split) if depth >= MAX_DEPTH => {
            // Too deep for another level: the first panel below stands for the split.
            first_panel(split).map(|panel| Node::Panel(panel_within_limits(panel, budget)))
        }
        Node::Split(split) => {
            let children: Vec<Node> =
                split.children.iter().filter_map(|child| node(child, depth + 1, budget)).collect();
            if children.is_empty() {
                return None;
            }
            Some(Node::Split(Split { children, ..split.clone() }))
        }
    }
}

fn first_panel(split: &Split) -> Option<&Panel> {
    let mut stack: Vec<&Node> = split.children.iter().rev().collect();
    while let Some(next) = stack.pop() {
        match next {
            Node::Panel(panel) => return Some(panel),
            Node::Split(inner) => stack.extend(inner.children.iter().rev()),
        }
    }
    None
}

fn panel_within_limits(source: &Panel, budget: &mut Budget) -> Panel {
    let allowed = MAX_TABS_PER_PANEL.min(budget.tabs);
    budget.tabs -= source.tabs.len().min(allowed);
    let mut tabs: Vec<Tab> = source.tabs.iter().take(allowed).map(tab_within_limits).collect();
    let mut active = source.active.min(source.tabs.len().saturating_sub(1));
    if active >= allowed && allowed > 0 {
        // The active tab is kept: it takes the last kept place.
        tabs[allowed - 1] = tab_within_limits(&source.tabs[active]);
        active = allowed - 1;
    }
    Panel { kind: kind_within_limits(&source.kind), tabs, active, ..source.clone() }
}

fn tab_within_limits(source: &Tab) -> Tab {
    let mut label: String = source.label.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect();
    let mut end = label.len().min(MAX_LABEL);
    while !label.is_char_boundary(end) {
        end -= 1;
    }
    label.truncate(end);
    let restore = source.restore.clone().filter(|key| key.len() <= MAX_RESTORE_KEY);
    Tab { label, restore, ..source.clone() }
}

/// A kind id of `[a-z][a-z0-9-]*`, at most 32 characters: anything else becomes `-`, a missing letter is added.
fn kind_within_limits(kind: &str) -> String {
    let mut clean: String = kind
        .chars()
        .map(|ch| if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' { ch } else { '-' })
        .collect();
    if !clean.starts_with(|first: char| first.is_ascii_lowercase()) {
        clean.insert(0, 'x');
    }
    clean.truncate(MAX_KIND);
    clean
}
