//! The fixed point over seeded random values, share rounding, clamped indexes.

use super::window_layout_test_support::{Rng, body, decode, error_line, first_panel, recode};
use super::{Axis, Form, Node, Split, decode_body_bytes, encode_body_bytes};
use crate::keyvalue::{self, Line};

fn pair(key: &str, value: &[u8]) -> Line {
    Line::Pair { key: key.to_string(), value: value.to_vec() }
}

fn text(lines: &[Line]) -> String {
    String::from_utf8(keyvalue::encode(lines)).unwrap()
}

/// Random body generator: budgets keep every value inside the limits (512 nodes, 256 tabs, depth 32).
struct Gen {
    rng: Rng,
    record: bool,
    lines: Vec<Line>,
    nodes: usize,
    tabs: usize,
    panels: Vec<usize>,
}

impl Gen {
    fn unknown(&mut self) {
        if self.rng.below(5) != 0 {
            return;
        }
        let pool: [&[u8]; 7] = [b"1", b"two words", b"a=b", b"back\\slash", b"line\nbreak", b"\xff\xfe raw \x80", b""];
        let value = pool[self.rng.below(7) as usize];
        self.lines.push(pair("x-future", value));
    }

    fn share(&mut self) -> String {
        self.rng.below(10001).to_string()
    }

    fn node(&mut self, depth: usize, reserve: usize, share: String) {
        self.nodes += 1;
        let counts = [1usize, 2, 3, 7, 64];
        let n = counts[self.rng.below(5) as usize];
        if depth < 3 && self.rng.below(2) == 0 && self.nodes + reserve + n <= 500 {
            let axis = if self.rng.below(2) == 0 { "row" } else { "column" };
            self.lines.push(pair("split", format!("{axis} {share} {n}").as_bytes()));
            self.unknown();
            for i in 0..n {
                let s = self.share();
                self.node(depth + 1, reserve + (n - 1 - i), s);
            }
            return;
        }
        let kinds = ["terminal", "editor", "a1-b2", "zz-future-kind"];
        let kind = kinds[self.rng.below(4) as usize];
        self.lines.push(pair("panel", format!("{kind} {share}").as_bytes()));
        self.unknown();
        if self.rng.below(4) == 0 {
            self.lines.push(pair("hidden", b"yes"));
            self.unknown();
        }
        let wanted = self.rng.below(4) as usize;
        let count = wanted.min(250 - self.tabs);
        self.tabs += count;
        let labels = ["bash 1", "a=b", "back\\slash", "two  spaces", "caf\u{e9}", "x"];
        for t in 0..count {
            let label = labels[self.rng.below(6) as usize];
            self.lines.push(pair("tab", label.as_bytes()));
            self.unknown();
            if self.record && self.rng.below(2) == 0 {
                self.lines.push(pair("restore", format!("s-{t}").as_bytes()));
                self.unknown();
            }
        }
        if count > 0 {
            self.lines.push(pair("active", self.rng.below(count as u64).to_string().as_bytes()));
            self.unknown();
        }
        self.panels.push(count);
    }
}

fn random_body(seed: u64, record: bool) -> String {
    let mut g = Gen { rng: Rng(seed * 2 + 1), record, lines: Vec::new(), nodes: 0, tabs: 0, panels: Vec::new() };
    let w = g.rng.below(4000) + 1;
    let h = g.rng.below(4000) + 1;
    g.lines.push(pair("window", format!("{w} {h}").as_bytes()));
    g.unknown();
    g.lines.push(pair("maximized", if g.rng.below(2) == 0 { b"no" } else { b"yes" }));
    g.unknown();
    g.lines.push(pair("side", g.rng.below(500).to_string().as_bytes()));
    g.unknown();
    g.node(0, 0, "10000".to_string());
    if g.rng.below(4) != 0 {
        // Mostly valid, sometimes a missing panel or tab (dropped on decode).
        let panel = g.rng.below(g.panels.len() as u64 + 1) as usize;
        let tab = g.rng.below(4);
        g.lines.push(pair("focus", format!("{panel} {tab}").as_bytes()));
        g.unknown();
    }
    text(&g.lines)
}

