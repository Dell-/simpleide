//! Unit tests of `Checkpoints`. Registered in `checkpoints.rs`. The text is Rust: a line is
//! `let x = 1;` unless a test puts a block comment opener or closer on it.

use std::cell::Cell;

use super::*;
use crate::highlight::{Language, class};
use crate::highlight::test_support::{all_class, builtin, class_at};

/// `n` lines of `let x = 1;` with `(line, text)` replacing some.
fn doc(n: usize, special: &[(usize, &str)]) -> Vec<String> {
    let mut lines = vec!["let x = 1;".to_string(); n];
    for (i, text) in special {
        lines[*i] = text.to_string();
    }
    lines
}

/// The state at the start of line `at` by a straight scan from line 0 with the engine itself.
fn straight(rust: &Language, lines: &[String], at: usize) -> LineState {
    let mut state = rust.initial();
    for text in &lines[..at] {
        state = rust.line(text, state, &mut Vec::new());
    }
    state
}

/// A `Checkpoints` after painting lines `0..=last` in one scan.
fn scanned(rust: &Language, lines: &[String], last: usize) -> Checkpoints {
    let mut cps = Checkpoints::new(rust.initial());
    let text = |i: usize| lines[i].as_str();
    cps.paint(rust, &text, 0, last + 1);
    cps
}

/// Break: a checkpoint missing, at the wrong line or in a wrong state (a step off by one, a stale state kept).
/// The states are compared with a straight scan; a comment open at line 70 makes some of them differ from the
/// initial one. A bug (the lines follow from the step of 64).
#[test]
fn painting_lines_records_the_checkpoints_of_every_64th_line() {
    let rust = builtin("Rust");
    let lines = doc(260, &[(70, "/* open"), (150, "close */")]);
    let cps = scanned(&rust, &lines, 200);
    assert_eq!(cps.lines(), vec![0, 64, 128, 192]);
    for at in [0, 64, 128, 192] {
        assert_eq!(cps.state_at(at), Some(straight(&rust, &lines, at)), "line {at}");
    }
    assert_ne!(cps.state_at(128), Some(rust.initial()), "line 128 is inside the comment");
    assert_eq!(cps.state_at(192), Some(rust.initial()));
}

/// Break: an edit that keeps a checkpoint after its first line (stale state), drops the one of the edited line
/// itself, or keeps too much; painting again does not give the same checkpoints. Bug: a stale state colours everything
/// below wrongly.
#[test]
fn an_edit_drops_the_checkpoints_after_its_first_line_and_painting_restores_them() {
    let rust = builtin("Rust");
    let lines = doc(260, &[(70, "/* open"), (150, "close */")]);
    let full = scanned(&rust, &lines, 200);
    let kept_after = |first: usize| {
        let mut cps = scanned(&rust, &lines, 200);
        cps.edit(first);
        cps.lines()
    };
    assert_eq!(kept_after(100), vec![0, 64]);
    assert_eq!(kept_after(64), vec![0, 64], "the state at the start of the edited line is not touched");
    assert_eq!(kept_after(63), vec![0], "an edit on line 63 can change the state at the start of line 64");
    assert_eq!(kept_after(0), vec![0]);
    assert_eq!(kept_after(191), vec![0, 64, 128], "the state at the start of line 192 comes from line 191");
    assert_eq!(kept_after(5_000), vec![0, 64, 128, 192]);

    let mut cps = scanned(&rust, &lines, 200);
    cps.edit(100);
    let text = |i: usize| lines[i].as_str();
    cps.paint(&rust, &text, 0, 201);
    assert_eq!(cps.lines(), full.lines());
    for at in full.lines() {
        assert_eq!(cps.state_at(at), full.state_at(at));
    }
}

/// Break: the start rule with the exact chain: the scan starts at the nearest checkpoint at or above, not
/// at line 0 and not at a guessed line 200 above; the comment opened at line 500 is seen at line 1,500 and only
/// lines 1,472..=1,500 are asked of the text. Bug: a whole-file scan above a far jump, or a wrong colouring.
#[test]
fn a_painted_line_starts_at_the_nearest_exact_checkpoint() {
    let rust = builtin("Rust");
    let lines = doc(1_600, &[(500, "/* open")]);
    let mut cps = scanned(&rust, &lines, 1_500);
    assert_eq!(cps.lines().len(), 24);
    assert_eq!(cps.lines().last(), Some(&1_472));

    let start = cps.start_for(1_500);
    assert_eq!((start.line, start.exact), (1_472, true));
    assert_eq!(Some(start.state), cps.state_at(1_472));
    assert_ne!(start.state, rust.initial());

    let (calls, lowest) = (Cell::new(0), Cell::new(usize::MAX));
    let text = |i: usize| {
        calls.set(calls.get() + 1);
        lowest.set(lowest.get().min(i));
        lines[i].as_str()
    };
    let painted = cps.paint(&rust, &text, 1_500, 1);
    assert!(all_class(&painted[0], 0..10, class::COMMENT), "{:?}", painted[0]);
    assert_eq!((lowest.get(), calls.get() <= 29), (1_472, true), "scanned {} lines", calls.get());

    let from_top = scanned(&rust, &lines, 200);
    assert_eq!(from_top.start_for(130).line, 128);
    assert_eq!(from_top.start_for(128).line, 128);
    assert!(from_top.start_for(130).exact);
    // Only the line-0 checkpoint: 1,500 lines scanned from line 0.
    let fresh = Checkpoints::new(rust.initial());
    let start = fresh.start_for(1_500);
    assert_eq!((start.line, start.exact, start.state), (0, true, rust.initial()));
}

/// Break: a guessed start kept as a checkpoint; the comment seen across a gap larger than the bound (the frame
/// cost the bound prevents); the 200-line start counted from the wrong end; the border `<` for `<=`. Bug, except
/// that the colouring of line 5,000 is the accepted wrong one.
#[test]
fn a_far_line_starts_200_lines_above_in_the_initial_state_and_records_nothing() {
    let rust = builtin("Rust");
    let lines = doc(5_100, &[(2_000, "/* open")]);
    let mut cps = scanned(&rust, &lines, 200);
    assert_eq!(cps.lines(), vec![0, 64, 128, 192]);

    let start = cps.start_for(5_000);
    assert_eq!((start.line, start.state, start.exact), (4_800, rust.initial(), false));

    let (calls, lowest) = (Cell::new(0), Cell::new(usize::MAX));
    let text = |i: usize| {
        calls.set(calls.get() + 1);
        lowest.set(lowest.get().min(i));
        lines[i].as_str()
    };
    let painted = cps.paint(&rust, &text, 5_000, 1);
    assert_eq!(class_at(&painted[0], 0), Some(class::KEYWORD), "the comment is not seen: {:?}", painted[0]);
    assert_eq!((lowest.get(), calls.get()), (4_800, 201));
    assert_eq!(cps.lines(), vec![0, 64, 128, 192], "a guessed scan records no checkpoint");
    let again = cps.start_for(4_900);
    assert_eq!((again.line, again.exact), (4_700, false));

    // The border: 2,000 lines from checkpoint 192 is near, 2,001 is far.
    let near = cps.start_for(2_192);
    assert_eq!((near.line, near.exact), (192, true));
    let far = cps.start_for(2_193);
    assert_eq!((far.line, far.state, far.exact), (1_993, rust.initial(), false));
    // A far line near the top is never above line 0.
    assert_eq!(Checkpoints::new(rust.initial()).start_for(2_001).line, 1_801);
}
