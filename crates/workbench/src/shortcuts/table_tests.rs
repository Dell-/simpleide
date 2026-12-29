use std::collections::BTreeMap;

use super::{Changes, Clash, Edit, Fault, Key, Kind, Level, Levels, Place, PlaceRule, Refusal, Row, System, Table};

const TEXT: Place = Place::In("text");
const TREE: Place = Place::In("tree");
const TERM: Place = Place::In("term");

fn places() -> Vec<PlaceRule> {
    vec![
        PlaceRule { id: "text", keeps: None, bare_delete: false },
        PlaceRule { id: "tree", keeps: None, bare_delete: true },
        PlaceRule { id: "term", keeps: Some(kept), bare_delete: false },
    ]
}

fn kept(key: &str) -> Option<&'static str> {
    matches!(key, "ctrl-a" | "ctrl-c").then_some("{key} goes to the program")
}

fn row(id: &'static str, place: Place, kind: Kind, keys: &[&'static str]) -> Row {
    Row { id, place, kind, keys: keys.to_vec() }
}

fn table(rows: Vec<Row>) -> Table {
    let (table, faults) = Table::new(System::Linux, places(), rows);
    assert_eq!(faults, []);
    table
}

fn key(text: &str) -> Key {
    Key::parse(text).unwrap()
}

fn keys(texts: &[&str]) -> Vec<Key> {
    texts.iter().map(|text| key(text)).collect()
}

fn changes(rows: &[(&str, &[&str])]) -> Changes {
    Changes(rows.iter().map(|(row, texts)| (row.to_string(), keys(texts))).collect::<BTreeMap<_, _>>())
}

#[test]
fn check_refuses_a_key_that_would_stop_typing_or_a_fixed_act() {
    let table = table(vec![
        row("save", TEXT, Kind::Changeable, &[]),
        row("tree-delete", TREE, Kind::Changeable, &[]),
        row("term-copy", TERM, Kind::Changeable, &[]),
        row("move", TEXT, Kind::Bound, &["ctrl-left"]),
        row("search", TEXT, Kind::Handler, &["f5"]),
        row("full-screen", Place::Anywhere, Kind::Bound, &["ctrl-cmd-f"]),
        row("interrupt", TERM, Kind::Program, &["ctrl-c"]),
    ]);
    let refused = [
        ("save", "A", Refusal::NotAKey),
        ("save", "a", Refusal::Alone),
        ("save", "enter", Refusal::Alone),
        ("save", "up", Refusal::Alone),
        ("save", "shift-a", Refusal::Alone),
        ("save", "shift-up", Refusal::Alone),
        ("save", "delete", Refusal::Alone),
        ("save", "insert", Refusal::Alone),
        ("save", "backspace", Refusal::Alone),
        ("tree-delete", "enter", Refusal::Alone),
        ("save", "ctrl-left", Refusal::Fixed { row: "move" }),
        ("save", "f5", Refusal::Fixed { row: "search" }),
        ("save", "ctrl-cmd-f", Refusal::Fixed { row: "full-screen" }),
    ];
    for (row, text, refusal) in refused {
        assert_eq!(table.check(row, text), Err(refusal), "{row}: {text}");
    }
    let accepted = [
        ("save", "f4"),
        ("save", "shift-insert"),
        ("save", "shift-delete"),
        ("save", "shift-backspace"),
        ("save", "ctrl-a"),
        ("save", "alt-a"),
        ("save", "cmd-a"),
        ("tree-delete", "delete"),
        ("tree-delete", "insert"),
        ("tree-delete", "backspace"),
        ("tree-delete", "ctrl-left"),
        ("term-copy", "ctrl-c"),
    ];
    for (row, text) in accepted {
        assert_eq!(table.check(row, text), Ok(key(text)), "{row}: {text}");
    }
}