/// Independent check: in every split the children's shares sum to 10,000.
fn assert_shares_sum(encoded: &str) {
    let mut stack: Vec<(usize, u32)> = Vec::new();
    for line in encoded.lines() {
        let Some((key, value)) = line.split_once(" = ") else { continue };
        if key != "split" && key != "panel" {
            continue;
        }
        let parts: Vec<&str> = value.split(' ').collect();
        let share: u32 = parts[1].parse().unwrap();
        if let Some(top) = stack.last_mut() {
            top.1 += share;
            top.0 -= 1;
            if top.0 == 0 {
                assert_eq!(top.1, 10000, "split shares in:\n{encoded}");
                stack.pop();
            }
        } else {
            assert_eq!(share, 10000, "root share");
        }
        if key == "split" {
            stack.push((parts[2].parse().unwrap(), 0));
        }
    }
    assert!(stack.is_empty(), "every split got its children");
}

// Break (bug): a file that rewrites itself at every save: shares rounded at each pass, unknown lines
// reordered, a label or value escaped differently on the second pass; or a split that does not fill 10,000.
#[test]
fn encode_decode_encode_is_a_fixed_point() {
    for seed in 0..250u64 {
        for form in [Form::Project, Form::Record] {
            let source = random_body(seed, form == Form::Record);
            let value = decode(&source, form).unwrap_or_else(|e| panic!("seed {seed}: {e:?}\n{source}"));
            let first = encode_body_bytes(&value, form);
            let again = decode_body_bytes_ok(&first, form);
            assert_eq!(encode_body_bytes(&again, form), first, "seed {seed} {form:?}");
            assert_eq!(again, value, "seed {seed} {form:?}: decoding the canonical text gives the value back");
            assert_shares_sum(&String::from_utf8(first).unwrap());
        }
    }
}

fn decode_body_bytes_ok(bytes: &[u8], form: Form) -> super::WindowLayout {
    super::decode_body_bytes(bytes, form).unwrap()
}

fn shares_of(encoded: &[u8]) -> Vec<u32> {
    String::from_utf8_lossy(encoded)
        .lines()
        .filter_map(|l| l.strip_prefix("panel = "))
        .map(|rest| rest.rsplit(' ').next().unwrap().parse().unwrap())
        .collect()
}

// Break (bug): a layout that does not fill its split (floor without the remainder), a remainder given to the
// wrong child (not the largest, a tie not to the earlier), zero shares dividing by zero, or a rounding that changes
// at every pass.
#[test]
fn shares_are_rounded_once_by_the_largest_remainder() {
    let cases: [(&[u32], &[u32]); 11] = [
        (&[1, 1, 1], &[3334, 3333, 3333]),
        (&[1, 2], &[3333, 6667]),
        (&[5000, 5000, 5000], &[3334, 3333, 3333]),
        (&[3333, 3333, 3333], &[3334, 3333, 3333]),
        (&[6000, 3000, 2000], &[5455, 2727, 1818]),
        (&[1, 1, 1, 1, 1, 1, 1], &[1429, 1429, 1429, 1429, 1428, 1428, 1428]),
        (&[0, 0, 0, 0], &[2500, 2500, 2500, 2500]),
        (&[0, 0, 0], &[3334, 3333, 3333]),
        (&[0, 10000], &[0, 10000]),
        (&[4000], &[10000]),
        (&[7000, 2000, 1000], &[7000, 2000, 1000]),
    ];
    for (input, expected) in cases {
        let mut tail = format!("split = row 10000 {}\n", input.len());
        for share in input {
            tail.push_str(&format!("panel = a {share}\n"));
        }
        let first = recode(&body(&tail), Form::Project);
        assert_eq!(shares_of(&first), expected, "{input:?}");
        let second = recode(&String::from_utf8(first.clone()).unwrap(), Form::Project);
        assert_eq!(second, first, "second pass changes nothing for {input:?}");
    }
    for bad in ["10001", "65536", "4294967296"] {
        let text = body(&format!("split = row 10000 2\npanel = a {bad}\npanel = a 0\n"));
        assert!(error_line(text.as_bytes(), Form::Project) >= 4, "share {bad}");
    }
}

// Break (bug): a one-digit slip in a hand-edited file bricks the layout (error instead of clamp / drop), or
// a bad focus is kept and points at nothing.
#[test]
fn out_of_range_indexes_are_clamped_or_dropped() {
    let make = |tail: &str| body(&format!("split = row 10000 1\npanel = terminal 10000\ntab = a\ntab = b\n{tail}"));
    assert_eq!(recode(&make("active = 5\nfocus = 0 1\n"), Form::Project), make("active = 1\nfocus = 0 1\n").as_bytes());
    assert_eq!(recode(&make("active = 0\nfocus = 9 0\n"), Form::Project), make("active = 0\n").as_bytes());
    assert_eq!(recode(&make("active = 0\nfocus = 0 7\n"), Form::Project), make("active = 0\n").as_bytes());
}

