//! Regression test: an item of a restored layout that closes while the restore waits
//! for the kept files is put back into the rebuilt layout and the next frame panics.

use super::layout_keep::{ALL, two_files};
use super::*;
use crate::scratch_env::scratch;
use contract::Opening;

// Breaks (bug): `restore_layout` takes the restored terminal's id from the ids it made at once, not from the
// items that are still open; the terminal closed during the wait (here by its tab's x, as typing `exit` would) is put
// back by `rebuild_layout` and `self.tabs[&item]` panics in the next frame. The wait is always the full 5 s here
// because the kept file `b.txt` is gone.
#[gpui_kit::test]
fn a_restored_terminal_closed_during_the_wait_for_the_files_does_not_come_back_or_crash(cx: &mut TestAppContext) {
    scratch();
    let (_guard, folder) = two_files();
    let first = open_list(cx, ALL, Some(&folder));
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    first.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    first.open_file(folder.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    first.wait_until("three tabs", cx, |a, cx| a.all_tabs(cx).len() == 3);
    first.frame(cx);
    std::fs::remove_file(folder.join("b.txt")).unwrap();

    let second = open_list(cx, ALL, Some(&folder));
    assert!(second.all_tabs(cx).contains(&"sh 1".to_string()), "the restored terminal is there at once");
    second.close_tab("sh 1", cx);
    second.pass_time(7, cx);
    assert_eq!(second.all_tabs(cx), ["a.txt"], "the closed terminal stays closed and the file came back");
}
