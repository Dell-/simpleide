use layout::geometry::{fits_split, place};
use layout::{Axis, Layout};

mod common;
use common::*;

fn run(seed: u64) {
    let mut rng = Rng(seed);
    let mut l = Layout::new();
    let mut next_item = 1;
    let mut live: Vec<u32> = Vec::new();
    for _ in 0..300 {
        let kind = KINDS[rng.next(2) as usize];
        let panels: Vec<_> = KINDS.iter().flat_map(|k| l.panels_of(*k)).collect();
        let panel = (!panels.is_empty()).then(|| panels[rng.next(panels.len() as u32) as usize]);
        match (rng.next(10), panel) {
            (0, _) | (_, None) => {
                l.open_at(kind, i(next_item), Home::Below);
                live.push(next_item);
                next_item += 1;
            }
            (1, Some(p)) => {
                if l.add_item(p, i(next_item)) {
                    live.push(next_item);
                }
                next_item += 1;
            }
            (2 | 3, Some(_)) if !live.is_empty() => {
                let k = rng.next(live.len() as u32) as usize;
                assert!(l.close_item(i(live.swap_remove(k))).is_some());
            }
            (4, Some(p)) => {
                let axis = [Axis::Row, Axis::Column][rng.next(2) as usize];
                let field = field(1000.0, 800.0);
                if fits_split(&l, p, axis, field, 1.0, &min_size) && l.split(p, i(next_item), axis).is_some() {
                    live.push(next_item);
                }
                next_item += 1;
            }
            (5, Some(p)) => {
                l.hide(p);
            }
            (6, Some(p)) => {
                l.show(p);
            }
            (7, _) => {
                if rng.next(2) == 0 {
                    l.hide_all(kind)
                } else {
                    l.show_all(kind)
                }
            }
            (8, _) => {
                let dividers = place(&l, field(1000.0, 800.0), 1.0, &min_size).dividers;
                if !dividers.is_empty() {
                    let d = &dividers[rng.next(dividers.len() as u32) as usize];
                    let pos = d.min_pos + (d.max_pos - d.min_pos) * rng.next(101) as f32 / 100.0;
                    l.resize(&d.divider, d.shift(pos));
                }
            }
            (_, _) => {
                let dividers = place(&l, field(1000.0, 800.0), 1.0, &min_size).dividers;
                if let Some(d) = dividers.first() {
                    l.equalize(&d.divider.path);
                }
            }
        }
        check_invariants(&l);
    }
}

#[test]
fn invariants_hold_over_seeded_random_operation_sequences() {
    for seed in 1..=40 {
        run(seed);
    }
}
