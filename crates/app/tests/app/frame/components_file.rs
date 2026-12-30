//! The components file: its format joined to its place on the disk.

use std::fs;

use ::frame::choices;
use component_set::Choices;
use workbench::components_file;

// Break (bug): a switch writes the whole set it last saw, so another window's switch is lost; or it starts from an empty
// file, and another version's ids and lines are lost.
#[test]
fn a_switch_changes_the_named_parts_and_keeps_the_rest_of_the_file() {
    let home = tempfile::tempdir().unwrap();
    let file = components_file::path(home.path());
    fs::write(&file, "format = 1\nghost = off\nweird line\n").unwrap();
    choices::switch(home.path(), &[("a", false)]).unwrap();
    choices::switch(home.path(), &[("b", false)]).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "format = 1\nghost = off\nweird line\na = off\nb = off\n");
    choices::switch(home.path(), &[("a", true)]).unwrap();
    assert_eq!(choices::read(home.path()).unwrap(), Choices::off(&["b", "ghost"]));
}

// Break (bug): a file of another format is read as all on, or a read touches it, or no switch can ever be saved.
#[test]
fn a_file_of_another_format_is_an_error_at_a_read_and_is_replaced_by_a_switch() {
    let home = tempfile::tempdir().unwrap();
    let file = components_file::path(home.path());
    fs::write(&file, "format = 2\n").unwrap();
    assert_eq!(choices::read(home.path()).map_err(|error| error.path), Err(file.clone()));
    assert_eq!(fs::read_to_string(&file).unwrap(), "format = 2\n");
    choices::switch(home.path(), &[("a", false)]).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "format = 1\na = off\n");
}
