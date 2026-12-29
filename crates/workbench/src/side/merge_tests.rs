//! The merge rule of a write and two windows.

use super::fixtures_tests::*;
use super::*;
use crate::test_limits::in_bounds;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A window read `panel = a, panel = b` (the baseline); a newer build then added three unknown lines and its own
/// header; the file on disk is returned with that baseline.
fn newer_build_added_lines(project: &Path) -> Baseline {
    put(project, &file_bytes(&["panel = a", "panel = b"]));
    let baseline = read(project, CONCERN).unwrap().unwrap().baseline().unwrap();
    let newer = "# written by a newer build\nformat = 1\nx-top = 1\npanel = a\nx-mid = 2\npanel = b\nx-end = 3\n";
    put(project, newer.as_bytes());
    baseline
}

// Break: the store drops lines it does not own (bug: a newer build's keys lost by an older one), or puts them
// at the wrong place; the expectation is the merge rule, a bug if it fails.
#[test]
fn lines_another_window_added_stay_where_the_owned_count_puts_them_when_owned_lines_grow() {
    let project = project();
    let baseline = newer_build_added_lines(project.path());
    let new = doc(&[("panel", "a"), ("panel", "b"), ("panel", "c")]);
    write(project.path(), CONCERN, &new, Some(&baseline)).unwrap();
    // x-end followed two owned lines, so it follows the second one; the comment is the new document's.
    let want = file_bytes(&["x-top = 1", "panel = a", "x-mid = 2", "panel = b", "x-end = 3", "panel = c"]);
    assert_eq!(disk(project.path()), want);
}

// Break: a clamp missing (the store panics or loses a line when fewer owned lines are left than preceded the
// unknown line), or an owned line the document dropped coming back.
#[test]
fn lines_another_window_added_clamp_to_the_end_when_owned_lines_shrink() {
    let project = project();
    let baseline = newer_build_added_lines(project.path());
    write(project.path(), CONCERN, &doc(&[("panel", "a")]), Some(&baseline)).unwrap();
    let want = file_bytes(&["x-top = 1", "panel = a", "x-mid = 2", "x-end = 3"]);
    assert_eq!(disk(project.path()), want);
}

// Break: with no baseline (no file at the read) the store forgets the unknown lines of the file that appeared since.
#[test]
fn with_no_baseline_every_unknown_line_of_the_current_file_is_kept() {
    let project = project();
    put(project.path(), &file_bytes(&["x-top = 1", "panel = a", "x-mid = 2", "panel = b", "x-end = 3"]));
    write(project.path(), CONCERN, &doc(&[("panel", "z")]), None).unwrap();
    let want = file_bytes(&["x-top = 1", "panel = z", "x-mid = 2", "x-end = 3"]);
    assert_eq!(disk(project.path()), want);
}

// Break: the "not in the baseline" test done as a set (one equal line in the baseline hides every equal line of the
// file); the rule counts once per occurrence.
#[test]
fn an_unknown_line_equal_to_a_baseline_line_is_counted_once_per_occurrence() {
    let project = project();
    put(project.path(), &file_bytes(&["panel = a", "x = 1"]));
    let baseline = read(project.path(), CONCERN).unwrap().unwrap().baseline().unwrap();
    put(project.path(), &file_bytes(&["panel = a", "x = 1", "x = 1"]));
    write(project.path(), CONCERN, &doc(&[("panel", "a"), ("panel", "b")]), Some(&baseline)).unwrap();
    // One `x = 1` was the baseline's and stays dropped; the other one is another window's and is put back.
    assert_eq!(disk(project.path()), file_bytes(&["panel = a", "x = 1", "panel = b"]));
}

// Break: a closed panel's unknown lines re-attached to another panel's line (the store keeps every unknown line,
// ignoring the baseline); a newer build would read them as that panel's own. A bug if it fails.
#[test]
fn unknown_lines_the_baseline_held_stay_dropped_with_their_panel() {
    let project = project();
    put(project.path(), &file_bytes(&["panel = a", "x1 = 1", "x2 = 2", "panel = b"]));
    let baseline = read(project.path(), CONCERN).unwrap().unwrap().baseline().unwrap();
    write(project.path(), CONCERN, &doc(&[("panel", "b")]), Some(&baseline)).unwrap();
    assert_eq!(disk(project.path()), file_bytes(&["panel = b"]));
}

// Break: the same, when only the unknown lines go and every owned line stays.
#[test]
fn unknown_lines_the_baseline_held_stay_dropped_when_only_they_are_dropped() {
    let project = project();
    put(project.path(), &file_bytes(&["panel = a", "x1 = 1", "x2 = 2"]));
    let baseline = read(project.path(), CONCERN).unwrap().unwrap().baseline().unwrap();
    let result = write(project.path(), CONCERN, &doc(&[("panel", "a")]), Some(&baseline)).unwrap();
    assert!(matches!(result, Written::Replaced(_)), "the bytes differ from the baseline: {result:?}");
    assert_eq!(disk(project.path()), file_bytes(&["panel = a"]));
}

