use crate::os::parent_and_terminal;

// Breaks (bug): a program with a bracket or a space in its name hides the window an agent was started in.
#[test]
fn the_parent_is_read_whatever_the_program_is_called() {
    assert_eq!(parent_and_terminal("7 (sh) S 5 7 7 34816 7 4194304 1"), Some((5, true)));
    assert_eq!(parent_and_terminal("7 (a) S 1 (b) S 5 7 7 0 -1 4194304 1"), Some((5, false)));
    assert_eq!(parent_and_terminal("7 (sh"), None);
}
