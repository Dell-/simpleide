//! Random operations keep the layout invariants and the preview rules.
use std::collections::HashMap;

use layout::{Axis, Home, ItemId, Layout, PanelId, Target};

mod common;
use common::*;

fn all_items(l: &Layout) -> Vec<ItemId> {
    KINDS.iter().flat_map(|k| l.panels_of(*k)).flat_map(|p| l.panel(p).unwrap().items().to_vec()).collect()
}

fn position(l: &Layout, p: PanelId, item: ItemId) -> usize {
    l.panel(p).unwrap().items().iter().position(|x| *x == item).unwrap()
}

fn run(seed: u64) {
    let mut rng = Rng(seed);
    let mut l = Layout::new();
    // The test's own model of the previews: panel -> its preview item.
    let mut model: HashMap<PanelId, ItemId> = HashMap::new();
    for step in 0..60u32 {
        let kind = KINDS[rng.next(2) as usize];
        let home = [Home::Below, Home::Above][rng.next(2) as usize];
        let panels: Vec<PanelId> = KINDS.iter().flat_map(|k| l.panels_of(*k)).collect();
        let items = all_items(&l);
        let panel = (!panels.is_empty()).then(|| panels[rng.next(panels.len() as u32) as usize]);
        let item = (!items.is_empty()).then(|| items[rng.next(items.len() as u32) as usize]);
        let fresh = ItemId(step + 1);
        match (rng.next(10), panel, item) {
            (0 | 1, _, _) | (_, None, _) => {
                let p = l.open_at(kind, fresh, home);
                assert_eq!(l.panel(p).expect("open_at made a panel").items(), &[fresh], "step {step}");
                assert_eq!(l.panel(p).unwrap().kind(), kind);
                assert_eq!(l.focus(), Some((p, fresh)));
            }
            (2, Some(p), _) => {
                let active = l.panel(p).unwrap().active_item();
                let at = position(&l, p, active);
                assert!(l.insert_item(p, fresh));
                assert_eq!(position(&l, p, fresh), at + 1, "step {step}: right of the active tab");
                assert_eq!(l.panel(p).unwrap().active_item(), fresh);
            }
            (3 | 4, Some(p), _) => {
                let old = model.get(&p).copied();
                assert_eq!(l.replace_preview(p, fresh), old, "step {step}: returns the replaced item");
                model.insert(p, fresh);
                let now = position(&l, p, fresh);
                assert_eq!(now, 0, "step {step}: first");
                assert!(!l.panel(p).unwrap().items().contains(&old.unwrap_or(ItemId(0))) || old.is_none());
                assert_eq!(l.panel(p).unwrap().active_item(), fresh);
            }
            (5, Some(_), _) => {
                let kept = model.values().copied().nth(rng.next(model.len().max(1) as u32) as usize).or(item);
                if let Some(x) = kept {
                    let was_preview = model.values().any(|v| *v == x);
                    assert_eq!(l.keep(x), was_preview, "step {step}");
                    model.retain(|_, v| *v != x);
                }
            }
            (6, Some(_), Some(x)) => {
                assert!(l.close_item(x).is_some());
                model.retain(|_, v| *v != x);
            }
            (7, Some(p), _) => {
                if rng.next(2) == 0 {
                    l.hide(p);
                } else {
                    l.show(p);
                }
            }
            (8, Some(p), _) => {
                let axis = [Axis::Row, Axis::Column][rng.next(2) as usize];
                l.split(p, fresh, axis);
            }
            (_, Some(p), Some(x)) => {
                let _ = l.focus_item(p, x);
            }
            _ => {}
        }
        check_invariants(&l);
        for p in KINDS.iter().flat_map(|k| l.panels_of(*k)) {
            let panel = l.panel(p).unwrap();
            assert_eq!(panel.preview(), model.get(&p).copied(), "step {step}: preview of {p:?}");
            if let Some(x) = panel.preview() {
                assert_eq!(panel.items().first(), Some(&x), "step {step}: the preview is first");
            }
        }
        for k in KINDS {
            let alive = l.panels_of(k);
            match l.target(k, home) {
                Target::Panel(p) => assert!(alive.contains(&p) && !l.is_hidden(p), "step {step}"),
                Target::Hidden(p) => assert!(alive.contains(&p) && l.is_hidden(p), "step {step}"),
                Target::New { home: h } => assert!(alive.is_empty() && h == home, "step {step}"),
            }
        }
    }
}

// Breaks: a rare order of operations leaving a dangling preview id, two previews, the index moved, or `target`
// naming a closed panel. Bugs. 40 sequences of 60 operations.
#[test]
fn random_operations_keep_the_invariants_and_the_preview_rules() {
    for seed in 1..=40u64 {
        run(seed);
    }
}
