//! The descriptions of tabs with the same file name.

use std::path::PathBuf;

use editor::labels::describe;

fn paths(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
}

// Bug caught: two tabs that cannot be told apart.
#[test]
fn twins_get_their_last_folder() {
    let got = describe(&paths(&["proj/src/mod.rs", "proj/tests/mod.rs"]));
    assert_eq!(got, vec![Some("src".to_string()), Some("tests".to_string())]);
}

// Bug caught: a description for a file whose name is unique, or twins described by the whole path.
#[test]
fn a_single_file_and_the_unrelated_ones_get_no_description() {
    assert_eq!(describe(&paths(&["a/main.rs"])), vec![None]);
    let got = describe(&paths(&["a/mod.rs", "b/mod.rs", "c/other.rs"]));
    assert_eq!(got, vec![Some("a".to_string()), Some("b".to_string()), None]);
}

// Bug caught: the last folders tie and the description stops at the tie (`lib` three times), or goes further than
// the shortest ends that differ.
#[test]
fn files_whose_last_folders_tie_get_the_shortest_ends_that_differ() {
    let got = describe(&paths(&["x/a/lib/mod.rs", "x/b/lib/mod.rs", "x/c/lib/mod.rs"]));
    let want: Vec<Option<String>> = ["a/lib", "b/lib", "c/lib"].iter().map(|s| Some(s.to_string())).collect();
    assert_eq!(got, want);
}