#[test]
fn a_row_takes_its_keys_from_one_level_and_the_higher_level_wins_a_key() {
    let table = table(vec![
        row("open", Place::Window, Kind::Changeable, &["ctrl-o"]),
        row("close", Place::Window, Kind::Changeable, &["ctrl-w", "ctrl-f4"]),
        row("tree-open", TREE, Kind::Changeable, &["ctrl-o"]),
    ]);
    let takes_open: &[(&str, &[&str])] = &[("close", &["ctrl-o"])];
    let global_only = Levels { global: changes(takes_open), project: Changes::default() };
    let project_over_global = Levels { global: changes(takes_open), project: changes(&[("open", &["ctrl-o"])]) };
    let no_key_in_project = Levels { global: changes(takes_open), project: changes(&[("close", &[])]) };

    use Level::{Default, Global, Project};
    let cases: [(&Levels, Level, &str, &[&str], Level); 12] = [
        (&global_only, Project, "close", &["ctrl-o"], Global),
        (&global_only, Project, "open", &[], Default),
        (&global_only, Project, "tree-open", &["ctrl-o"], Default),
        (&global_only, Default, "close", &["ctrl-w", "ctrl-f4"], Default),
        (&global_only, Default, "open", &["ctrl-o"], Default),
        (&project_over_global, Project, "open", &["ctrl-o"], Project),
        (&project_over_global, Project, "close", &[], Global),
        (&project_over_global, Global, "open", &[], Default),
        (&project_over_global, Global, "close", &["ctrl-o"], Global),
        (&no_key_in_project, Project, "close", &[], Project),
        (&no_key_in_project, Project, "open", &["ctrl-o"], Default),
        (&no_key_in_project, Global, "close", &["ctrl-o"], Global),
    ];
    for (levels, seen, row, expected, from) in cases {
        assert_eq!(table.keys(row, levels, seen), (keys(expected), from), "{row} seen at {seen:?} with {levels:?}");
    }
    assert_eq!(table.in_force(&project_over_global).binds, [("open", key("ctrl-o")), ("tree-open", key("ctrl-o"))]);
}

#[test]
fn a_place_is_freed_of_a_window_key_that_it_keeps_or_handles() {
    let table = table(vec![
        row("w-kept", Place::Window, Kind::Changeable, &["ctrl-a"]),
        row("w-handled", Place::Window, Kind::Changeable, &["ctrl-f4"]),
        row("w-taken", Place::Window, Kind::Changeable, &["ctrl-c"]),
        row("w-bound", Place::Window, Kind::Changeable, &["ctrl-left"]),
        row("tree-menu", TREE, Kind::Handler, &["ctrl-f4", "ctrl-left"]),
        row("tree-move", TREE, Kind::Bound, &["ctrl-left"]),
        row("term-copy", TERM, Kind::Changeable, &["ctrl-c"]),
    ]);

    let free = table.in_force(&Levels::default()).free;
    assert_eq!(free, [("tree", key("ctrl-f4")), ("term", key("ctrl-a"))]);

    let moved = Levels { global: changes(&[("w-kept", &["ctrl-b"])]), project: Changes::default() };
    assert_eq!(table.in_force(&moved).free, [("tree", key("ctrl-f4"))]);
}

#[test]
fn a_mistake_in_the_rows_is_reported_and_costs_only_what_is_wrong() {
    let (table, faults) = Table::new(
        System::Linux,
        places(),
        vec![
            row("save", TEXT, Kind::Changeable, &["ctrl-s"]),
            row("save", TREE, Kind::Changeable, &["ctrl-r"]),
            row("lost", Place::In("nowhere"), Kind::Changeable, &["ctrl-l"]),
            row("bad", TEXT, Kind::Changeable, &["a", "ctrl-b"]),
            row("bad-shown", TEXT, Kind::Bound, &["nope", "f9"]),
            row("second", TEXT, Kind::Changeable, &["ctrl-s", "ctrl-t"]),
            row("on-fixed", TEXT, Kind::Changeable, &["ctrl-left"]),
            row("move", TEXT, Kind::Bound, &["ctrl-left", "tab"]),
            row("buttons", Place::Anywhere, Kind::Bound, &["tab"]),
            row("menu", TEXT, Kind::Handler, &["tab"]),
        ],
    );

    let expected = [
        Fault::TwoRows { row: "save" },
        Fault::NoPlace { row: "lost" },
        Fault::BadKey { row: "bad-shown", key: "nope" },
        Fault::BadKey { row: "bad", key: "a" },
        Fault::SameKey { row: "second", other: "save" },
        Fault::SameKey { row: "on-fixed", other: "move" },
    ];
    assert_eq!(faults, expected);
    let left = [("save", "ctrl-s"), ("bad", "ctrl-b"), ("bad-shown", "f9"), ("second", "ctrl-t")];
    for (row, kept) in left {
        assert_eq!(table.keys(row, &Levels::default(), Level::Default).0, keys(&[kept]), "{row}");
    }
    let binds = table.in_force(&Levels::default()).binds;
    assert_eq!(binds, [("save", key("ctrl-s")), ("bad", key("ctrl-b")), ("second", key("ctrl-t"))]);
}

fn edit(row: &str, texts: Option<&[&str]>) -> Edit {
    Edit { row: row.to_string(), keys: texts.map(keys), moved: Vec::new() }
}

/// The edit of a row that only loses keys to a row that is given `moved`.
fn loser(row: &str, texts: Option<&[&str]>, moved: &[&str]) -> Edit {
    Edit { moved: keys(moved), ..edit(row, texts) }
}

fn global(rows: &[(&str, &[&str])]) -> Levels {
    Levels { global: changes(rows), project: Changes::default() }
}

