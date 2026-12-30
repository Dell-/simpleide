//! Who may reach the host's socket on a real Windows: the lists of its folder and file are the control.
#![cfg(all(windows, feature = "test-support"))]

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use terminal::test_transport::{
    Listener, Stream, check_folder, give_socket_to_user, is_own_socket, set_test_failing_call,
};

#[path = "windows_common/access.rs"]
mod access;

use access::{LOW, as_caller, own_copy, security_of, set_list, user_sid, without_the_user};

/// `WSAEACCES`.
const REFUSED: i32 = 10013;

/// Directly in the job's temporary folder: one level more and no host's socket path would fit.
fn fresh_path() -> PathBuf {
    static FOLDERS: AtomicU32 = AtomicU32::new(0);
    std::env::temp_dir().join(format!("r{}", FOLDERS.fetch_add(1, Ordering::Relaxed)))
}

fn run_folder() -> PathBuf {
    access::private_folder(&fresh_path())
}

/// The list the folder is made with, plus `more`.
fn list(more: &str) -> String {
    format!("D:P(A;OICI;FA;;;{}){more}", user_sid())
}

#[test]
fn a_folder_with_the_runtime_folders_list_and_a_socket_in_it_are_fit_and_the_users_own() {
    let folder = run_folder();
    assert_eq!(check_folder(&folder), Ok(()));
    let made = security_of(&folder);
    assert!(made.starts_with(&format!("O:{}", user_sid())), "{made}");
    assert!(made.contains("D:P") && made.matches("(A;").count() == 1, "{made}");

    let path = folder.join("s");
    let _listener = Listener::bind(&path).expect("binds");

    assert!(is_own_socket(&path));
    std::fs::write(folder.join("file"), "").unwrap();
    for other in [folder.clone(), folder.join("file"), folder.join("absent")] {
        assert!(!is_own_socket(&other), "{}", other.display());
    }
}

// Bug: a folder another account may enter or change is listened in, or "repaired" and trusted.
#[test]
fn an_unfit_folder_is_refused_with_its_reason_and_left_unchanged() {
    let inherits = run_folder().join("n");
    std::fs::create_dir(&inherits).unwrap();
    let extra = run_folder();
    set_list(&extra, &list("(A;OICI;FA;;;WD)"));
    let none = run_folder();
    set_list(&none, "D:NO_ACCESS_CONTROL");
    let cases = [
        ("one more entry", extra, "admits others"),
        ("not protected", inherits, "takes its list from the folder above"),
        ("no list", none, "has no list"),
    ];
    for (case, folder, reason) in cases {
        let before = security_of(&folder);
        let refused = check_folder(&folder).expect_err(case);
        assert!(refused.contains(reason), "{case}: {refused}");
        assert_eq!(security_of(&folder), before, "{case}");
    }
    let target = run_folder();
    let junction = fresh_path();
    let linked = Command::new("cmd.exe").args(["/d", "/c", "mklink", "/J"]).args([&junction, &target]).output().unwrap();
    assert!(linked.status.success());
    let refused = check_folder(&junction).expect_err("a junction");
    assert!(refused.contains("is a link"), "{refused}");
    // Looked at only: the system's own folder has another owner.
    let refused = check_folder(Path::new(&std::env::var_os("SystemRoot").unwrap())).expect_err("the system's");
    assert!(refused.contains("belongs to another user"), "{refused}");
}

// Bug: a socket whose own list admits others listens.
#[test]
fn a_socket_whose_list_is_not_the_users_alone_does_not_listen_and_leaves_no_file() {
    let folder = run_folder();
    set_list(&folder, &list("(A;OICI;FA;;;WD)"));
    let path = folder.join("s");

    let bound = Listener::bind(&path);

    assert_eq!(bound.err().map(|error| error.kind()), Some(io::ErrorKind::PermissionDenied));
    assert!(!path.exists() && std::fs::symlink_metadata(&path).is_err());
}

// Bug: the owner of something that is no socket is changed, through a link of whatever it points at.
#[test]
fn only_a_socket_is_given_to_the_user() {
    let folder = run_folder();
    let file = folder.join("file");
    std::fs::write(&file, "").unwrap();
    let plain = folder.join("folder");
    std::fs::create_dir(&plain).unwrap();
    let junction = fresh_path();
    let linked = Command::new("cmd.exe").args(["/d", "/c", "mklink", "/J"]).args([&junction, &plain]).output().unwrap();
    assert!(linked.status.success());

    for path in [file, plain, junction] {
        let before = security_of(&path);
        let refused = give_socket_to_user(&path).map_err(|error| error.kind());
        assert_eq!(refused, Err(io::ErrorKind::PermissionDenied), "{}", path.display());
        assert_eq!(security_of(&path), before, "{}", path.display());
    }
}

