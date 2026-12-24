//! Sizes and places in logical pixels: the shown tree in a field, minimums, divider bounds, where Split fits.

use crate::{Axis, Divider, Home, ItemId, KindId, Layout, Node, PanelId, Shown, ShownChild};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A divider on screen: its line, and the positions its line may take along the split's axis (x for a row, y for a
/// column) with both neighbours at or above their minimum.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedDivider {
    pub divider: Divider,
    pub axis: Axis,
    pub line: Rect,
    pub min_pos: f32,
    pub max_pos: f32,
    /// The space the split's shown children share (the field extent minus the lines), the unit of `shift`.
    pub extent: f32,
}

impl PlacedDivider {
    /// The split overflows along its axis: the bounds are crossed and the divider does not move.
    pub fn is_inert(&self) -> bool {
        self.min_pos > self.max_pos + FIT_TOLERANCE
    }

    /// The `delta` for `Layout::resize` that moves the line to `pos`, stopped at the bounds. Valid only for the
    /// placement this divider came from: place again after every resize.
    pub fn shift(&self, pos: f32) -> f32 {
        let at = match self.axis {
            Axis::Row => self.line.x,
            Axis::Column => self.line.y,
        };
        if self.extent <= 0.0 || self.is_inert() {
            return 0.0;
        }
        (pos.max(self.min_pos).min(self.max_pos) - at) / self.extent
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// Shown panels in reading order.
    pub panels: Vec<(PanelId, Rect)>,
    pub dividers: Vec<PlacedDivider>,
}

/// Float slack when comparing sizes that add up to the same pixels.
const FIT_TOLERANCE: f32 = 1e-3;

type Minimums<'a> = &'a dyn Fn(KindId) -> Size;

/// Places the shown tree in a field at the origin: shares kept, panels shrinking in proportion down to their
/// minimum; when the minimums do not fit, every child of the split gets its least size times one factor so the
/// field stays filled and the sizes stay continuous. `line` is the
/// divider's thickness (1); `min` gives a kind's minimum size.
pub fn place(layout: &Layout, field: Size, line: f32, min: Minimums) -> Placement {
    let mut placement = Placement { panels: Vec::new(), dividers: Vec::new() };
    if let Some(tree) = layout.shown_tree() {
        let rect = Rect { x: 0.0, y: 0.0, w: field.w, h: field.h };
        Placer { layout, line, min }.place(&tree, rect, &mut placement);
    }
    placement
}

/// Whether splitting `source` along `axis` keeps both halves at the kind's minimum: `Row` the right half (its width),
/// `Column` the lower half (its height); each axis is judged alone, no fallback to the other. `false` too
/// while the shown tree overflows the field already.
pub fn fits_split(layout: &Layout, source: PanelId, axis: Axis, field: Size, line: f32, min: Minimums) -> bool {
    if !fits(layout, field, line, min) {
        return false;
    }
    let Some(rect) = place(layout, field, line, min).panels.into_iter().find(|(p, _)| *p == source).map(|(_, r)| r)
    else {
        return false;
    };
    let Some(panel) = layout.panel(source) else { return false };
    let least = min(panel.kind());
    match axis {
        Axis::Row => (rect.w - line) / 2.0 >= least.w,
        Axis::Column => (rect.h - line) / 2.0 >= least.h,
    }
}

struct Placer<'a> {
    layout: &'a Layout,
    line: f32,
    min: Minimums<'a>,
}

impl Placer<'_> {
    /// The least size of a subtree: minimums add up along a split's axis, the largest counts across it.
    fn least(&self, node: &Shown) -> Size {
        let (axis, children) = match node {
            Shown::Panel(p) => return (self.min)(self.layout.panel(*p).expect("shown panel exists").kind()),
            Shown::Split { axis, children, .. } => (*axis, children),
        };
        let sizes: Vec<Size> = children.iter().map(|c| self.least(&c.node)).collect();
        let lines = self.line * (sizes.len() - 1) as f32;
        let widest = sizes.iter().map(|s| s.w).fold(0.0, f32::max);
        let tallest = sizes.iter().map(|s| s.h).fold(0.0, f32::max);
        match axis {
            Axis::Row => Size { w: sizes.iter().map(|s| s.w).sum::<f32>() + lines, h: tallest },
            Axis::Column => Size { w: widest, h: sizes.iter().map(|s| s.h).sum::<f32>() + lines },
        }
    }

    fn place(&self, node: &Shown, rect: Rect, out: &mut Placement) {
        let (path, axis, children) = match node {
            Shown::Panel(p) => return out.panels.push((*p, rect)),
            Shown::Split { path, axis, children } => (path, *axis, children),
        };
        let (origin, length) = match axis {
            Axis::Row => (rect.x, rect.w),
            Axis::Column => (rect.y, rect.h),
        };
        // The slice of the field from `start` along the axis, as wide as the split across.
        let slice = |start: f32, len: f32| match axis {
            Axis::Row => Rect { x: start, y: rect.y, w: len, h: rect.h },
            Axis::Column => Rect { x: rect.x, y: start, w: rect.w, h: len },
        };
        // A split thinner than its lines squeezes the lines too, so that everything stays inside its rectangle.
        let gaps = (children.len() - 1) as f32;
        let line = self.line.min(length.max(0.0) / gaps);
        let extent = length.max(0.0) - line * gaps;
        let mins: Vec<f32> = children
            .iter()
            .map(|c| {
                let least = self.least(&c.node);
                if axis == Axis::Row { least.w } else { least.h }
            })
            .collect();
        let sizes = distribute(extent, children, &mins);
        let mut start = origin;
        for (k, child) in children.iter().enumerate() {
            self.place(&child.node, slice(start, sizes[k]), out);
            let Some(next) = children.get(k + 1) else {
                break;
            };
            let line_at = start + sizes[k];
            out.dividers.push(PlacedDivider {
                divider: Divider { path: path.clone(), before: child.index, after: next.index },
                axis,
                line: slice(line_at, line),
                min_pos: start + mins[k],
                max_pos: line_at + sizes[k + 1] - mins[k + 1],
                extent,
            });
            start = line_at + line;
        }
    }
}

