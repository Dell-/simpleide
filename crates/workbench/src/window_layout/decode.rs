//! The body lines as a value. Iterative and bounded: hostile text ends in an error, never in deep recursion or an
//! unbounded allocation.

use std::iter::Peekable;
use std::vec::IntoIter;

use super::{
    shares, Axis, Focus, Form, LayoutError, Node, Panel, Split, Tab, UnknownLine, WindowLayout, MAX_DEPTH,
    MAX_DIMENSION, MAX_KIND, MAX_LABEL, MAX_NODES, MAX_RESTORE_KEY, MAX_TABS, MAX_TABS_PER_PANEL, MAX_UNKNOWN_LINE,
    MAX_UNKNOWN_LINES, OWNED_KEYS, SHARE_TOTAL,
};
use crate::keyvalue::Line;

/// A known line with the unknown lines that followed it.
struct Entry {
    line: usize,
    key: String,
    value: Vec<u8>,
    unknown: Vec<UnknownLine>,
}

type Entries = Peekable<IntoIter<Entry>>;
type Failure = LayoutError;

/// A known line is at most this many per node, tab and the three head lines, so a longer body is hostile.
const MAX_ENTRIES: usize = 3 + 3 * MAX_NODES + 2 * MAX_TABS + 1;

fn fail<T>(line: usize, reason: &str) -> Result<T, Failure> {
    Err(LayoutError { line, reason: reason.to_string() })
}

pub(super) fn decode(lines: &[Line], form: Form) -> Result<WindowLayout, LayoutError> {
    let end = lines.len() + 1;
    let mut entries = group(lines)?.into_iter().peekable();
    let (width, height, window_unknown) = window(&mut entries, end)?;
    let (maximized, maximized_unknown) = maximized(&mut entries, end)?;
    let side_entry = expect(&mut entries, "side", end)?;
    let side = number(&side_entry, text(&side_entry)?, 0, MAX_DIMENSION)?;
    let side_unknown = side_entry.unknown;
    let mut layout = WindowLayout {
        width,
        height,
        maximized,
        side,
        window_unknown,
        maximized_unknown,
        side_unknown,
        ..WindowLayout::default()
    };
    layout.root = tree(&mut entries, form)?;
    if let Some(entry) = entries.next_if(|entry| entry.key == "focus") {
        layout.focus = focus(&layout, &entry)?;
        if layout.focus.is_some() {
            layout.focus_unknown = entry.unknown;
        } else {
            // A dropped line's unknown lines go to the line before it.
            line_before_focus(&mut layout).extend(entry.unknown);
        }
    }
    match entries.next() {
        Some(entry) => fail(entry.line, &format!("unexpected `{}` line", entry.key)),
        None => Ok(layout),
    }
}

/// Group the known lines with the unknown ones after them; comments and blank lines inside the body are dropped.
fn group(lines: &[Line]) -> Result<Vec<Entry>, LayoutError> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut unknown_lines = 0;
    for (index, line) in lines.iter().enumerate() {
        let number = index + 1;
        let Line::Pair { key, value } = line else {
            if entries.is_empty() {
                return fail(number, "the body must start with the `window` line");
            }
            continue;
        };
        if OWNED_KEYS.contains(&key.as_str()) || key == "restore" {
            if entries.is_empty() && key != "window" {
                return fail(number, "the body must start with the `window` line");
            }
            if entries.len() >= MAX_ENTRIES {
                return fail(number, "too many lines");
            }
            entries.push(Entry { line: number, key: key.clone(), value: value.clone(), unknown: Vec::new() });
            continue;
        }
        let Some(last) = entries.last_mut() else {
            return fail(number, "the body must start with the `window` line");
        };
        unknown_lines += 1;
        if unknown_lines > MAX_UNKNOWN_LINES {
            return fail(number, "too many unknown lines");
        }
        if key.len() + value.len() > MAX_UNKNOWN_LINE {
            return fail(number, "an unknown line is too long");
        }
        last.unknown.push(UnknownLine { key: key.clone(), value: value.clone() });
    }
    Ok(entries)
}

fn text(entry: &Entry) -> Result<&str, Failure> {
    match std::str::from_utf8(&entry.value) {
        Ok(text) => Ok(text),
        Err(_) => fail(entry.line, &format!("the `{}` value is not text", entry.key)),
    }
}

