//! The tree as plain values, to keep it between launches and build it again.

use crate::panel::Panel;
use crate::tree::{Axis, Node};
use crate::{ItemId, KindId, Layout, PanelId};

/// One node of a kept layout: a split with its children's shares, or a panel.
#[derive(Debug, Clone, PartialEq)]
pub enum SavedNode {
    Split { axis: Axis, children: Vec<(SavedNode, f32)> },
    Panel(SavedPanel),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedPanel {
    pub kind: KindId,
    pub items: Vec<ItemId>,
    pub active: usize,
    pub hidden: bool,
    pub focused: bool,
}

impl Layout {
    /// The tree with every panel's items, active tab, hidden flag and focus; `None` when it is empty.
    pub fn export(&self) -> Option<SavedNode> {
        self.root.as_ref().map(|root| self.export_node(root))
    }

    fn export_node(&self, node: &Node) -> SavedNode {
        match node {
            Node::Leaf(id) => {
                let panel = &self.panels[id];
                let items = panel.items().to_vec();
                let active = items.iter().position(|item| *item == panel.active_item()).unwrap_or(0);
                SavedNode::Panel(SavedPanel {
                    kind: panel.kind(),
                    items,
                    active,
                    hidden: self.hidden.contains(id),
                    focused: self.focus == Some(*id),
                })
            }
            Node::Split { axis, children } => SavedNode::Split {
                axis: *axis,
                children: children.iter().map(|(child, share)| (self.export_node(child), *share)).collect(),
            },
        }
    }

    /// A layout built from `saved`: panels without items are left out, a split with one child becomes that child.
    pub fn rebuild(saved: &SavedNode) -> Layout {
        let mut layout = Layout::new();
        let mut focus = None;
        layout.root = layout.build(saved, &mut focus);
        if layout.root.is_some() {
            let shown = layout.panels.keys().copied().filter(|p| !layout.hidden.contains(p)).min();
            let focus = focus.or(shown);
            layout.focus = focus;
            layout.focused_before = focus.into_iter().collect();
        }
        layout
    }

    fn build(&mut self, saved: &SavedNode, focus: &mut Option<PanelId>) -> Option<Node> {
        match saved {
            SavedNode::Panel(saved) => {
                let (&first, rest) = saved.items.split_first()?;
                let id = PanelId(self.next_panel);
                self.next_panel += 1;
                let mut panel = Panel::new(id, saved.kind, first);
                for item in rest {
                    panel.add_item(*item);
                }
                panel.set_active(saved.items.get(saved.active).copied().unwrap_or(first));
                self.panels.insert(id, panel);
                if saved.hidden {
                    self.hidden.push(id);
                } else if saved.focused {
                    *focus = Some(id);
                }
                Some(Node::Leaf(id))
            }
            SavedNode::Split { axis, children } => {
                let mut kept: Vec<(Node, f32)> =
                    children.iter().filter_map(|(child, share)| Some((self.build(child, focus)?, *share))).collect();
                if kept.len() < 2 {
                    return kept.pop().map(|(node, _)| node);
                }
                let total: f32 = kept.iter().map(|(_, share)| share).sum();
                kept.iter_mut().for_each(|(_, share)| *share /= total.max(f32::EPSILON));
                Some(Node::Split { axis: *axis, children: kept })
            }
        }
    }
}