/// Divides `extent` by the shares; a child below its minimum is held at it and the rest share what is left. When
/// the minimums add up to more than `extent`, each child gets its minimum times `extent` over their sum.
fn distribute(extent: f32, children: &[ShownChild], mins: &[f32]) -> Vec<f32> {
    let least: f32 = mins.iter().sum();
    if least > extent + FIT_TOLERANCE {
        return mins.iter().map(|min| min * extent / least).collect();
    }
    let mut held = vec![false; children.len()];
    while let Some(k) = next_below_minimum(extent, children, mins, &held) {
        held[k] = true;
    }
    let left = extent - mins.iter().zip(&held).filter(|(_, h)| **h).map(|(m, _)| m).sum::<f32>();
    let shares: f32 = children.iter().zip(&held).filter(|(_, h)| !**h).map(|(c, _)| c.share).sum();
    children.iter().zip(mins).zip(&held).map(|((c, min), h)| if *h { *min } else { left * c.share / shares }).collect()
}

fn next_below_minimum(extent: f32, children: &[ShownChild], mins: &[f32], held: &[bool]) -> Option<usize> {
    let left = extent - mins.iter().zip(held).filter(|(_, h)| **h).map(|(m, _)| m).sum::<f32>();
    let shares: f32 = children.iter().zip(held).filter(|(_, h)| !**h).map(|(c, _)| c.share).sum();
    (0..children.len()).find(|k| !held[*k] && left * children[*k].share / shares < mins[*k])
}

/// Whether the shown tree's minimums fit in the field.
pub fn fits(layout: &Layout, field: Size, line: f32, min: Minimums) -> bool {
    let Some(tree) = layout.shown_tree() else {
        return true;
    };
    let least = Placer { layout, line, min }.least(&tree);
    least.w <= field.w + FIT_TOLERANCE && least.h <= field.h + FIT_TOLERANCE
}

/// Whether the minimums still fit after `open_at(kind, .., Home::Below)` (Terminal's place).
pub fn fits_open(layout: &Layout, kind: KindId, field: Size, line: f32, min: Minimums) -> bool {
    let mut trial = layout.clone();
    trial.open_at(kind, ItemId(u32::MAX), Home::Below);
    fits(&trial, field, line, min)
}

/// Whether the minimums still fit after `show(panel)`.
pub fn fits_show(layout: &Layout, panel: PanelId, field: Size, line: f32, min: Minimums) -> bool {
    let mut trial = layout.clone();
    trial.show(panel);
    fits(&trial, field, line, min)
}

/// Whether the minimums still fit after `show_all(kind)`.
pub fn fits_show_all(layout: &Layout, kind: KindId, field: Size, line: f32, min: Minimums) -> bool {
    let mut trial = layout.clone();
    trial.show_all(kind);
    fits(&trial, field, line, min)
}

/// The answer when a new panel or a shown hidden one would break the minimums: nothing is added then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoRoom;

/// `Ok` when the minimums still fit after `open_at(kind, .., home)`, else `NoRoom`.
pub fn fits_open_at(
    layout: &Layout,
    kind: KindId,
    home: Home,
    field: Size,
    line: f32,
    min: Minimums,
) -> Result<(), NoRoom> {
    if home == Home::Beside {
        return beside_axis(layout, kind, field, line, min).map(|_| ());
    }
    let mut trial = layout.clone();
    trial.open_at(kind, ItemId(u32::MAX), home);
    if fits(&trial, field, line, min) { Ok(()) } else { Err(NoRoom) }
}

/// Opens a panel beside the shown tree, subject to the given minimums.
pub fn open_beside(
    layout: &mut Layout,
    kind: KindId,
    item: ItemId,
    pinned: bool,
    field: Size,
    line: f32,
    min: Minimums,
) -> Result<PanelId, NoRoom> {
    let axis = beside_axis(layout, kind, field, line, min)?;
    Ok(layout.open_with(kind, item, pinned, |root, id| Node::Split {
        axis,
        children: vec![(root, 0.5), (Node::Leaf(id), 0.5)],
    }))
}

fn beside_axis(layout: &Layout, kind: KindId, field: Size, line: f32, min: Minimums) -> Result<Axis, NoRoom> {
    let new = min(kind);
    let fits_size = |size: Size| field.w + FIT_TOLERANCE >= size.w && field.h + FIT_TOLERANCE >= size.h;
    let Some(shown) = layout.shown_tree() else {
        return fits_size(new).then_some(Axis::Column).ok_or(NoRoom);
    };
    let existing = Placer { layout, line, min }.least(&shown);
    if fits_size(Size { w: existing.w + line + new.w, h: existing.h.max(new.h) }) {
        Ok(Axis::Row)
    } else if fits_size(Size { w: existing.w.max(new.w), h: existing.h + line + new.h }) {
        Ok(Axis::Column)
    } else {
        Err(NoRoom)
    }
}