#[test]
fn giving_a_socket_to_the_user_leaves_its_list() {
    let path = run_folder().join("s");
    let _listener = Listener::bind(&path).expect("binds");
    set_list(&path, &list("(A;;FA;;;WD)"));
    let before = security_of(&path);

    give_socket_to_user(&path).expect("a socket of this user");

    assert_eq!(security_of(&path), before);
}

// Bug: the system refuses the change of the owner and the socket listens all the same. The list here is the user's
// alone, so the look that follows the step would admit it: only WRITE_OWNER is missing.
#[test]
fn a_socket_whose_owner_may_not_be_set_does_not_listen_and_leaves_no_file() {
    let folder = run_folder();
    set_list(&folder, &format!("D:P(A;OICI;0x1701ff;;;{})", user_sid()));
    let path = folder.join("s");

    let bound = Listener::bind(&path);

    assert_eq!(bound.err().map(|error| error.kind()), Some(io::ErrorKind::PermissionDenied));
    assert!(std::fs::symlink_metadata(&path).is_err());
}

// Bug: one answer of the system is ignored while the socket is given to the user or looked at, and it listens.
#[test]
fn any_one_failed_system_call_leaves_no_socket() {
    let folder = run_folder();
    let path = folder.join("s");
    let failing = |call, work: &dyn Fn() -> bool| {
        set_test_failing_call(Some(call));
        let failed = work();
        set_test_failing_call(None);
        failed
    };

    let refused = (0..100)
        .take_while(|&call| {
            let failed = failing(call, &|| Listener::bind(&path).is_err());
            if failed {
                assert!(std::fs::symlink_metadata(&path).is_err(), "a name is left at call {call}");
                assert!(Stream::connect(&path).is_err(), "connected at call {call}");
            }
            failed
        })
        .count();
    let other = folder.join("t");
    let _listener = Listener::bind(&other).expect("binds");
    let of_the_step = (0..100).take_while(|&call| failing(call, &|| give_socket_to_user(&other).is_err())).count();

    // The step: the user's token and SID, the open, the tag, the two of the descriptor, the change.
    assert_eq!(of_the_step, 7);
    // And the look after it: the open, the tag, the user's token and SID.
    assert_eq!(refused, 11);
}

// With no second account and no look at the peer: the file alone keeps a stranger and a sandbox out.
#[test]
fn a_caller_without_the_users_sid_or_at_low_integrity_cannot_connect() {
    let folder = run_folder();
    let path = folder.join("s");
    let _listener = Listener::bind(&path).expect("binds");
    as_caller(own_copy(None), || Stream::connect(&path)).expect("the user, impersonated, connects");

    for (who, token) in [("a stranger", without_the_user()), ("a sandbox", own_copy(Some(LOW)))] {
        let refused = as_caller(token, || Stream::connect(&path)).err().and_then(|error| error.raw_os_error());
        assert_eq!(refused, Some(REFUSED), "{who}");
    }
}

// Shows that the refusal above is the list's: with everyone on it the stranger is in.
#[test]
fn a_stranger_connects_to_a_socket_whose_list_was_opened_afterwards() {
    let folder = run_folder();
    let path = folder.join("s");
    let _listener = Listener::bind(&path).expect("binds");

    set_list(&path, &list("(A;;FA;;;WD)"));

    as_caller(without_the_user(), || Stream::connect(&path)).expect("the list was what refused");
}

#[test]
fn a_folder_whose_socket_path_is_too_long_in_bytes_is_refused() {
    // As many letters as would still fit if a letter were a byte; each is two.
    let base = fresh_path();
    let room = 107 - r"\terminal-host-4294967295-999".len() - base.as_os_str().len() - 1;
    let folder = base.with_file_name(format!("{}{}", base.file_name().unwrap().to_str().unwrap(), "é".repeat(room)));
    // Renamed: `run` below it would leave no room for the letters.
    std::fs::rename(run_folder(), &folder).expect("renamed");

    let refused = check_folder(&folder).expect_err("too long");

    assert!(refused.contains("too long a path"), "{refused}");
}

// Bug: the path's bytes are read by another code page, so the socket gets another name: the user whose profile folder
// has such a letter has no host, and a file is left behind.
#[test]
fn a_socket_and_a_pair_work_in_a_folder_with_letters_outside_ascii() {
    let folder = fresh_path();
    let folder = folder.with_file_name(format!("{}é\u{6f22}", folder.file_name().unwrap().to_str().unwrap()));
    let folder = access::private_folder(&folder);
    let path = folder.join("s");
    let names = || -> Vec<_> { std::fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name()).collect() };

    let listener = Listener::bind(&path).expect("binds");
    let _client = Stream::connect(&path).expect("connects");
    listener.accept().expect("accepts");
    Stream::pair_in(&folder).expect("a pair");

    assert!(is_own_socket(&path));
    assert_eq!(names(), ["s"]);
}
