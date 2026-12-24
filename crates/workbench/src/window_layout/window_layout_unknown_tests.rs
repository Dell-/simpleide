//! Unknown keys stay where they were.

use super::Form;
use super::window_layout_test_support::{body, decode, first_panel, recode};
use super::encode_body_bytes;

/// A canonical Record body with one unknown line after every known line kind (some lookalike keys, two in a row).
const RECORD: &str = "window = 1280 800\nx-a = 1\nmaximized = no\nx-b = 2\nside = 200\nx-c = 3\n\
split = row 10000 2\nsplits = 4\npanel = terminal 6000\nx-e = 5\nx-e2 = 5b\nhidden = yes\nx-f = 6\n\
tab = bash 1\ntabs = 7\nrestore = k1\nx-h = 8\ntab = bash 2\nrestore = k2\nx-i = 9\nactive = 1\nactive-note = 10\n\
panel = terminal 4000\ntab = bash 3\nactive = 0\nfocus = 1 0\nx-k = 11\n";

/// The Project form of the same: no restore lines, and none of the lines that followed one.
const PROJECT: &str = "window = 1280 800\nx-a = 1\nmaximized = no\nx-b = 2\nside = 200\nx-c = 3\n\
split = row 10000 2\nsplits = 4\npanel = terminal 6000\nx-e = 5\nx-e2 = 5b\nhidden = yes\nx-f = 6\n\
tab = bash 1\ntabs = 7\ntab = bash 2\nactive = 1\nactive-note = 10\n\
panel = terminal 4000\ntab = bash 3\nactive = 0\nfocus = 1 0\nx-k = 11\n";

// Break (bug): a newer build's data is lost, moved or reordered by an older one, or an unknown line
// shifts the `active` / `focus` numbering (a `tabs` or `active-note` line counted as a tab / the active line).
#[test]
fn unknown_lines_stay_with_the_line_they_follow() {
    assert_eq!(recode(RECORD, Form::Record), RECORD.as_bytes());
    assert_eq!(recode(PROJECT, Form::Project), PROJECT.as_bytes());
}

// Un-hide. Break (bug): the unknown lines of a `hidden` line that is no longer written vanish or jump to
// the next panel; they move to the line before it (the `panel` line's, after its own).
#[test]
fn unhiding_a_panel_moves_the_hidden_lines_unknowns_to_the_panel_line() {
    let mut value = decode(RECORD, Form::Record).unwrap();
    value.set_panel_hidden(0, false);
    let expected = RECORD.replace("x-e2 = 5b\nhidden = yes\nx-f = 6\n", "x-e2 = 5b\nx-f = 6\n");
    assert_eq!(String::from_utf8(encode_body_bytes(&value, Form::Record)).unwrap(), expected);
}

// Break (bug): the unknown lines of a line that is no longer written are lost when the caller changes
// the value through its public fields (the frame's mapping does), not through `set_panel_hidden`.
#[test]
fn unknowns_of_a_cleared_hidden_flag_move_to_the_panel_line() {
    let source = body("split = row 10000 1\npanel = terminal 10000\nx-p = 1\nhidden = yes\nx-h = 2\ntab = t\nactive = 0\n");
    let mut value = decode(&source, Form::Project).unwrap();
    first_panel(&mut value).hidden = false;
    let out = encode_body_bytes(&value, Form::Project);
    assert_eq!(out, body("split = row 10000 1\npanel = terminal 10000\nx-p = 1\nx-h = 2\ntab = t\nactive = 0\n").as_bytes());
    assert_eq!(recode(&String::from_utf8(out.clone()).unwrap(), Form::Project), out, "a fixed point");
}

// Break (bug): closing a panel's last tab loses the unknown lines that followed its `active` line.
#[test]
fn unknowns_of_the_active_line_survive_the_last_tab_closing() {
    let source = body("split = row 10000 1\npanel = terminal 10000\nx-p = 1\ntab = t\nx-t = 2\nactive = 0\nx-z = 3\n");
    let mut value = decode(&source, Form::Project).unwrap();
    first_panel(&mut value).tabs.clear();
    let out = encode_body_bytes(&value, Form::Project);
    assert_eq!(out, body("split = row 10000 1\npanel = terminal 10000\nx-p = 1\nx-z = 3\n").as_bytes());
    assert_eq!(recode(&String::from_utf8(out.clone()).unwrap(), Form::Project), out, "a fixed point");
    // Hidden panel with no tab: after the `hidden` line's own unknown lines.
    let hidden = body("split = row 10000 1\npanel = terminal 10000\nhidden = yes\nx-h = 1\ntab = t\nactive = 0\nx-z = 3\n");
    let mut value = decode(&hidden, Form::Project).unwrap();
    first_panel(&mut value).tabs.clear();
    assert_eq!(
        encode_body_bytes(&value, Form::Project),
        body("split = row 10000 1\npanel = terminal 10000\nhidden = yes\nx-h = 1\nx-z = 3\n").as_bytes()
    );
}
