//! The work area's layout as text between launches: the tree, each panel's kind, its tabs (a file
//! kind's tab names its file, relative to the project), the active and preview tabs and the hidden and focused flags; after the tree, the
//! labels of the other kinds' tabs.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use contract::TabMark;
use layout::{Axis, ItemId, Layout, SavedNode, SavedPanel};

use super::*;

/// A kept tree, read back: tabs are what to make, not items yet.
#[derive(Debug, Clone)]
pub enum Kept {
    Split(Axis, Vec<(Kept, f32)>),
    Panel {
        kind: String,
        hidden: bool,
        active: usize,
        focused: bool,
        preview: Option<usize>,
        tabs: Vec<Option<String>>,
    },
}

impl WorkArea {
    /// The layout of `project` as lines; empty when nothing is open.
    pub fn keep_text(&self, project: &Path, cx: &App) -> String {
        let mut out = String::new();
        let mut labels = Vec::new();
        if let Some(saved) = self.layout.export().and_then(|saved| self.writable(saved, project, cx)) {
            self.write_node(&saved, project, &mut out, &mut labels, cx);
        }
        // After the tree, where an older version ignores them: it may be put back by a failed restart.
        for (number, label) in labels.iter().enumerate() {
            if let Some(label) = label {
                out.push_str(&format!("label {number} {}\n", label_of(label)));
            }
        }
        out
    }

    /// `node` without the file tabs that no line can name (`relative`) and those that ask; made whole as `to_saved` does
    /// for what it reads.
    fn writable(&self, node: SavedNode, project: &Path, cx: &App) -> Option<SavedNode> {
        match node {
            SavedNode::Split { axis, children } => {
                let children: Vec<_> = children
                    .into_iter()
                    .filter_map(|(child, share)| Some((self.writable(child, project, cx)?, share)))
                    .collect();
                (!children.is_empty()).then_some(SavedNode::Split { axis, children })
            }
            SavedNode::Panel(mut panel) => {
                if self.kinds.get(panel.kind).is_hint() {
                    let cut = |item: &ItemId| self.path_of(*item, cx).and_then(|path| relative(project, &path)).is_none();
                    let active = panel.items.iter().take(panel.active).filter(|item| !cut(item)).count();
                    panel.items.retain(|item| !cut(item));
                    panel.active = active.min(panel.items.len().checked_sub(1)?);
                }
                Some(SavedNode::Panel(panel))
            }
        }
    }

    /// The path a file kind's tab names (its tooltip); none for a tab that asks a question.
    fn path_of(&self, item: ItemId, cx: &App) -> Option<String> {
        let look = self.tabs.get(&item)?.item.tab(cx);
        (look.mark != Some(TabMark::Question)).then_some(look.tooltip.0)
    }

    /// `labels` gets one entry per tab line written: the tab's label, none for a file kind.
    fn write_node(
        &self,
        node: &SavedNode,
        project: &Path,
        out: &mut String,
        labels: &mut Vec<Option<String>>,
        cx: &App,
    ) {
        match node {
            SavedNode::Split { axis, children } => {
                let axis = if *axis == Axis::Row { "row" } else { "column" };
                out.push_str(&format!("split {axis} {}\n", children.len()));
                for (child, share) in children {
                    out.push_str(&format!("share {:.0}\n", share * SHARES));
                    self.write_node(child, project, out, labels, cx);
                }
            }
            SavedNode::Panel(panel) => {
                let kind = self.kinds.get(panel.kind);
                let preview = panel.items.first().and_then(|item| self.layout.panel(self.panel_of(*item)?)?.preview());
                let preview = preview.and_then(|preview| panel.items.iter().position(|item| *item == preview));
                // Last, so that a panel line without it still reads.
                let preview = preview.map(|index| format!(" {index}")).unwrap_or_default();
                out.push_str(&format!(
                    "panel {} {} {} {} {}{preview}\n",
                    kind.key,
                    u8::from(panel.hidden),
                    panel.active,
                    u8::from(panel.focused),
                    panel.items.len()
                ));
                for item in &panel.items {
                    let path = kind.is_hint().then(|| relative(project, &self.path_of(*item, cx)?));
                    let label = (!kind.is_hint()).then(|| self.tabs.get(item).map(|tab| tab.item.kept_label(cx)));
                    labels.push(label.flatten());
                    match path.flatten() {
                        Some(path) => out.push_str(&format!("tab {path}\n")),
                        None => out.push_str("tab -\n"),
                    }
                }
            }
        }
    }

