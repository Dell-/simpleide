//! Hostile input and the limits' edges: an error, in bounded time, without a stack overflow.

use super::window_layout_test_support::{HEADER, body, decode, error_line};
use super::{Form, decode_body_bytes};
use std::time::{Duration, Instant};

fn one_panel(kind: &str) -> String {
    body(&format!("split = row 10000 1\npanel = {kind} 10000\n"))
}

fn ok(text: &str, form: Form) {
    if let Err(error) = decode(text, form) {
        panic!("expected a value, got {error:?} for {:?}", &text[..text.len().min(200)]);
    }
}

fn bad(text: &str, form: Form) {
    error_line(text.as_bytes(), form);
}

// Break (bug): a cloned repository's layout names a program or path as a kind, a label carries control
// characters, a number wraps or is huge: the file must be unreadable, never a value with the field.
#[test]
fn hostile_values_are_errors() {
    // Controls: the same shapes with good values are readable (a stub that refuses everything fails here).
    ok(&one_panel("terminal"), Form::Project);
    ok(&body("split = row 10000 1\npanel = a 10000\ntab = bash 1\n"), Form::Project);
    let long_kind = "a".repeat(33);
    for kind in ["rm -rf /", "/bin/sh", "../x", "a b", "A", "1a", &long_kind] {
        bad(&one_panel(kind), Form::Project);
    }
    for label in ["a\x07b", "a\\nb", &"a".repeat(129)] {
        bad(&body(&format!("split = row 10000 1\npanel = a 10000\ntab = {label}\n")), Form::Project);
    }
    for size in ["0 0", "99999999 5", "4294967296 5", "65536 5", "5 0", "-1 5", "5"] {
        bad(&format!("window = {size}\nmaximized = no\nside = 1\n"), Form::Project);
    }
    for side in ["65536", "-1", "x"] {
        bad(&format!("window = 5 5\nmaximized = no\nside = {side}\n"), Form::Project);
    }
    bad(&body("split = diagonal 10000 1\npanel = a 10000\n"), Form::Project);
}

// Structure. Break (bug): counts that do not match the lines, a second root, a second `window`, a tab with
// no panel make a value that does not describe the file (and a later save loses data).
#[test]
fn malformed_structure_is_an_error() {
    ok(&body("split = row 10000 2\npanel = a 5000\npanel = a 5000\n"), Form::Project);
    let cases = [
        "split = row 10000 3\npanel = a 5000\npanel = a 5000\n",
        "split = row 10000 1\npanel = a 10000\npanel = a 10000\n",
        "panel = a 10000\npanel = a 10000\n",
        "tab = x\n",
        "split = row 10000 1\ntab = x\npanel = a 10000\n",
        "window = 5 5\n",
        "split = row 10000 1\npanel = a 10000\nactive = 0\n",
    ];
    for tail in cases {
        bad(&body(tail), Form::Project);
    }
}

// Size. Break (bug): a hostile file freezes or crashes the app: a recursive decoder overflows the stack on a
// deep chain, a count is trusted for an allocation, a huge line or a million lines are held without a limit.
#[test]
fn huge_inputs_fail_fast_without_overflow() {
    let start = Instant::now();
    ok(&splits(3), Form::Project);
    let mut deep = String::from(HEADER);
    for _ in 0..10_000 {
        deep.push_str("split = row 10000 1\n");
    }
    deep.push_str("panel = a 10000\n");
    bad(&deep, Form::Project);
    bad(&body("split = row 10000 1000000\npanel = a 10000\n"), Form::Project);
    let mut many = String::from(HEADER);
    many.push_str("split = row 10000 1000000\n");
    for _ in 0..1_000_000 {
        many.push_str("panel = a 0\n");
    }
    bad(&many, Form::Project);
    let mut unknown = String::from(HEADER);
    for _ in 0..1_000_000 {
        unknown.push_str("future = 1\n");
    }
    bad(&unknown, Form::Project);
    let mut two_thousand = String::from(HEADER);
    for _ in 0..2000 {
        two_thousand.push_str("future = 1\n");
    }
    bad(&two_thousand, Form::Project);
    bad(&format!("{HEADER}future = {}\n", "a".repeat(1 << 20)), Form::Project);
    assert!(start.elapsed() < Duration::from_secs(20), "took {:?}", start.elapsed());
}

fn splits(children: usize) -> String {
    let mut tail = format!("split = row 10000 {children}\n");
    for _ in 0..children {
        tail.push_str("panel = a 19\n");
    }
    body(&tail)
}

fn panel_with_tabs(tabs: usize) -> String {
    let mut tail = String::from("split = row 10000 1\npanel = a 10000\n");
    for i in 0..tabs {
        tail.push_str(&format!("tab = t{i}\n"));
    }
    body(&tail)
}

// The limits (named constants), each at its edge: the last accepted value and the first refused.
// Break (bug): an off-by-one in a limit, so a legal layout is refused or a hostile one fits.
#[test]
fn limits_are_exact_at_the_edge() {
    ok("window = 65535 65535\nmaximized = yes\nside = 0\n", Form::Project);
    ok("window = 1 1\nmaximized = yes\nside = 65535\n", Form::Project);
    ok(&one_panel(&"a".repeat(32)), Form::Project);
    ok(&one_panel("a-9"), Form::Project);
    ok(&body(&format!("split = row 10000 1\npanel = a 10000\ntab = {}\n", "x".repeat(128))), Form::Project);
    ok(&splits(511), Form::Project);
    bad(&splits(512), Form::Project);
    ok(&panel_with_tabs(64), Form::Project);
    bad(&panel_with_tabs(65), Form::Project);
    let five = |counts: [usize; 5]| {
        let mut tail = String::from("split = row 10000 5\n");
        for (panel, n) in counts.iter().enumerate() {
            tail.push_str("panel = a 2000\n");
            for t in 0..*n {
                tail.push_str(&format!("tab = p{panel}t{t}\n"));
            }
        }
        body(&tail)
    };
    ok(&five([52, 51, 51, 51, 51]), Form::Project);
    bad(&five([52, 52, 51, 51, 51]), Form::Project);
    let chain = |depth: usize| {
        let mut tail = String::new();
        for _ in 0..depth {
            tail.push_str("split = row 10000 1\n");
        }
        tail.push_str("panel = a 10000\n");
        body(&tail)
    };
    ok(&chain(5), Form::Project);
    ok(&chain(31), Form::Project); // 31 splits and the panel: depth 32
    bad(&chain(32), Form::Project); // depth 33
    bad(&chain(40), Form::Project);
    let key = |n: usize| body(&format!("split = row 10000 1\npanel = a 10000\ntab = t\nrestore = {}\n", "k".repeat(n)));
    ok(&key(256), Form::Record);
    bad(&key(257), Form::Record);
    let unknown = |n: usize| format!("{HEADER}{}", "future = 1\n".repeat(n));
    // One unknown line is at most 4096 bytes, key and value: `future` is 6.
    let long = |n: usize| format!("{HEADER}future = {}\n", "v".repeat(n));
    ok(&long(4090), Form::Project);
    bad(&long(4091), Form::Project);
    ok(&unknown(1024), Form::Project);
    bad(&unknown(1025), Form::Project);
    assert!(decode_body_bytes(b"", Form::Project).is_err());
}
