use super::{InForce, Key, Kind, Layout, Levels, Place, PlaceRule, Row, System, Table};

const TREE: Place = Place::In("tree");
const TERM: Place = Place::In("term");

fn kept(key: &str) -> Option<&'static str> {
    matches!(key, "ctrl-^" | "ctrl-]" | "ctrl-'").then_some("{key} goes to the program")
}

fn table(rows: Vec<Row>) -> Table {
    let places = vec![
        PlaceRule { id: "tree", keeps: None, bare_delete: true },
        PlaceRule { id: "term", keeps: Some(kept), bare_delete: false },
    ];
    let (table, faults) = Table::new(System::Linux, places, rows);
    assert_eq!(faults, []);
    table
}

fn row(id: &'static str, place: Place, kind: Kind, keys: &[&'static str]) -> Row {
    Row { id, place, kind, keys: keys.to_vec() }
}

fn key(text: &str) -> Key {
    Key::parse(text).unwrap()
}

fn reported(table: &Table, layout: Layout) -> InForce {
    table.reported(&table.in_force(&Levels::default()), layout)
}

#[test]
fn a_layout_is_known_by_the_names_its_system_tells() {
    use Layout::{AsWritten, UkrainianLinux, UkrainianWindows};
    let cases = [
        (System::Linux, "Ukrainian", UkrainianLinux),
        (System::Linux, "Ukrainian (Windows)", UkrainianLinux),
        (System::Linux, "Ukrainian (Enhanced)", AsWritten),
        (System::Linux, "Ukrainian (phonetic)", AsWritten),
        (System::Linux, "English (US)", AsWritten),
        (System::Windows, "Ukrainian", UkrainianWindows),
        (System::Windows, "Ukrainian (Enhanced)", UkrainianWindows),
        (System::Windows, "US", AsWritten),
        (System::Macos, "Ukrainian", AsWritten),
    ];
    for (system, name, layout) in cases {
        assert_eq!(Layout::of(system, name), layout, "{system:?}: {name}");
    }
}

#[test]
fn a_ukrainian_layout_records_everything_but_a_sign() {
    let others = ["ctrl-a", "ctrl-1", "f4", "shift-f3", "ctrl-pagedown", "ctrl-shift-tab", "alt-space"];
    let signs = ["ctrl-`", "ctrl-~", "ctrl--", "ctrl-,", "cmd-}", "alt-/"];
    for layout in [Layout::AsWritten, Layout::UkrainianLinux, Layout::UkrainianWindows] {
        for text in others {
            assert!(layout.can_record(&key(text)), "{layout:?}: {text}");
        }
        for text in signs {
            assert_eq!(layout.can_record(&key(text)), layout == Layout::AsWritten, "{layout:?}: {text}");
        }
    }
}

#[test]
fn under_a_ukrainian_layout_of_linux_a_sign_is_also_bound_as_its_key_reports_it() {
    let pairs = [
        ("ctrl-`", "ctrl-'"),
        ("ctrl-/", "ctrl-."),
        ("ctrl-?", "ctrl-,"),
        ("ctrl-@", "ctrl-\""),
        ("ctrl-$", "ctrl-;"),
        ("ctrl-^", "ctrl-:"),
        ("ctrl-&", "ctrl-?"),
        ("ctrl-~", "ctrl-^"),
        ("ctrl-{", "ctrl-["),
        ("ctrl-}", "ctrl-]"),
        ("ctrl-|", "ctrl-\\"),
        ("ctrl-alt-`", "ctrl-alt-'"),
        ("alt-`", "alt-'"),
    ];
    // Without Ctrl these four report something else; letters and named keys report themselves.
    let unchanged = ["alt-~", "alt-{", "alt-}", "alt-|", "ctrl-a", "ctrl-enter", "ctrl--"];
    // One table for each: beside each other, the row that is written `ctrl-^` would win it from `ctrl-~`.
    let cases = pairs.map(|(us, there)| (us, Some(there))).into_iter().chain(unchanged.map(|us| (us, None)));
    for (us, there) in cases {
        let table = table(vec![row("one", Place::Window, Kind::Changeable, &[us])]);
        let expected: Vec<_> = there.into_iter().map(|text| ("one", key(text))).collect();
        assert_eq!(reported(&table, Layout::UkrainianLinux).binds, expected, "{us}");
        for layout in [Layout::AsWritten, Layout::UkrainianWindows] {
            assert_eq!(reported(&table, layout), InForce { binds: vec![], free: vec![] }, "{layout:?}: {us}");
        }
    }
}

#[test]
fn a_reported_key_that_a_row_of_the_place_has_is_left_out() {
    let table = table(vec![
        row("toggle", Place::Window, Kind::Changeable, &["ctrl-`"]),
        row("own", Place::Window, Kind::Changeable, &["ctrl-'"]),
        row("slash", Place::Window, Kind::Changeable, &["ctrl-/"]),
        row("menu", Place::Anywhere, Kind::Bound, &["ctrl-."]),
        row("braces", Place::Window, Kind::Changeable, &["ctrl-{"]),
        row("tree-own", TREE, Kind::Changeable, &["ctrl-["]),
    ]);

    assert_eq!(reported(&table, Layout::UkrainianLinux).binds, [("braces", key("ctrl-["))]);
}

#[test]
fn a_place_keeps_a_reported_key_only_when_the_key_of_that_sign_reports_itself() {
    let table = table(vec![
        row("new-terminal", Place::Window, Kind::Changeable, &["ctrl-~"]),
        row("indent", Place::Window, Kind::Changeable, &["ctrl-}"]),
        row("outdent", Place::Window, Kind::Changeable, &["ctrl-{"]),
        row("tree-menu", TREE, Kind::Handler, &["ctrl-[", "ctrl-^"]),
        row("toggle", Place::Window, Kind::Changeable, &["ctrl-`"]),
        row("tree-toggle", TREE, Kind::Handler, &["ctrl-'"]),
        row("term-own", TERM, Kind::Changeable, &["ctrl-`"]),
    ]);

    let beside = reported(&table, Layout::UkrainianLinux);
    assert_eq!(beside.free, [("tree", key("ctrl-[")), ("tree", key("ctrl-'")), ("term", key("ctrl-]"))]);
    assert!(beside.binds.contains(&("term-own", key("ctrl-'"))));
}