fn number(entry: &Entry, word: &str, min: u32, max: u32) -> Result<u32, Failure> {
    let digits_only = !word.is_empty() && word.len() <= 10 && word.bytes().all(|byte| byte.is_ascii_digit());
    match word.parse::<u32>() {
        Ok(value) if digits_only && (min..=max).contains(&value) => Ok(value),
        _ => fail(entry.line, &format!("`{word}` is not a number from {min} to {max} in the `{}` line", entry.key)),
    }
}

/// The next entry, which must have this key.
fn expect(entries: &mut Entries, key: &str, end: usize) -> Result<Entry, Failure> {
    match entries.next() {
        Some(entry) if entry.key == key => Ok(entry),
        Some(entry) => fail(entry.line, &format!("expected the `{key}` line")),
        None => fail(end, &format!("the `{key}` line is missing")),
    }
}

fn window(entries: &mut Entries, end: usize) -> Result<(u32, u32, Vec<UnknownLine>), Failure> {
    let entry = expect(entries, "window", end)?;
    let Some((width, height)) = text(&entry)?.split_once(' ') else {
        return fail(entry.line, "the `window` line is `<width> <height>`");
    };
    let width = number(&entry, width, 1, MAX_DIMENSION)?;
    let height = number(&entry, height, 1, MAX_DIMENSION)?;
    Ok((width, height, entry.unknown))
}

fn maximized(entries: &mut Entries, end: usize) -> Result<(bool, Vec<UnknownLine>), Failure> {
    let entry = expect(entries, "maximized", end)?;
    match text(&entry)? {
        "yes" => Ok((true, entry.unknown)),
        "no" => Ok((false, entry.unknown)),
        _ => fail(entry.line, "`maximized` is yes or no"),
    }
}

/// An open split waiting for its children.
struct Open {
    split: Split,
    expected: usize,
    line: usize,
}

fn tree(entries: &mut Entries, form: Form) -> Result<Option<Node>, Failure> {
    let mut stack: Vec<Open> = Vec::new();
    let mut nodes = 0;
    let mut tabs = 0;
    let mut root = None;
    while root.is_none() {
        let Some(entry) = entries.next_if(|entry| entry.key == "split" || entry.key == "panel") else {
            return match stack.last() {
                None => Ok(None),
                Some(open) => fail(open.line, "a split has fewer children than it says"),
            };
        };
        nodes += 1;
        if nodes > MAX_NODES {
            return fail(entry.line, "too many splits and panels");
        }
        if stack.len() >= MAX_DEPTH {
            return fail(entry.line, "the tree is nested too deep");
        }
        let mut node = if entry.key == "split" {
            stack.push(open_split(entry)?);
            continue;
        } else {
            Node::Panel(panel(entry, entries, form, &mut tabs)?)
        };
        loop {
            let Some(mut closed) = stack.pop() else {
                root = Some(node);
                break;
            };
            closed.split.children.push(node);
            if closed.split.children.len() < closed.expected {
                stack.push(closed);
                break;
            }
            let mut rounded: Vec<u32> = closed.split.children.iter().map(Node::share).collect();
            shares::round(&mut rounded);
            for (child, share) in closed.split.children.iter_mut().zip(rounded) {
                set_share(child, share);
            }
            node = Node::Split(closed.split);
        }
    }
    if let Some(Node::Split(split)) = &mut root {
        split.share = SHARE_TOTAL;
    }
    if let Some(Node::Panel(panel)) = &mut root {
        panel.share = SHARE_TOTAL;
    }
    Ok(root)
}

fn set_share(node: &mut Node, share: u32) {
    match node {
        Node::Split(split) => split.share = share,
        Node::Panel(panel) => panel.share = share,
    }
}

fn open_split(entry: Entry) -> Result<Open, Failure> {
    let words: Vec<&str> = text(&entry)?.split(' ').collect();
    let [axis, share, count] = words[..] else {
        return fail(entry.line, "the `split` line is `row|column <share> <children>`");
    };
    let axis = match axis {
        "row" => Axis::Row,
        "column" => Axis::Column,
        _ => return fail(entry.line, "a split is a row or a column"),
    };
    let share = number(&entry, share, 0, SHARE_TOTAL)?;
    let expected = number(&entry, count, 1, MAX_NODES as u32)? as usize;
    Ok(Open {
        split: Split { axis, share, children: Vec::new(), unknown: entry.unknown },
        expected,
        line: entry.line,
    })
}

