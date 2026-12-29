use super::Key;

#[test]
fn a_key_is_read_in_one_spelling() {
    let accepted = [
        ("a", "a"),
        ("ctrl-a", "ctrl-a"),
        ("ctrl-alt-cmd-shift-a", "ctrl-alt-cmd-shift-a"),
        ("super-a", "cmd-a"),
        ("ctrl-win-shift-f4", "ctrl-cmd-shift-f4"),
        ("ctrl--", "ctrl--"),
        ("ctrl-,", "ctrl-,"),
        ("ctrl-1", "ctrl-1"),
        ("ctrl-~", "ctrl-~"),
        ("cmd-}", "cmd-}"),
        ("shift-insert", "shift-insert"),
        ("shift-space", "shift-space"),
        ("f1", "f1"),
        ("f12", "f12"),
        ("pagedown", "pagedown"),
    ];
    for (text, spelled) in accepted {
        assert_eq!(Key::parse(text).as_ref().map(Key::as_str), Some(spelled), "{text:?}");
    }
}

#[test]
fn what_is_no_single_known_press_is_no_key() {
    let refused = [
        "",
        " ",
        "ctrl-",
        "ctrl- ",
        "ctrl+a",
        "control-a",
        "Ctrl-a",
        "A",
        "ctrl-A",
        "shift-ctrl-a",
        "alt-ctrl-a",
        "shift-cmd-a",
        "ctrl-ctrl-a",
        "super-cmd-a",
        "ctrl-k ctrl-c",
        "shift-`",
        "shift--",
        "ctrl-shift-2",
        "f0",
        "f13",
        "return",
        "fn-a",
        "ctrl-é",
    ];
    for text in refused {
        assert_eq!(Key::parse(text), None, "{text:?}");
    }
}
