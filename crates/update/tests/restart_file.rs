use update::RestartRequest;

#[test]
fn round_trips_size_and_maximized() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("1234");
    for request in [
        RestartRequest { size: Some((1280.5, 800.0)), maximized: false },
        RestartRequest { size: Some((900.0, 600.0)), maximized: true },
        RestartRequest { size: None, maximized: true },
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
