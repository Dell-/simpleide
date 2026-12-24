//! The link of a process to the terminal it runs in.
use std::cell::Cell;
use std::collections::HashMap;

use claude_code::link::terminal_of;

/// `parent_of` over a table; panics once asked more than 1000 times (a walk that never ends fails, not hangs).
fn walk(pid: u32, shells: &[(u32, &'static str)], parents: &[(u32, u32)]) -> Option<&'static str> {
    let table: HashMap<u32, u32> = parents.iter().copied().collect();
    let asked = Cell::new(0);
    terminal_of(pid, shells, &|p| {
        asked.set(asked.get() + 1);
        assert!(asked.get() < 1000, "the walk does not end");
        table.get(&p).copied()
    })
}

/// A chain `1000 -> 1001 -> ... -> 1000 + n` (each pid's parent is the next).
fn chain(n: u32) -> Vec<(u32, u32)> {
    (0..n).map(|k| (1000 + k, 1001 + k)).collect()
}

/// Break: a walk that stops at the first parent, ignores the nearest shell, or never ends. A bug.
#[test]
fn the_shell_is_found_among_the_parents() {
    let parents = [(500, 450), (450, 420), (420, 400), (400, 300), (300, 200), (200, 1)];
    // One level up.
    assert_eq!(walk(450, &[(420, "A"), (999, "Z")], &parents), Some("A"));
    // Three levels up.
    assert_eq!(walk(500, &[(999, "Z"), (400, "C")], &parents), Some("C"));
    // The pid itself is a shell.
    assert_eq!(walk(500, &[(500, "S"), (400, "C")], &parents), Some("S"));
    // Two shells on the way: the nearest wins.
    assert_eq!(walk(500, &[(300, "far"), (420, "near")], &parents), Some("near"));
    // No shell on the way: outside this window.
    assert_eq!(walk(500, &[(999, "Z")], &parents), None);
    assert_eq!(walk(500, &[], &parents), None);
    // An unknown process (no parent known) ends the search.
    assert_eq!(walk(777, &[(999, "Z")], &parents), None);
}

/// Break: a walk that goes on past pid 1 (the init process's own "parent" is a shell here). A bug.
#[test]
fn the_search_stops_at_pid_1() {
    let parents = [(500, 300), (300, 1), (1, 8888)];
    assert_eq!(walk(500, &[(8888, "beyond")], &parents), None);
}

/// Break: a loop in the parent table that hangs the walk. A bug.
#[test]
fn a_loop_in_the_table_ends_the_search() {
    let parents = [(500, 501), (501, 502), (502, 501)];
    assert_eq!(walk(500, &[(999, "Z")], &parents), None);
}

/// Break: no bound, or one off by a step: 64 steps are the pid and its 63 nearest parents. A bug.
#[test]
fn the_search_is_bounded_at_64_steps() {
    // The shell is 63 parents up: the 64th pid visited.
    assert_eq!(walk(1000, &[(1063, "reached")], &chain(100)), Some("reached"));
    // 64 parents up: the 65th, never reached.
    assert_eq!(walk(1000, &[(1064, "too far")], &chain(100)), None);
}