/// Encode, then decode: the encoder's output must always be readable by our own decoder (one bad value must
/// not make the whole file unreadable).
fn through_the_codec(value: &super::WindowLayout, form: Form) -> super::WindowLayout {
    let bytes = encode_body_bytes(value, form);
    decode_body_bytes(&bytes, form).unwrap_or_else(|e| panic!("{e:?} for {}", String::from_utf8_lossy(&bytes)))
}

fn one_tab() -> super::WindowLayout {
    decode(&body("split = row 10000 1\npanel = terminal 10000\ntab = t\nactive = 0\n"), Form::Project).unwrap()
}

// Break (bug): a renamed tab over 128 bytes, or with a control character, writes a body the decoder refuses, and
// the whole `.side/layout` (or the whole record) becomes unreadable. Expected: cut at a char
// boundary, control characters become spaces.
#[test]
fn encoder_keeps_labels_inside_the_limits() {
    let mut value = one_tab();
    first_panel(&mut value).tabs[0].label = "a".repeat(200);
    assert_eq!(first_panel(&mut through_the_codec(&value, Form::Project)).tabs[0].label, "a".repeat(128));
    // 1 + 100 two-byte chars = 201 bytes: the cut at 128 bytes falls inside a char, so it keeps 63 of them.
    first_panel(&mut value).tabs[0].label = format!("a{}", "\u{e9}".repeat(100));
    let label = first_panel(&mut through_the_codec(&value, Form::Project)).tabs[0].label.clone();
    assert_eq!(label, format!("a{}", "\u{e9}".repeat(63)));
    first_panel(&mut value).tabs[0].label = "a\nb\x07c".to_string();
    assert_eq!(first_panel(&mut through_the_codec(&value, Form::Project)).tabs[0].label, "a b c");
}

// Break (bug): a minimised window (restore size 0) or a huge size writes a body the decoder refuses.
#[test]
fn encoder_keeps_the_window_facts_inside_the_limits() {
    let mut value = one_tab();
    value.width = 0;
    value.height = 0;
    value.side = 70_000;
    let back = through_the_codec(&value, Form::Project);
    assert_eq!((back.width, back.height, back.side), (1, 1, 65_535));
    value.width = 70_000;
    value.height = 65_536;
    let back = through_the_codec(&value, Form::Project);
    assert_eq!((back.width, back.height), (65_535, 65_535));
}

// Break (bug): 65 tabs in one panel are written and refused on reading; the active tab beyond the limit points
// at nothing. Expected: the tabs beyond the limit are dropped, an active one takes the last place.
#[test]
fn encoder_drops_tabs_beyond_the_limit() {
    let mut value = one_tab();
    let tab = first_panel(&mut value).tabs[0].clone();
    first_panel(&mut value).tabs = vec![tab; 70];
    first_panel(&mut value).active = 10;
    let mut back = through_the_codec(&value, Form::Project);
    assert_eq!((first_panel(&mut back).tabs.len(), first_panel(&mut back).active), (64, 10));
    first_panel(&mut value).active = 69;
    let mut back = through_the_codec(&value, Form::Project);
    assert_eq!((first_panel(&mut back).tabs.len(), first_panel(&mut back).active), (64, 63));
}

// Break (bug): a split whose children were all closed is written as `split = row 10000 0`, which the decoder
// refuses. Expected: an empty split is not written.
#[test]
fn encoder_does_not_write_an_empty_split() {
    let mut value = one_tab();
    let Some(Node::Split(root)) = &mut value.root else { panic!("a split root") };
    root.children.push(Node::Split(Split { axis: Axis::Column, share: 5000, children: Vec::new(), unknown: Vec::new() }));
    let back = through_the_codec(&value, Form::Project);
    assert_eq!(back.panels().count(), 1, "the panel stays");
    value.root = Some(Node::Split(Split { axis: Axis::Row, share: 10_000, children: Vec::new(), unknown: Vec::new() }));
    assert_eq!(through_the_codec(&value, Form::Project).panels().count(), 0, "an all-empty tree is no tree");
}