// Break: two windows write the file in place or through one shared half-written temporary file: a reader
// sees a mix or a partial file, or the final file is neither document. A bug if it fails.
#[test]
fn two_windows_writing_at_once_leave_one_whole_document_and_readers_never_fail() {
    let project = project();
    let a_value = "a".repeat(4000);
    let b_value = "b".repeat(4000);
    let doc_a = doc(&[("panel", &a_value), ("width", "1")]);
    let doc_b = doc(&[("panel", &b_value), ("width", "2")]);
    let finished = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(30);
    let read_failures = std::thread::scope(|scope| {
        let reader = scope.spawn(|| {
            let mut failures = Vec::new();
            let mut rounds = 0;
            while !finished.load(Ordering::SeqCst) && rounds < 20_000 && Instant::now() < deadline {
                rounds += 1;
                match read(project.path(), CONCERN) {
                    Ok(None) => {}
                    Ok(Some(document)) => {
                        let pairs = pairs_of(&document);
                        let whole = pairs == kv(&[&format!("panel = {a_value}"), "width = 1"])
                            || pairs == kv(&[&format!("panel = {b_value}"), "width = 2"]);
                        if !whole {
                            failures.push(format!("a mixed or partial document of {} pairs", pairs.len()));
                        }
                    }
                    Err(error) => failures.push(format!("{error:?}")),
                }
            }
            failures
        });
        let writers: Vec<_> = [&doc_a, &doc_b]
            .into_iter()
            .map(|document| {
                scope.spawn(|| {
                    for _ in 0..20 {
                        let _ = write(project.path(), CONCERN, document, None);
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        finished.store(true, Ordering::SeqCst);
        reader.join().unwrap()
    });
    assert!(read_failures.is_empty(), "a reader saw: {read_failures:?}");
    let on_disk = disk(project.path());
    let want_a = file_bytes(&[&format!("panel = {a_value}"), "width = 1"]);
    let want_b = file_bytes(&[&format!("panel = {b_value}"), "width = 2"]);
    assert!(on_disk == want_a || on_disk == want_b, "the file is neither document ({} bytes)", on_disk.len());
    assert_eq!(names(&project.path().join(".side")), BTreeSet::from(["layout".to_string()]));
}

// Break: a put-back line is inserted at its index in the new document instead of after the n-th OWNED line;
// a document that carries a non-owned pair (the layout keeps a newer build's lines in the value) shifts the index and
// the line lands after another owned line, where a newer build reads it as that line's own. A bug if it fails.
#[test]
fn a_put_back_line_follows_the_same_number_of_owned_lines_when_the_document_carries_unknown_pairs() {
    let project = project();
    put(project.path(), &file_bytes(&["panel = a", "x1 = 1", "panel = b"]));
    let baseline = read(project.path(), CONCERN).unwrap().unwrap().baseline().unwrap();
    // Another window appends `y = 9` after the second owned line.
    put(project.path(), &file_bytes(&["panel = a", "x1 = 1", "panel = b", "y = 9"]));
    let new = doc(&[("panel", "a"), ("x1", "1"), ("panel", "b"), ("panel", "c")]);
    write(project.path(), CONCERN, &new, Some(&baseline)).unwrap();
    assert_eq!(disk(project.path()), file_bytes(&["panel = a", "x1 = 1", "panel = b", "y = 9", "panel = c"]));
}

// Break: the same bug with the carried unknown pair BEFORE the first owned line: `y` followed one owned line, so it
// goes after `panel = a`, not before it (index 1 of the new document).
#[test]
fn a_put_back_line_skips_unknown_pairs_that_open_the_document() {
    let project = project();
    put(project.path(), &file_bytes(&["x0 = 0", "panel = a"]));
    let baseline = read(project.path(), CONCERN).unwrap().unwrap().baseline().unwrap();
    put(project.path(), &file_bytes(&["x0 = 0", "panel = a", "y = 9"]));
    let new = doc(&[("x0", "0"), ("panel", "a"), ("panel", "b")]);
    write(project.path(), CONCERN, &new, Some(&baseline)).unwrap();
    assert_eq!(disk(project.path()), file_bytes(&["x0 = 0", "panel = a", "y = 9", "panel = b"]));
}

// Break: the merge looks for each line of the file among all the others (bug: a 1 MiB file of unknown lines blocks
// the saving of keys for minutes).
#[test]
fn a_file_full_of_unknown_lines_is_merged_in_time() {
    if !in_bounds(module_path!(), "a_file_full_of_unknown_lines_is_merged_in_time") {
        return;
    }
    let lines: Pairs = (0..100_000).map(|at| (format!("x{at}"), Vec::new())).collect();
    // The other way round: a search from the start meets each line last.
    let reversed: Pairs = lines.iter().rev().cloned().collect();
    let baseline = Baseline(render("# h", &reversed));
    let merged = merge(&Document::new("# h", &[], Vec::new()), lines.clone(), Some(&baseline));
    assert_eq!(merged, []);
}

// Break: each line of the file is compared with each owned name (bug: a file of refused names makes a write
// quadratic).
#[test]
fn a_file_of_as_many_owned_names_is_merged_in_time() {
    if !in_bounds(module_path!(), "a_file_of_as_many_owned_names_is_merged_in_time") {
        return;
    }
    let names: Vec<String> = (0..100_000).map(|at| format!("x{at}")).collect();
    let owned: Vec<&str> = names.iter().map(String::as_str).collect();
    let current: Pairs = (0..100_000).map(|at| (format!("y{at}"), Vec::new())).collect();
    let merged = merge(&Document::new("# h", &owned, Vec::new()), current.clone(), None);
    assert_eq!(merged, current);
}