fn kind_id(entry: &Entry, kind: &str) -> Result<(), Failure> {
    let mut chars = kind.chars();
    let valid = kind.len() <= MAX_KIND
        && chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-');
    if valid { Ok(()) } else { fail(entry.line, "a kind id is 1 to 32 characters of [a-z][a-z0-9-]*") }
}

fn panel(entry: Entry, entries: &mut Entries, form: Form, total_tabs: &mut usize) -> Result<Panel, Failure> {
    let words: Vec<&str> = text(&entry)?.split(' ').collect();
    let [kind, share] = words[..] else {
        return fail(entry.line, "the `panel` line is `<kind id> <share>`");
    };
    kind_id(&entry, kind)?;
    let mut panel = Panel {
        kind: kind.to_string(),
        share: number(&entry, share, 0, SHARE_TOTAL)?,
        hidden: false,
        tabs: Vec::new(),
        active: 0,
        unknown: entry.unknown,
        hidden_unknown: Vec::new(),
        active_unknown: Vec::new(),
    };
    if let Some(hidden) = entries.next_if(|entry| entry.key == "hidden") {
        if text(&hidden)? != "yes" {
            return fail(hidden.line, "`hidden` is written only as yes");
        }
        panel.hidden = true;
        panel.hidden_unknown = hidden.unknown;
    }
    while let Some(entry) = entries.next_if(|entry| entry.key == "tab") {
        *total_tabs += 1;
        if panel.tabs.len() >= MAX_TABS_PER_PANEL || *total_tabs > MAX_TABS {
            return fail(entry.line, "too many tabs");
        }
        panel.tabs.push(tab(entry, entries, form)?);
    }
    if let Some(active) = entries.next_if(|entry| entry.key == "active") {
        if panel.tabs.is_empty() {
            return fail(active.line, "a panel with no tab has no `active` line");
        }
        let index = number(&active, text(&active)?, 0, u32::MAX)? as usize;
        panel.active = index.min(panel.tabs.len() - 1);
        panel.active_unknown = active.unknown;
    }
    Ok(panel)
}

fn tab(entry: Entry, entries: &mut Entries, form: Form) -> Result<Tab, Failure> {
    let label = text(&entry)?;
    if label.len() > MAX_LABEL || label.chars().any(char::is_control) {
        return fail(entry.line, "a label is at most 128 bytes without control characters");
    }
    let mut tab = Tab { label: label.to_string(), restore: None, unknown: entry.unknown, restore_unknown: Vec::new() };
    if let Some(restore) = entries.next_if(|entry| entry.key == "restore") {
        if form == Form::Project {
            return fail(restore.line, "the project layout holds no `restore` line");
        }
        if restore.value.len() > MAX_RESTORE_KEY {
            return fail(restore.line, "a restore key is at most 256 bytes");
        }
        tab.restore = Some(restore.value);
        tab.restore_unknown = restore.unknown;
    }
    Ok(tab)
}

/// A focus that names a missing panel or tab is dropped, not an error (a one-digit slip must not brick it).
fn focus(layout: &WindowLayout, entry: &Entry) -> Result<Option<Focus>, Failure> {
    let words: Vec<&str> = text(entry)?.split(' ').collect();
    let [panel, tab] = words[..] else {
        return fail(entry.line, "the `focus` line is `<panel number> <tab index>`");
    };
    let panel = number(entry, panel, 0, u32::MAX)? as usize;
    let tab = number(entry, tab, 0, u32::MAX)? as usize;
    let present = layout.panels().nth(panel).is_some_and(|found| tab < found.tabs.len());
    Ok(present.then_some(Focus { panel, tab }))
}

/// The unknown lines of the last line written before `focus`.
fn line_before_focus(layout: &mut WindowLayout) -> &mut Vec<UnknownLine> {
    let mut node = match &mut layout.root {
        Some(root) => root,
        None => return &mut layout.side_unknown,
    };
    loop {
        match node {
            Node::Split(split) => match split.children.last_mut() {
                Some(last) => node = last,
                None => return &mut split.unknown,
            },
            Node::Panel(panel) => {
                return if !panel.tabs.is_empty() {
                    &mut panel.active_unknown
                } else if panel.hidden {
                    &mut panel.hidden_unknown
                } else {
                    &mut panel.unknown
                };
            }
        }
    }
}
