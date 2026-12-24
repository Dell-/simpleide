//! The words of a file kind's icon live here (AR-6), letter for letter; the expected strings are written by hand.

use workbench::kind_text::{IconState, tooltip};

// Breaks: a changed tooltip word, a state mapped to another state's text, the kind's name hard-coded to "Editor" (a
// second file kind would then say "Editor"), the count not used. Each state
// is pinned once, with a name that is not "Editor".
#[test]
fn the_tooltip_of_each_icon_state_has_the_kinds_name_and_count() {
    let table = [
        (IconState::Absent, 0, "Notes - no file is open"),
        (IconState::Hidden, 3, "Show Notes - 3 open"),
        (IconState::Shown, 3, "Focus Notes"),
        (IconState::Focused, 3, "Hide Notes"),
        (IconState::NoRoom, 3, "Show Notes: not enough room"),
    ];
    for (state, open, want) in table {
        assert_eq!(tooltip("Notes", state, open), want, "{state:?}");
    }
}