    /// The kind's first panel, shown or hidden.
    pub fn first_panel_of(&self, kind: KindId) -> Option<PanelId> {
        self.layout.panels_of(kind).first().copied()
    }

    /// The open items of file kinds with their paths (the tab's tooltip names the file).
    pub fn file_items(&self, cx: &App) -> Vec<(ItemId, String)> {
        let mut out = Vec::new();
        for panel in self.layout.all_panels() {
            let Some(panel) = self.layout.panel(panel) else { continue };
            if !self.kinds.get(panel.kind()).is_hint() {
                continue;
            }
            for item in panel.items() {
                if let Some(path) = self.path_of(*item, cx) {
                    out.push((*item, path));
                }
            }
        }
        out
    }

    pub fn holds(&self, item: ItemId) -> bool {
        self.tabs.contains_key(&item)
    }

    /// Replaces the tree with `saved`, `previews` being its preview tabs; an open item it leaves out goes to its
    /// kind's panel as a tab.
    pub fn rebuild_layout(&mut self, saved: &SavedNode, previews: &[ItemId], cx: &mut Context<Self>) {
        let old = self.layout.clone();
        self.layout = Layout::rebuild(saved);
        for item in previews {
            self.layout.mark_preview(*item);
        }
        for panel in old.all_panels() {
            let Some(panel) = old.panel(panel) else { continue };
            for item in panel.items() {
                if self.panel_of(*item).is_none() {
                    let kind = panel.kind();
                    match self.layout.panels_of(kind).first() {
                        Some(target) => {
                            self.layout.add_item(*target, *item);
                        }
                        None => {
                            self.layout.open_at(kind, *item, self.kinds.get(kind).home);
                        }
                    }
                }
            }
        }
        for panel in self.layout.all_panels() {
            self.scrolls.entry(panel).or_default();
            self.reveal_active(panel);
            self.plus_focus.entry(panel).or_insert_with(|| cx.focus_handle());
            let kind = self.layout.panel(panel).map(Panel::kind);
            if let Some(kind) = kind {
                for action in self.kinds.get(kind).panel_actions {
                    self.action_focus.entry((panel, action.id)).or_insert_with(|| cx.focus_handle());
                }
            }
        }
        self.restoring = false;
        self.refocus = true;
        cx.notify();
    }
}

/// A split's shares are written as whole parts of this many.
const SHARES: f32 = 10_000.;

/// `path` from `project` on, its names joined by `/`; none for a file outside the project and a name with a line break.
fn relative(project: &Path, path: &str) -> Option<String> {
    let inside = Path::new(path).strip_prefix(project).ok()?;
    let names: Option<Vec<&str>> = inside.components().map(|part| part.as_os_str().to_str()).collect();
    let line = names?.join("/");
    match line.as_str() {
        "" => None,
        // A tab line of its own meaning.
        "-" => Some("./-".into()),
        _ => (!line.contains(['\n', '\r'])).then_some(line),
    }
}

/// The file of `project` that a tab line names; none when it is not a path below the project.
fn below(project: &Path, line: &str) -> Option<String> {
    let mut path = PathBuf::from(project);
    for part in Path::new(line).components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (path != project).then(|| path.to_string_lossy().into_owned())
}

impl Kept {
    /// The tree with the full paths of its files; none when a tab names a file that is not below `project`.
    pub fn in_project(self, project: &Path) -> Option<Kept> {
        Some(match self {
            Kept::Split(axis, children) => {
                let children: Option<Vec<_>> =
                    children.into_iter().map(|(child, share)| Some((child.in_project(project)?, share))).collect();
                Kept::Split(axis, children?)
            }
            Kept::Panel { kind, hidden, active, focused, preview, tabs } => {
                let tabs: Option<Vec<_>> = tabs
                    .into_iter()
                    .map(|tab| match tab {
                        Some(line) => below(project, &line).map(Some),
                        None => Some(None),
                    })
                    .collect();
                Kept::Panel { kind, hidden, active, focused, preview, tabs: tabs? }
            }
        })
    }
}

