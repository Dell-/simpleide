//! The settings file's text.
use component_set::Choices;
use component_set::settings::{self, Settings};

fn choices_of(text: &str) -> Choices {
    settings::parse(text.as_bytes()).unwrap().choices().clone()
}

// Break: the round trip loses a choice, or writes another format (`format = 1`, `<id> = off`, id order). A bug.
#[test]
fn a_saved_file_reads_back_to_the_same_choices() {
    let text = Settings::default().with_choices(Choices::off(&["b", "a"])).render();
    assert_eq!(text, "format = 1\na = off\nb = off\n");
    assert_eq!(choices_of(&text), Choices::off(&["a", "b"]));
}

// Break: a save drops another version's unknown lines or ids, moves them, or keeps the off line of an id
// that was switched on. A bug.
#[test]
fn a_save_keeps_unknown_lines_and_ids_in_place() {
    let loaded = settings::parse(b"# my note\nformat = 1\nfuture = yes\nb = off\nghost = off\nweird line\n").unwrap();
    assert_eq!(loaded.choices(), &Choices::off(&["b", "ghost"]));
    // b is switched on, a is switched off; ghost (an id this build lacks) is not touched.
    assert_eq!(
        loaded.with_choices(Choices::off(&["ghost", "a"])).render(),
        "# my note\nformat = 1\nfuture = yes\nghost = off\nweird line\na = off\n"
    );
}

// Break: an unreadable file is read as "all on" without an error. A bug.
#[test]
fn text_that_is_not_utf8_or_of_another_format_is_an_error() {
    for bytes in [&[0xff, 0xfe, 0x00, 0x80, b'\n'][..], b"format = 2\nb = off\n"] {
        assert!(settings::parse(bytes).is_err(), "{bytes:?}");
    }
    assert_eq!(choices_of("format = 1\na = off\n"), Choices::off(&["a"]));
}

// Break: a file with nothing the set understands, or no file's empty text, switches something off. A bug.
#[test]
fn no_text_or_only_unknown_lines_means_every_part_on() {
    for text in ["", "# only a note\nhello world\n"] {
        assert_eq!(choices_of(text), Choices::all_on(), "{text:?}");
    }
}

// Break (bug): the reason repeats the file's own text, which may be long or written to read otherwise than it stands.
#[test]
fn the_reason_for_another_format_is_fixed_words() {
    let long = format!("\u{202e}{}", "9x".repeat(30_000));
    for (version, reason) in [
        ("2", "made by a newer version"),
        ("0", "format is below 1"),
        ("", "format is not a number"),
        (long.as_str(), "format is not a number"),
    ] {
        assert_eq!(settings::parse(format!("format = {version}\n").as_bytes()), Err(reason.to_string()));
    }
}
