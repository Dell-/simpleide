use update::{Version, parse_version_line, version_line};

#[test]
fn parses_three_numbers() {
    assert_eq!(Version::parse("0.3.1"), Some(Version { major: 0, minor: 3, patch: 1 }));
    assert_eq!(Version::parse("12.0.40").unwrap().to_string(), "12.0.40");
}

#[test]
fn rejects_anything_but_three_numbers() {
    for bad in ["", "0.3", "0.3.1.2", "0.3.1-rc", "a.b.c", "0.3.-1", "0..1", " 0.3.1", "0.3.1\n"] {
        assert_eq!(Version::parse(bad), None, "{bad:?}");
    }
}

#[test]
fn orders_field_by_field() {
    let v = |t| Version::parse(t).unwrap();
    assert!(v("0.10.0") > v("0.9.9"));
    assert!(v("1.0.0") > v("0.99.99"));
    assert!(v("0.3.2") > v("0.3.1"));
    assert_eq!(v("0.3.1"), v("0.3.1"));
}

#[test]
fn version_line_round_trips() {
    let version = Version::parse("0.3.1").unwrap();
    assert_eq!(version_line(&version), "simple-ide 0.3.1");
    assert_eq!(parse_version_line("simple-ide 0.3.1"), Some(version));
    assert_eq!(parse_version_line("simple-ide 0.3.1\n"), Some(version));
}

#[test]
fn version_line_rejects_other_text() {
    for bad in ["", "0.3.1", "simple-ide", "simple-ide 0.3", "other 0.3.1", "simple-ide 0.3.1 extra"] {
        assert_eq!(parse_version_line(bad), None, "{bad:?}");
    }
}
