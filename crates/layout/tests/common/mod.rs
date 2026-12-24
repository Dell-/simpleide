#![allow(dead_code)]
use layout::geometry::{Placement, Rect, Size, fits, place};
use layout::{ItemId, KindId, Layout, PanelId, Shown};
#[allow(unused_imports)]
pub use layout::Home;

pub const TERM: KindId = KindId(1);
pub const EDIT: KindId = KindId(2);
pub const KINDS: [KindId; 2] = [TERM, EDIT];

pub fn i(n: u32) -> ItemId {
    ItemId(n)
}

pub fn min_size(_kind: KindId) -> Size {
    Size { w: 220.0, h: 140.0 }
}

pub fn field(w: f32, h: f32) -> Size {
    Size { w, h }
}

pub fn placed(layout: &Layout, w: f32, h: f32) -> Placement {
    place(layout, field(w, h), 1.0, &min_size)
}

pub fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

/// Shares of the root split's shown children, in order.
pub fn root_shares(layout: &Layout) -> Vec<f32> {
    match layout.shown_tree() {
        Some(Shown::Split { children, .. }) => children.iter().map(|c| c.share).collect(),
        other => panic!("not a split: {other:?}"),
    }
}

pub fn shown_panels(node: &Shown, out: &mut Vec<PanelId>) {
    match node {
        Shown::Panel(p) => out.push(*p),
        Shown::Split { children, .. } => children.iter().for_each(|c| shown_panels(&c.node, out)),
    }
}

/// The layout invariants that the public queries can see.
pub fn check_invariants(layout: &Layout) {
    let mut all: Vec<PanelId> = Vec::new();
    let mut items = Vec::new();
    for kind in KINDS {
        let panels = layout.panels_of(kind);
        let mut count = 0;
        for p in &panels {
            let panel = layout.panel(*p).expect("listed panel exists");
            assert_eq!(panel.kind(), kind);
            assert!(!panel.items().is_empty(), "empty panel {p:?}");
            assert!(panel.items().contains(&panel.active_item()));
            count += panel.items().len();
            items.extend_from_slice(panel.items());
        }
        assert_eq!(count, layout.item_count(kind));
        all.extend(panels);
    }
    let mut unique = all.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), all.len(), "a panel listed twice");
    items.sort();
    let n = items.len();
    items.dedup();
    assert_eq!(items.len(), n, "an item in two panels");

    let mut shown = Vec::new();
    if let Some(tree) = layout.shown_tree() {
        shown_panels(&tree, &mut shown);
        check_shares(&tree);
    }
    for p in &all {
        assert_eq!(!layout.is_hidden(*p), shown.contains(p), "hidden flag and tree disagree for {p:?}");
    }
    assert_eq!(shown.len(), all.iter().filter(|p| !layout.is_hidden(**p)).count());
    if let Some((p, item)) = layout.focus() {
        assert!(shown.contains(&p), "focus on a panel that is not shown");
        assert_eq!(layout.panel(p).unwrap().active_item(), item);
    }

    for (w, h) in [(1000.0, 800.0), (300.0, 200.0), (60.0, 30.0)] {
        check_placement(layout, w, h, shown.len());
    }
}

/// In every state: the field filled, nothing overlapping, every line inside the field; the minimums only
/// where they fit.
fn check_placement(layout: &Layout, w: f32, h: f32, shown: usize) {
    let placement = placed(layout, w, h);
    assert_eq!(placement.panels.len(), shown);
    let mut rects: Vec<Rect> = placement.panels.iter().map(|(_, r)| *r).collect();
    rects.extend(placement.dividers.iter().map(|d| d.line));
    let area: f32 = rects.iter().map(|r| r.w * r.h).sum();
    if shown > 0 {
        assert!((area - w * h).abs() < 0.5, "panels and lines fill {area} of {}", w * h);
    }
    for r in &rects {
        assert!(r.w >= -0.001 && r.h >= -0.001, "negative rect {r:?}");
        assert!(r.x >= -0.01 && r.y >= -0.01 && r.x + r.w <= w + 0.01 && r.y + r.h <= h + 0.01, "outside {r:?}");
    }
    for (a, ra) in rects.iter().enumerate() {
        for rb in &rects[a + 1..] {
            let overlap = ra.x < rb.x + rb.w - 0.01
                && rb.x < ra.x + ra.w - 0.01
                && ra.y < rb.y + rb.h - 0.01
                && rb.y < ra.y + ra.h - 0.01;
            assert!(!overlap, "overlap: {ra:?} {rb:?}");
        }
    }
    if fits(layout, field(w, h), 1.0, &min_size) {
        for (p, r) in &placement.panels {
            assert!(r.w >= 219.99 && r.h >= 139.99, "{p:?} below its minimum though they fit: {r:?}");
        }
    }
}

fn check_shares(node: &Shown) {
    if let Shown::Split { children, .. } = node {
        assert!(children.len() >= 2, "a split with one child");
        let sum: f32 = children.iter().map(|c| c.share).sum();
        assert!(approx(sum, 1.0), "shares sum to {sum}");
        assert!(children.iter().all(|c| c.share > 0.0));
        children.iter().for_each(|c| check_shares(&c.node));
    }
}

/// A small deterministic generator for the seeded property tests.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self, n: u32) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as u32) % n
    }
}

/// A layout of `Terminal` panels split without regard to room, some hidden, with moved dividers: the states the sizing
/// rules must hold in.
pub fn random_layout(seed: u64) -> Layout {
    let mut rng = Rng(seed);
    let mut l = Layout::new();
    let mut panels = vec![l.open_at(TERM, i(1), Home::Below)];
    for n in 2..=(2 + rng.next(6)) {
        let source = panels[rng.next(panels.len() as u32) as usize];
        let axis = [layout::Axis::Row, layout::Axis::Column][rng.next(2) as usize];
        panels.extend(l.split(source, i(n), axis));
    }
    for p in &panels {
        if rng.next(4) == 0 && panels.iter().filter(|q| !l.is_hidden(**q)).count() > 1 {
            l.hide(*p);
        }
    }
    for _ in 0..rng.next(4) {
        let dividers = placed(&l, 1000.0, 800.0).dividers;
        if !dividers.is_empty() {
            let d = &dividers[rng.next(dividers.len() as u32) as usize];
            l.resize(&d.divider, d.shift(d.min_pos + (d.max_pos - d.min_pos) * rng.next(101) as f32 / 100.0));
        }
    }
    l
}

/// A panel id that no layout of a test knows: the 100th of a scratch layout.
pub fn unknown_panel() -> PanelId {
    let mut scratch = Layout::new();
    (0..100).map(|n| scratch.open_at(TERM, ItemId(n), Home::Below)).last().unwrap()
}
