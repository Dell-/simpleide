use update::RestartRequest;

fn with_record(name: &str) -> RestartRequest {
    RestartRequest { size: None, maximized: false, record: Some(name.to_string()) }
}

#[test]
fn round_trips_size_and_maximized() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("1234");
    for request in [
        RestartRequest { size: Some((1280.5, 800.0)), maximized: false, record: None },
        RestartRequest { size: Some((900.0, 600.0)), maximized: true, record: None },
        RestartRequest { size: None, maximized: true, record: None },
        with_record("4211-1718000000"),
        with_record(&"a".repeat(64)),
    ] {
        request.write(&path).unwrap();
        assert_eq!(RestartRequest::read(&path).unwrap(), request);
    }
}

#[test]
fn a_missing_or_garbled_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("1234");
    assert!(RestartRequest::read(&path).is_err());
    std::fs::write(&path, "width = wide\n").unwrap();
    assert!(RestartRequest::read(&path).is_err());
    std::fs::write(&path, "format = 2\nmaximized = true\n").unwrap();
    assert!(RestartRequest::read(&path).is_err());
}

#[test]
fn a_record_name_that_could_be_a_path_is_refused_at_write_and_at_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("1234");
    let long = "a".repeat(65);
    for name in ["", "a/b", "a\\b", "..", "1..2", "a\u{7}b", "a\0b", long.as_str()] {
        assert!(with_record(name).write(&path).is_err(), "written: {name:?}");
        assert!(!path.exists(), "a refused name left a file: {name:?}");
        std::fs::write(&path, format!("format = 1\nrecord = {name}\n")).unwrap();
        assert!(RestartRequest::read(&path).is_err(), "read: {name:?}");
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn a_file_of_an_earlier_build_without_a_record_reads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("1234");
    std::fs::write(&path, "format = 1\nwidth = 1280\nheight = 800\nmaximized = true\n").unwrap();
    let expected = RestartRequest { size: Some((1280.0, 800.0)), maximized: true, record: None };
    assert_eq!(RestartRequest::read(&path).unwrap(), expected);
}
