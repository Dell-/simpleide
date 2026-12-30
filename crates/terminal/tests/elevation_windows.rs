//! The rights of the window, asked of a real Windows.
#![cfg(all(windows, feature = "test-support"))]

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::Command;

use terminal::host::{WindowRights, window_rights};
use terminal::test_transport::{set_test_failing_call, test_machine_number, test_witnesses};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenElevationType, TokenElevationTypeFull};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// `whoami` does not show the type.
fn own_elevation_type() -> i32 {
    let mut token = std::ptr::null_mut();
    // SAFETY: the pseudo handle of this process is always open.
    assert_ne!(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }, 0);
    // SAFETY: a new handle that nothing else owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let (mut kind, mut length) = (0i32, 0);
    // SAFETY: the answer is one 32-bit number.
    let asked = unsafe { GetTokenInformation(token.as_raw_handle(), TokenElevationType, (&raw mut kind).cast(), 4, &mut length) };
    assert_ne!(asked, 0);
    kind
}

fn said_by(program: &str, arguments: &[&str]) -> (bool, String) {
    let said = Command::new(program).args(arguments).output().expect("the system's program runs");
    (said.status.success(), String::from_utf8_lossy(&said.stdout).into_owned())
}

/// What the system's own programs say of this process and of the policy. Their lists name the account, so no test
/// prints them.
struct SystemsWord {
    high: bool,
    system: bool,
    administrators: bool,
    built_in: bool,
    enable_lua: Option<u32>,
    filter: Option<u32>,
}

fn policy(name: &str) -> Option<u32> {
    let key = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
    let (found, said) = said_by("reg.exe", &["query", key, "/v", name]);
    let number = said.split_whitespace().skip_while(|word| *word != "REG_DWORD").nth(1)?;
    assert!(found);
    Some(u32::from_str_radix(number.trim_start_matches("0x"), 16).expect("a number"))
}

fn systems_word() -> SystemsWord {
    let (listed, groups) = said_by("whoami.exe", &["/groups"]);
    assert!(listed);
    let (named, user) = said_by("whoami.exe", &["/user", "/fo", "csv", "/nh"]);
    assert!(named);
    let sid = user.trim().trim_end_matches('"').rsplit('"').next().unwrap_or_default();
    // True only for a group that is enabled and not there to deny, in every language of Windows.
    let question = "[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())\
        .IsInRole([Security.Principal.SecurityIdentifier]'S-1-5-32-544')";
    let (asked, in_role) = said_by("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", question]);
    assert!(asked && ["True", "False"].contains(&in_role.trim()));
    SystemsWord {
        high: groups.contains("S-1-16-12288"),
        system: groups.contains("S-1-16-16384"),
        administrators: in_role.trim() == "True",
        built_in: sid.starts_with("S-1-5-21-") && sid.ends_with("-500"),
        enable_lua: policy("EnableLUA"),
        filter: policy("FilterAdministratorToken"),
    }
}

// Bug: the token is read wrongly, and an elevated window is taken for an ordinary one.
#[test]
fn the_answer_agrees_with_the_systems_own_list_of_the_token() {
    let word = systems_word();
    let elevated = word.high || word.system;
    let always = word.high
        && word.administrators
        && (word.enable_lua == Some(0) || (word.built_in && matches!(word.filter, None | Some(0))));

    let rights = window_rights();

    println!("the rights of this window: {rights:?}, elevation type {}", own_elevation_type());
    // A token lowered from an elevated one stays of the full type without being elevated: nothing sure is known.
    let expected = match (elevated, own_elevation_type() == TokenElevationTypeFull) {
        (true, false) if always => WindowRights::AlwaysAdministrator,
        (true, _) => WindowRights::StartedAsAdministrator,
        (false, true) => WindowRights::CannotTell,
        (false, false) => WindowRights::Ordinary,
    };
    assert_eq!(rights, expected, "elevated by whoami: {elevated}");
}

// Bug: a witness of an always-administrator window is read wrongly, here of whatever window the test runs in.
#[test]
fn each_witness_agrees_with_the_systems_own_programs() {
    let word = systems_word();

    let read = test_witnesses().expect("the token answers");

    let level = &read.standing.level;
    assert_eq!(level == "S-1-16-12288", word.high, "the level High");
    assert_eq!(level == "S-1-16-16384", word.system, "the level System");
    assert_eq!(read.standing.administrators, word.administrators, "Administrators in force");
    let user = &read.standing.user;
    assert_eq!(user.starts_with("S-1-5-21-") && user.ends_with("-500"), word.built_in, "the built-in account");
    assert_eq!(read.enable_lua.expect("the value is read"), word.enable_lua);
    assert_eq!(read.filter_administrator_token.expect("the value is read"), word.filter);
}

// Bug: a value of another kind, or none, reads as a number of the policy.
#[test]
fn the_reader_of_the_policy_takes_a_number_alone() {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    assert_eq!(test_machine_number(key, "CurrentMajorVersionNumber").expect("a number"), Some(10));
    assert!(test_machine_number(key, "ProductName").is_err(), "a text");
    assert_eq!(test_machine_number(key, "simple-ide-names-nothing").expect("absent"), None);
}

// Bug: a failed read of a witness goes on as if the system had answered.
#[test]
fn any_one_failed_call_for_the_witnesses_is_no_answer() {
    // The user and the level (the token opened and asked), Administrators (the same), the two SIDs as text.
    for after in 0..8 {
        set_test_failing_call(Some(after));
        assert!(test_witnesses().is_err(), "failing from call {after}");
    }
    // Then the two values of the policy.
    for (after, read) in [(8, (false, true)), (9, (true, false)), (10, (true, true))] {
        set_test_failing_call(Some(after));
        let said = test_witnesses().expect("the token answered");
        let answered = (said.enable_lua.is_ok(), said.filter_administrator_token.is_ok());
        assert_eq!(answered, read, "failing from call {after}");
    }
    set_test_failing_call(None);
}

// Bug: a failed call of the system reads as "not elevated".
#[test]
fn any_one_failed_system_call_means_cannot_tell() {
    let true_answer = window_rights();
    // The token is opened, then asked twice.
    for after in 0..3 {
        set_test_failing_call(Some(after));
        assert_eq!(window_rights(), WindowRights::CannotTell, "failing from call {after}");
    }
    set_test_failing_call(Some(3));
    let unharmed = window_rights();
    set_test_failing_call(None);
    assert_eq!(unharmed, true_answer);
}