/// A label as the file may hold it and a question may show it.
fn label_of(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(256).collect()
}

/// The `label` lines by the number of their tab, counted over the tree's tab lines; a line that does not parse is left
/// out.
pub fn parse_labels(text: &str) -> HashMap<usize, String> {
    text.lines()
        .filter_map(|line| {
            let (number, label) = line.strip_prefix("label ")?.split_once(' ')?;
            let label = label_of(label);
            (!label.is_empty()).then_some((number.parse().ok()?, label))
        })
        .collect()
}

/// Reads the lines `keep_text` wrote; `None` when they do not parse.
pub fn parse(text: &str) -> Option<Kept> {
    let mut lines = text.lines().filter(|line| !line.is_empty());
    let kept = parse_node(&mut lines)?;
    Some(kept)
}

fn parse_node<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Option<Kept> {
    let line = lines.next()?;
    let mut words = line.split(' ');
    match words.next()? {
        "split" => {
            let axis = if words.next()? == "row" { Axis::Row } else { Axis::Column };
            let count: usize = words.next()?.parse().ok()?;
            let mut children = Vec::new();
            for _ in 0..count {
                let share: f32 = lines.next()?.strip_prefix("share ")?.parse().ok()?;
                children.push((parse_node(lines)?, share));
            }
            Some(Kept::Split(axis, children))
        }
        "panel" => {
            let kind = words.next()?.to_string();
            let hidden = words.next()? == "1";
            let active = words.next()?.parse().ok()?;
            let focused = words.next()? == "1";
            let count: usize = words.next()?.parse().ok()?;
            let preview = words.next().and_then(|word| word.parse().ok());
            let mut tabs = Vec::new();
            for _ in 0..count {
                let tab = lines.next()?.strip_prefix("tab ")?;
                tabs.push((tab != "-").then(|| tab.to_string()));
            }
            Some(Kept::Panel { kind, hidden, active, focused, preview, tabs })
        }
        _ => None,
    }
}

/// The kept tree with items in place of tabs: `item` gives the item of each tab (by its number and path), none drops
/// it. The items of the preview tabs are added to `previews`.
pub fn to_saved(
    kept: &Kept,
    kinds: &Kinds,
    item: &mut dyn FnMut(usize, Option<&str>) -> Option<ItemId>,
    previews: &mut Vec<ItemId>,
) -> Option<SavedNode> {
    saved_node(kept, kinds, &mut 0, item, previews)
}

/// `number` is that of the node's first tab; it counts the tabs of a dropped panel too, as the labels do.
fn saved_node(
    kept: &Kept,
    kinds: &Kinds,
    number: &mut usize,
    item: &mut dyn FnMut(usize, Option<&str>) -> Option<ItemId>,
    previews: &mut Vec<ItemId>,
) -> Option<SavedNode> {
    match kept {
        Kept::Split(axis, children) => {
            let children: Vec<(SavedNode, f32)> = children
                .iter()
                .filter_map(|(child, share)| Some((saved_node(child, kinds, number, item, previews)?, *share)))
                .collect();
            (!children.is_empty()).then_some(SavedNode::Split { axis: *axis, children })
        }
        Kept::Panel { kind, hidden, active, focused, preview, tabs } => {
            let first = *number;
            *number += tabs.len();
            let kind_id = kinds.by_key(kind)?.id;
            let mut items = Vec::new();
            let mut before_active = 0;
            for (index, tab) in tabs.iter().enumerate() {
                let Some(made) = item(first + index, tab.as_deref()) else { continue };
                before_active += usize::from(index < *active);
                if *preview == Some(index) {
                    previews.push(made);
                }
                items.push(made);
            }
            (!items.is_empty()).then(|| SavedNode::Panel(SavedPanel {
                kind: kind_id,
                active: before_active.min(items.len() - 1),
                items,
                hidden: *hidden,
                focused: *focused,
            }))
        }
    }
}
