//! The home side and the room at the narrowest window.
use layout::geometry::{NoRoom, Rect, fits_open_at};
use layout::{Home, KindId, Layout};

mod common;
use common::*;

fn rect_of(l: &Layout, kind: KindId, w: f32, h: f32) -> Rect {
    let placement = placed(l, w, h);
    let (_, r) = placement.panels.iter().find(|(p, _)| l.panel(*p).unwrap().kind() == kind).expect("kind placed");
    *r
}

// Breaks: `Above` mirrored (editor at the bottom); the existing terminal losing its third; the 1 px divider
// forgotten. Bugs. Thirds of (740 - 1), the 1000 x 740 field of a 1280 x 800 window.
#[test]
fn a_new_editor_above_a_terminal_takes_the_top_two_thirds() {
    let mut t = Layout::new();
    t.open_at(TERM, i(1), Home::Below);
    let e = t.open_at(EDIT, i(2), Home::Above);
    assert_eq!(t.panel(e).unwrap().kind(), EDIT);
    assert_eq!(t.focus(), Some((e, i(2))));
    let (er, tr) = (rect_of(&t, EDIT, 1000.0, 740.0), rect_of(&t, TERM, 1000.0, 740.0));
    assert!(approx(er.y, 0.0) && approx(er.h, 492.667) && approx(er.w, 1000.0), "{er:?}");
    assert!(approx(tr.y, 493.667) && approx(tr.h, 246.333) && approx(tr.w, 1000.0), "{tr:?}");
    let dividers = placed(&t, 1000.0, 740.0).dividers;
    assert_eq!(dividers.len(), 1);
    assert!(approx(dividers[0].line.y, 492.667) && approx(dividers[0].line.h, 1.0));
    check_invariants(&t);
}

// Breaks: the result depending on the order of opening: a terminal opened beside a shown editor must take the
// same third as the editor opened over the terminal. Bug.
#[test]
fn the_order_of_opening_does_not_change_the_places() {
    let mut a = Layout::new();
    a.open_at(TERM, i(1), Home::Below);
    a.open_at(EDIT, i(2), Home::Above);
    let mut b = Layout::new();
    b.open_at(EDIT, i(1), Home::Below);
    b.open_at(TERM, i(2), Home::Below);
    for kind in [EDIT, TERM] {
        assert_eq!(rect_of(&a, kind, 1000.0, 740.0), rect_of(&b, kind, 1000.0, 740.0), "{kind:?}");
    }
}

// Breaks: `Above` over several panels not keeping the others' proportions (the new one takes 2/3, the rest scale
// by 1/3 together). Bug.
#[test]
fn above_keeps_the_rest_together_in_the_lower_third() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    l.open_at(TERM, i(2), Home::Below); // two terminals: 2/9 and 1/3 of the first run
    let before: Vec<f32> = root_shares(&l);
    l.open_at(EDIT, i(3), Home::Above);
    let after = root_shares(&l);
    assert_eq!(after.len(), 3);
    assert!(approx(after[0], 2.0 / 3.0), "{after:?}");
    for k in 0..2 {
        assert!(approx(after[k + 1], before[k] / 3.0), "{after:?} from {before:?}");
    }
}

// Breaks: a hidden terminal dropped from the tree, or the new editor not alone while it is hidden. Bugs.
#[test]
fn an_editor_above_a_hidden_terminal_fills_the_field_until_the_terminal_shows() {
    let mut l = Layout::new();
    let t = l.open_at(TERM, i(1), Home::Below);
    l.hide(t);
    l.open_at(EDIT, i(2), Home::Above);
    let r = rect_of(&l, EDIT, 1000.0, 740.0);
    assert!(approx(r.h, 740.0) && approx(r.y, 0.0), "{r:?}");
    assert!(l.show(t));
    let (er, tr) = (rect_of(&l, EDIT, 1000.0, 740.0), rect_of(&l, TERM, 1000.0, 740.0));
    assert!(approx(er.h, 492.667) && approx(tr.h, 246.333) && approx(tr.y, 493.667), "{er:?} {tr:?}");
}

// Breaks: the minimums ignored at the narrowest window (640 x 400, work field 360 x 340): the Terminal must
// squeeze to its 140 minimum and the editor take the rest. Bug.
#[test]
fn at_the_window_minimum_the_terminal_squeezes_to_its_minimum() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    assert_eq!(l.target(EDIT, Home::Above), layout::Target::New { home: Home::Above });
    let field = field(360.0, 340.0);
    assert_eq!(fits_open_at(&l, EDIT, Home::Above, field, 1.0, &min_size), Ok(()));
    l.open_at(EDIT, i(2), Home::Above);
    let placement = placed(&l, 360.0, 340.0);
    let (er, tr) = (rect_of(&l, EDIT, 360.0, 340.0), rect_of(&l, TERM, 360.0, 340.0));
    assert_eq!((er.x, er.y, er.w, er.h), (0.0, 0.0, 360.0, 199.0));
    assert_eq!((tr.x, tr.y, tr.w, tr.h), (0.0, 200.0, 360.0, 140.0));
    assert_eq!(placement.dividers.len(), 1);
    let line = placement.dividers[0].line;
    assert_eq!((line.y, line.h), (199.0, 1.0));
}