/// The row, the keys it is given, the levels before, the level of the change and the expected edits.
type Change<'a> = (&'a str, &'a [&'a str], &'a Levels, Level, Vec<Edit>);

#[test]
fn a_change_takes_the_key_from_every_row_of_its_place_and_is_undone() {
    let table = table(vec![
        row("save", TEXT, Kind::Changeable, &["ctrl-s"]),
        row("find", TEXT, Kind::Changeable, &["ctrl-f", "f3"]),
        row("replace", TEXT, Kind::Changeable, &["ctrl-h"]),
        row("tree-find", TREE, Kind::Changeable, &["ctrl-f"]),
    ]);
    let none = Levels::default();
    let moved = global(&[("save", &["ctrl-g"])]);
    // Two windows wrote one key: "replace" goes without it, and still holds it.
    let twice = global(&[("find", &["ctrl-k"]), ("replace", &["ctrl-k", "f2"])]);
    let in_project = Levels { global: changes(&[("save", &["ctrl-g"])]), project: Changes::default() };

    use Level::{Global, Project};
    let cases: [Change; 7] = [
        ("save", &["ctrl-s"], &none, Global, vec![edit("save", None)]),
        ("save", &["ctrl-s"], &moved, Global, vec![edit("save", None)]),
        ("save", &["ctrl-g"], &in_project, Project, vec![edit("save", None)]),
        (
            "save",
            &["ctrl-f"],
            &none,
            Global,
            vec![edit("save", Some(&["ctrl-f"])), loser("find", Some(&["f3"]), &["ctrl-f"])],
        ),
        (
            "save",
            &["ctrl-k"],
            &twice,
            Global,
            vec![
                edit("save", Some(&["ctrl-k"])),
                loser("find", Some(&[]), &["ctrl-k"]),
                loser("replace", Some(&["f2"]), &["ctrl-k"]),
            ],
        ),
        // The row that loses a key falls back to the level below when that is what is left.
        (
            "save",
            &["ctrl-k"],
            &global(&[("find", &["ctrl-f", "f3", "ctrl-k"])]),
            Global,
            vec![edit("save", Some(&["ctrl-k"])), loser("find", None, &["ctrl-k"])],
        ),
        (
            "save",
            &["ctrl-h"],
            &none,
            Project,
            vec![edit("save", Some(&["ctrl-h"])), loser("replace", Some(&[]), &["ctrl-h"])],
        ),
    ];
    for (row, given, levels, at, expected) in cases {
        assert_eq!(table.edits(row, keys(given), levels, at), expected, "{row} {given:?} at {at:?} with {levels:?}");
    }

    let before = changes(&[("find", &["ctrl-k"])]);
    let mut after = before.clone();
    let undo = after.apply(&[edit("save", Some(&["ctrl-k"])), edit("find", Some(&[]))]);
    assert_eq!(after, changes(&[("save", &["ctrl-k"]), ("find", &[])]));
    after.apply(&undo);
    assert_eq!(after, before);
    let undo = after.apply(&[edit("find", None)]);
    assert_eq!(after, Changes::default());
    after.apply(&undo);
    assert_eq!(after, before);
}

// Break: the row that loses one key drops its line and with it falls behind another row on a key it kept, or is
// raised to the project with a key that another row has, and takes it.
#[test]
fn a_row_that_loses_a_key_neither_loses_nor_takes_another() {
    let table = table(vec![
        row("terminal", Place::Window, Kind::Changeable, &["ctrl-`"]),
        row("close", Place::Window, Kind::Changeable, &["ctrl-w"]),
        row("split", Place::Window, Kind::Changeable, &[]),
    ]);
    let levels = |global: &[(&str, &[&str])], project: &[(&str, &[&str])]| Levels {
        global: changes(global),
        project: changes(project),
    };
    use Level::{Global, Project};
    let cases = [
        // The part of "terminal" was off when its default was given to "close".
        (levels(&[("terminal", &["ctrl-`", "ctrl-k"]), ("close", &["ctrl-`"])], &[]), Global),
        (levels(&[("close", &["ctrl-`"])], &[("terminal", &["ctrl-`", "ctrl-k"])]), Project),
        // Back at its global level the loser would stand behind a row that is earlier in the table.
        (levels(&[("terminal", &["f5"]), ("close", &["f5"])], &[("close", &["f5", "ctrl-k"])]), Project),
        // A project line for the loser would take "f5" from the row that has it.
        (levels(&[("terminal", &["f5"]), ("close", &["f5", "ctrl-k"])], &[]), Project),
    ];
    for (mut levels, at) in cases {
        let rows = ["terminal", "close"];
        let held = |levels: &Levels| rows.map(|row| table.keys(row, levels, Project).0);
        let mut expected = held(&levels);
        for keys in &mut expected {
            keys.retain(|held| *held != key("ctrl-k"));
        }
        let before = levels.clone();
        let edits = table.edits("split", keys(&["ctrl-k"]), &levels, at);
        let changed = if at == Global { &mut levels.global } else { &mut levels.project };
        let undo = changed.apply(&edits);
        assert_eq!(held(&levels), expected, "{before:?}");
        assert_eq!(table.keys("split", &levels, Project).0, keys(&["ctrl-k"]), "{before:?}");
        let changed = if at == Global { &mut levels.global } else { &mut levels.project };
        changed.apply(&undo);
        assert_eq!(levels, before);
    }
}

