use crate::PanelId;

/// How a split lays out its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Side by side.
    Row,
    /// Stacked.
    Column,
}

/// Where a split sits in the full tree (child indexes from the root, hidden leaves counted).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct SplitPath(pub(crate) Vec<usize>);

/// The tree without hidden leaves; a split left with one shown child is replaced by it.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    Panel(PanelId),
    Split { path: SplitPath, axis: Axis, children: Vec<ShownChild> },
}

/// A shown child: its index in the full split and its share renormalised over the shown children (they sum to 1).
#[derive(Debug, Clone, PartialEq)]
pub struct ShownChild {
    pub index: usize,
    pub share: f32,
    pub node: Shown,
}

/// The line between two shown neighbours of a split (their indexes in the full split).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Divider {
    pub path: SplitPath,
    pub before: usize,
    pub after: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Node {
    Leaf(PanelId),
    Split { axis: Axis, children: Vec<(Node, f32)> },
}

impl Node {
    /// Every panel of the subtree in depth-first order (the reading order), hidden ones included.
    pub(crate) fn leaves(&self, out: &mut Vec<PanelId>) {
        match self {
            Node::Leaf(p) => out.push(*p),
            Node::Split { children, .. } => children.iter().for_each(|(n, _)| n.leaves(out)),
        }
    }

    pub(crate) fn is_shown(&self, hidden: &[PanelId]) -> bool {
        match self {
            Node::Leaf(p) => !hidden.contains(p),
            Node::Split { children, .. } => children.iter().any(|(n, _)| n.is_shown(hidden)),
        }
    }

    /// The subtree without hidden leaves; `path` is this node's place in the full tree.
    pub(crate) fn shown(&self, hidden: &[PanelId], path: &mut Vec<usize>) -> Option<Shown> {
        let (axis, children) = match self {
            Node::Leaf(p) => return (!hidden.contains(p)).then_some(Shown::Panel(*p)),
            Node::Split { axis, children } => (*axis, children),
        };
        let mut visible = Vec::new();
        for (index, (child, share)) in children.iter().enumerate() {
            path.push(index);
            let node = child.shown(hidden, path);
            path.pop();
            if let Some(node) = node {
                visible.push((index, *share, node));
            }
        }
        if visible.len() < 2 {
            return visible.pop().map(|(_, _, node)| node);
        }
        let total: f32 = visible.iter().map(|(_, share, _)| share).sum();
        let children =
            visible.into_iter().map(|(index, share, node)| ShownChild { index, share: share / total, node }).collect();
        Some(Shown::Split { path: SplitPath(path.clone()), axis, children })
    }

    /// Puts `new` below everything with a third of the height.
    pub(crate) fn add_below(self, new: PanelId) -> Node {
        let mut children = match self {
            Node::Split { axis: Axis::Column, children } => children,
            other => vec![(other, 1.0)],
        };
        children.iter_mut().for_each(|(_, share)| *share *= 2.0 / 3.0);
        children.push((Node::Leaf(new), 1.0 / 3.0));
        Node::Split { axis: Axis::Column, children }
    }

    /// Puts `new` above everything with two thirds of the height; the others keep a third of theirs.
    pub(crate) fn add_above(self, new: PanelId) -> Node {
        let mut children = match self {
            Node::Split { axis: Axis::Column, children } => children,
            other => vec![(other, 1.0)],
        };
        children.iter_mut().for_each(|(_, share)| *share /= 3.0);
        children.insert(0, (Node::Leaf(new), 2.0 / 3.0));
        Node::Split { axis: Axis::Column, children }
    }

    /// Puts `new` after `source` along `axis`, taking half of its share; false when `source` is not in the subtree.
    pub(crate) fn split_leaf(&mut self, source: PanelId, new: PanelId, axis: Axis) -> bool {
        let Node::Split { axis: own, children } = self else {
            if *self != Node::Leaf(source) {
                return false;
            }
            *self = Node::Split { axis, children: vec![(Node::Leaf(source), 0.5), (Node::Leaf(new), 0.5)] };
            return true;
        };
        let Some(index) = children.iter().position(|(n, _)| *n == Node::Leaf(source)) else {
            return children.iter_mut().any(|(n, _)| n.split_leaf(source, new, axis));
        };
        if *own == axis {
            let half = children[index].1 / 2.0;
            children[index].1 = half;
            children.insert(index + 1, (Node::Leaf(new), half));
        } else {
            children[index].0.split_leaf(source, new, axis);
        }
        true
    }

    /// The subtree without `id`: its share goes to the siblings in proportion; a split left with one child is
    /// replaced by it; `None` when nothing is left.
    pub(crate) fn remove(self, id: PanelId) -> Option<Node> {
        let (axis, children) = match self {
            Node::Leaf(p) => return (p != id).then_some(Node::Leaf(p)),
            Node::Split { axis, children } => (axis, children),
        };
        let mut kept: Vec<(Node, f32)> =
            children.into_iter().filter_map(|(n, share)| n.remove(id).map(|n| (n, share))).collect();
        if kept.len() < 2 {
            return kept.pop().map(|(node, _)| node);
        }
        let total: f32 = kept.iter().map(|(_, share)| share).sum();
        kept.iter_mut().for_each(|(_, share)| *share /= total);
        Some(Node::Split { axis, children: kept })
    }

    /// The children of the split at `path`.
    pub(crate) fn children_at_mut(&mut self, path: &[usize]) -> Option<&mut Vec<(Node, f32)>> {
        let Node::Split { children, .. } = self else {
            return None;
        };
        match path.split_first() {
            None => Some(children),
            Some((first, rest)) => children.get_mut(*first)?.0.children_at_mut(rest),
        }
    }
}