// Breaks: "fits" answered where two minimums plus the divider (140 + 1 + 140 = 281) do not fit (the panel would be
// added below its minimum), or refused where they do. Bugs; boundary pinned from both sides.
#[test]
fn a_new_panel_that_cannot_keep_its_minimum_gets_no_room() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    for home in [Home::Above, Home::Below] {
        assert_eq!(fits_open_at(&l, EDIT, home, field(360.0, 200.0), 1.0, &min_size), Err(NoRoom), "{home:?}");
        assert_eq!(fits_open_at(&l, EDIT, home, field(360.0, 280.0), 1.0, &min_size), Err(NoRoom), "{home:?}");
        assert_eq!(fits_open_at(&l, EDIT, home, field(360.0, 281.0), 1.0, &min_size), Ok(()), "{home:?}");
        assert_eq!(fits_open_at(&l, EDIT, home, field(219.0, 800.0), 1.0, &min_size), Err(NoRoom), "{home:?}");
    }
    assert_eq!(l.item_count(EDIT), 0, "asking adds nothing");
}

// Breaks: an empty layout answering no room for the first panel when the field holds its minimum. Bug.
#[test]
fn the_first_panel_needs_only_its_own_minimum() {
    let l = Layout::new();
    assert_eq!(fits_open_at(&l, EDIT, Home::Above, field(220.0, 140.0), 1.0, &min_size), Ok(()));
    assert_eq!(fits_open_at(&l, EDIT, Home::Above, field(220.0, 139.0), 1.0, &min_size), Err(NoRoom));
}

const BESIDE: KindId = KindId(4);

fn beside_min(kind: KindId) -> layout::geometry::Size {
    if kind == BESIDE { field(300.0, 180.0) } else { field(220.0, 140.0) }
}

fn beside_rects(
    field: layout::geometry::Size, expected_panel: Rect, expected_line: Rect,
) {
    use layout::geometry::{open_beside, place};
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    assert_eq!(fits_open_at(&l, BESIDE, Home::Beside, field, 1.0, &beside_min), Ok(()));
    let new = open_beside(&mut l, BESIDE, i(2), false, field, 1.0, &beside_min).expect("the minimums fit");
    let shown = place(&l, field, 1.0, &beside_min);
    assert!(shown.panels.contains(&(new, expected_panel)), "{shown:?}");
    assert_eq!(shown.dividers.len(), 1);
    assert_eq!(shown.dividers[0].line, expected_line);
}

// Break (bug): prefer below even when right fits exactly, or allocate by the minimum widths in a roomy field.
#[test]
fn beside_prefers_right_at_the_limit_and_shares_a_roomy_field() {
    beside_rects(field(521., 321.), Rect { x: 221., y: 0., w: 300., h: 321. }, Rect { x: 220., y: 0., w: 1., h: 321. });
    beside_rects(field(801., 321.), Rect { x: 401., y: 0., w: 400., h: 321. }, Rect { x: 400., y: 0., w: 1., h: 321. });
}

// Break (bug): count the panels' widths without their divider and choose right instead of below.
#[test]
fn beside_falls_below_when_only_the_vertical_minimum_fits() {
    beside_rects(field(520., 321.), Rect { x: 0., y: 141., w: 520., h: 180. }, Rect { x: 0., y: 140., w: 520., h: 1. });
}

// Break (bug): omit the divider from vertical fit, ignore the cross-axis minimum, or open and focus on refusal.
#[test]
fn beside_refusal_is_side_effect_free_when_neither_split_fits() {
    use layout::geometry::open_beside;
    let mut l = Layout::new();
    let old = l.open_at(TERM, i(1), Home::Below);
    for size in [field(520., 320.), field(521., 179.), field(299., 321.)] {
        assert_eq!(fits_open_at(&l, BESIDE, Home::Beside, size, 1., &beside_min), Err(NoRoom));
        assert_eq!(open_beside(&mut l, BESIDE, i(2), true, size, 1., &beside_min), Err(NoRoom));
        assert_eq!(l.all_panels(), [old]);
        assert_eq!(l.focus(), Some((old, i(1))));
        assert!(matches!(l.shown_tree(), Some(layout::Shown::Panel(panel)) if panel == old));
    }
}

// Break (bug): reserve divider space for a hidden neighbour, or silently open an alone panel below its minimum.
#[test]
fn beside_with_only_hidden_neighbours_takes_the_whole_field() {
    use layout::geometry::{open_beside, place};
    let mut l = Layout::new();
    let old = l.open_at(TERM, i(1), Home::Below);
    assert!(l.hide(old));
    let short = field(300., 179.);
    assert_eq!(fits_open_at(&l, BESIDE, Home::Beside, short, 1., &beside_min), Err(NoRoom));
    assert_eq!(open_beside(&mut l, BESIDE, i(2), true, short, 1., &beside_min), Err(NoRoom));
    let exact = field(300., 180.);
    assert_eq!(fits_open_at(&l, BESIDE, Home::Beside, exact, 1., &beside_min), Ok(()));
    let new = open_beside(&mut l, BESIDE, i(2), true, exact, 1., &beside_min).unwrap();
    let shown = place(&l, exact, 1., &beside_min);
    assert_eq!(shown.panels, [(new, Rect { x: 0., y: 0., w: 300., h: 180. })]);
    assert!(shown.dividers.is_empty());
    assert!(l.is_hidden(old));
    assert!(l.close_item(i(2)).is_none(), "first item of a checked open can be pinned");
}

// Break (bug): use one visible leaf's minimum instead of the shown tree's combined width and divider.
#[test]
fn beside_uses_the_whole_shown_tree_minimum() {
    use layout::geometry::open_beside;
    let mut l = Layout::new();
    let first = l.open_at(TERM, i(1), Home::Below);
    l.split(first, i(2), layout::Axis::Row).unwrap();
    let short = field(741., 200.);
    assert_eq!(fits_open_at(&l, BESIDE, Home::Beside, short, 1., &beside_min), Err(NoRoom));
    assert_eq!(open_beside(&mut l, BESIDE, i(3), false, short, 1., &beside_min), Err(NoRoom));
    assert_eq!(fits_open_at(&l, BESIDE, Home::Beside, field(742., 200.), 1., &beside_min), Ok(()));
}