#[test]
fn of_two_rows_with_one_key_at_one_level_the_first_in_the_table_has_it() {
    let all = vec![
        row("a", TEXT, Kind::Changeable, &[]),
        row("b", TEXT, Kind::Changeable, &[]),
        row("c", TEXT, Kind::Changeable, &[]),
    ];
    let part_off = table(all[1..].to_vec());
    let part_on = table(all);

    // The line of "a" stays in the file while its part is off, and its key is given to "b".
    let read_without = global(&[("c", &["ctrl-m"])]);
    let given = part_off.edits("b", keys(&["ctrl-k"]), &read_without, Level::Global);
    let mut file = changes(&[("a", &["ctrl-k"]), ("c", &["ctrl-m"])]);
    file.apply(&given);
    assert_eq!(file, changes(&[("a", &["ctrl-k"]), ("b", &["ctrl-k"]), ("c", &["ctrl-m"])]));

    for (seen, levels) in [
        (Level::Global, Levels { global: file.clone(), project: Changes::default() }),
        (Level::Project, Levels { global: Changes::default(), project: file }),
    ] {
        let held: Vec<Vec<Key>> = ["a", "b", "c"].iter().map(|row| part_on.keys(row, &levels, seen).0).collect();
        assert_eq!(held, [keys(&["ctrl-k"]), keys(&[]), keys(&["ctrl-m"])], "seen at {seen:?}");
    }
}

#[test]
fn a_key_that_is_given_to_a_row_tells_what_it_meets() {
    let table = table(vec![
        row("save", TEXT, Kind::Changeable, &["ctrl-s"]),
        row("find", TEXT, Kind::Changeable, &["ctrl-f"]),
        row("move", TEXT, Kind::Bound, &["ctrl-left"]),
        row("close", Place::Window, Kind::Changeable, &["ctrl-w"]),
        row("open", Place::Window, Kind::Changeable, &["ctrl-o"]),
        row("term-copy", TERM, Kind::Changeable, &["ctrl-shift-c"]),
        row("interrupt", TERM, Kind::Program, &["ctrl-c", "ctrl-d"]),
    ]);
    let kept = |place| Clash::Kept { place, note: "{key} goes to the program" };

    let cases: [(&str, &str, &[Clash]); 9] = [
        ("save", "ctrl-f", &[Clash::SamePlace { row: "find" }]),
        ("save", "ctrl-left", &[]),
        ("save", "ctrl-s", &[]),
        ("close", "ctrl-f", &[Clash::InnerWins { row: "find" }]),
        ("close", "ctrl-o", &[Clash::SamePlace { row: "open" }]),
        ("find", "ctrl-w", &[Clash::WinsOver { row: "close" }]),
        ("close", "ctrl-a", &[kept("term")]),
        ("close", "ctrl-d", &[Clash::FromProgram { row: "interrupt" }]),
        ("term-copy", "ctrl-c", &[Clash::FromProgram { row: "interrupt" }]),
    ];
    for (row, text, expected) in cases {
        let got = table.clashes(row, &key(text), &Levels::default(), Level::Global);
        assert_eq!(got, expected, "{row}: {text}");
    }
    // The program keeps a kept key, and a place with its own row on the key does not.
    assert_eq!(table.clashes("close", &key("ctrl-c"), &Levels::default(), Level::Global), [kept("term")]);
    let own = global(&[("term-copy", &["ctrl-a"])]);
    let got = table.clashes("close", &key("ctrl-a"), &own, Level::Global);
    assert_eq!(got, [Clash::InnerWins { row: "term-copy" }]);
    // The row that loses the key had it over the window's row already: nothing stops working there now.
    let shadowed = global(&[("close", &["ctrl-s"])]);
    let got = table.clashes("find", &key("ctrl-s"), &shadowed, Level::Global);
    assert_eq!(got, [Clash::SamePlace { row: "save" }]);
    // The window row never had a key that the place keeps.
    let window = global(&[("close", &["ctrl-a"])]);
    assert_eq!(table.clashes("term-copy", &key("ctrl-a"), &window, Level::Global), []);
}
