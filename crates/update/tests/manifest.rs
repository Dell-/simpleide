use update::{Manifest, ManifestError, Version};

const EXAMPLE: &str = "# simple-ide build manifest
format = 1
version = 0.3.1
commit = 0123456789abcdef0123456789abcdef01234567
published = 2026-12-11 14:05
binary = simple-ide-0.3.1
size = 74211328
note = The title bar shows the version.
note = Updates from a local folder.
";

#[test]
fn parses_a_whole_example() {
    let m = Manifest::parse(EXAMPLE).unwrap();
    assert_eq!(m.version, Version { major: 0, minor: 3, patch: 1 });
    assert_eq!(m.commit.as_deref(), Some("0123456789abcdef0123456789abcdef01234567"));
    assert_eq!(m.published.as_deref(), Some("2026-12-11 14:05"));
    assert_eq!(m.binary, "simple-ide-0.3.1");
    assert_eq!(m.size, 74211328);
    assert_eq!(m.notes, ["The title bar shows the version.", "Updates from a local folder."]);
}

#[test]
fn each_required_key_is_required() {
    for key in ["format", "version", "binary", "size"] {
        let text: String =
            EXAMPLE.lines().filter(|l| !l.starts_with(&format!("{key} "))).map(|l| format!("{l}\n")).collect();
        assert!(Manifest::parse(&text).is_err(), "without {key}");
    }
}

#[test]
fn optional_keys_may_be_missing() {
    let m = Manifest::parse("format = 1\nversion = 0.3.1\nbinary = simple-ide\nsize = 5\n").unwrap();
    assert_eq!((m.commit, m.published, m.notes), (None, None, vec![]));
}

#[test]
fn format_two_is_refused() {
    let text = EXAMPLE.replace("format = 1", "format = 2");
    assert_eq!(Manifest::parse(&text), Err(ManifestError::UnsupportedFormat("2".into())));
}

#[test]
fn bad_values_are_refused() {
    assert!(Manifest::parse(&EXAMPLE.replace("version = 0.3.1", "version = 0.3")).is_err());
    assert!(Manifest::parse(&EXAMPLE.replace("size = 74211328", "size = big")).is_err());
}

#[test]
fn unknown_keys_and_comments_are_ignored() {
    let text = format!("{EXAMPLE}future = yes\n\n# more\n");
    assert_eq!(Manifest::parse(&text), Manifest::parse(EXAMPLE));
}

#[test]
fn a_line_without_equals_is_refused() {
    assert!(Manifest::parse(&format!("{EXAMPLE}garbage\n")).is_err());
}

#[test]
fn write_then_parse_is_equal() {
    let m = Manifest::parse(EXAMPLE).unwrap();
    assert_eq!(Manifest::parse(&m.write()), Ok(m));
    let bare = Manifest::parse("format = 1\nversion = 1.2.3\nbinary = simple-ide\nsize = 1\n").unwrap();
    assert_eq!(Manifest::parse(&bare.write()), Ok(bare));
}

#[test]
fn errors_say_what_is_wrong_in_plain_words() {
    fn is_error<E: std::error::Error>(_: &E) {}
    for (error, text) in [
        (ManifestError::Syntax(3), "line 3 is not `key = value`"),
        (ManifestError::UnsupportedFormat("2".into()), "unsupported format 2"),
        (ManifestError::Missing("size"), "missing key `size`"),
        (ManifestError::Invalid("version"), "invalid value of `version`"),
    ] {
        is_error(&error);
        assert_eq!(error.to_string(), text);
    }
}

#[test]
fn a_later_line_overrides_an_earlier_one() {
    let text = EXAMPLE.replace("size = 74211328\n", "size = 1\nsize = 74211328\n");
    assert_eq!(Manifest::parse(&text).unwrap().size, 74211328);
}
