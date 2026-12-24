//! The registry reader: `sessions/<pid>.json` into live entries.
mod common;

use claude_code::registry::{self, Known};
use claude_code::state::{Status, WaitingFor};

/// The `procStart` all fixture files hold.
const START: u64 = 100_000;

fn live(_pid: u32) -> Option<u64> {
    Some(START)
}

fn status_of(registry: &registry::Registry, pid: u32) -> Option<Status> {
    registry.entries.iter().find(|e| e.pid == pid).map(|e| e.status.clone())
}

/// Break: a state read from the wrong key (`updatedAt`, `kind`), a missing `status` shown as an error or as
/// Working, `waitingFor` dropped, `name` / `nameSource` mixed into the state. A bug.
#[test]
fn the_five_registry_states_of_the_fixture() {
    let tmp = tempfile::tempdir().unwrap();
    let home = common::copy_fixture_home("2.1.346", tmp.path());
    let registry = registry::read(&home, &Known::default(), &live);

    assert_eq!(status_of(&registry, 101), Some(Status::Idle), "no status key");
    assert_eq!(status_of(&registry, 102), Some(Status::Idle), "idle");
    assert_eq!(status_of(&registry, 103), Some(Status::Working), "busy");
    assert_eq!(status_of(&registry, 104), Some(Status::Waiting(WaitingFor::DialogOpen)), "dialog open");
    assert_eq!(status_of(&registry, 105), Some(Status::Waiting(WaitingFor::PermissionPrompt)), "permission prompt");
    // The stale pair's `3.json` is live under this check and says idle; the `.key` file is no entry.
    assert_eq!(status_of(&registry, 3), Some(Status::Idle));
    assert_eq!(registry.entries.len(), 6, "one entry per session file, none for the .key file");
    assert!(registry.faults.is_empty(), "{:?}", registry.faults);

    let busy = registry.entries.iter().find(|e| e.pid == 103).unwrap();
    assert_eq!(busy.session, "00000000-0000-4000-8000-000000000103");
    assert_eq!(busy.cwd, "/p");
    assert_eq!(busy.proc_start, START);
}

/// Break: a new Claude Code version's unknown status or `waitingFor` text turning the row into an error or
/// dropping it; a pid mismatch shown as a live session. A bug.
#[test]
fn unknown_and_missing_values_degrade_and_a_pid_mismatch_is_a_fault() {
    let tmp = tempfile::tempdir().unwrap();
    let home = claude_code::home::ClaudeHome::at(tmp.path());
    let id = |n: u32| format!("00000000-0000-4000-8000-{n:012}");
    let files = [
        (201, "201.json", common::registry_json(201, &id(201), ",\"status\":\"waiting\",\"waitingFor\":\"needs a coffee\"")),
        (202, "202.json", common::registry_json(202, &id(202), ",\"status\":\"waiting\"")),
        (203, "203.json", common::registry_json(203, &id(203), ",\"status\":\"sleeping\"")),
        (204, "204.json", common::registry_json(204, &id(204), ",\"status\":\"busy\",\"future\":{\"a\":[1,{\"b\":null}]},\"x\":1.5")),
        // The name says 205, the key says 206.
        (206, "205.json", common::registry_json(206, &id(206), ",\"status\":\"busy\"")),
    ];
    for (_, name, text) in &files {
        common::write_session_file(&home, name, text);
    }
    let registry = registry::read(&home, &Known::default(), &live);

    assert_eq!(status_of(&registry, 201), Some(Status::Waiting(WaitingFor::Other("needs a coffee".to_string()))));
    assert_eq!(status_of(&registry, 202), Some(Status::Waiting(WaitingFor::Missing)));
    assert_eq!(status_of(&registry, 203), Some(Status::Idle));
    assert_eq!(status_of(&registry, 204), Some(Status::Working), "unknown keys are ignored");
    assert_eq!(status_of(&registry, 205), None);
    assert_eq!(status_of(&registry, 206), None, "a file whose name and pid key differ is never shown live");
    assert_eq!(registry.entries.len(), 4);
    assert_eq!(registry.faults.len(), 1, "the mismatch is one fault: {:?}", registry.faults);
}

/// Break: a killed session shown as running forever: the liveness or the start-time comparison
/// missing, or the comparison against another pid's start. A bug.
#[test]
fn a_stale_registry_file_is_ignored_and_a_live_one_read() {
    let tmp = tempfile::tempdir().unwrap();
    let home = common::copy_fixture_home("2.1.346", tmp.path());
    let has_3 = |answer: Option<u64>| {
        let table = move |pid: u32| if pid == 3 { answer } else { Some(START) };
        let registry = registry::read(&home, &Known::default(), &table);
        let three = registry.entries.iter().any(|e| e.pid == 3);
        // The other five stay: only pid 3 changes between the runs.
        assert_eq!(registry.entries.iter().filter(|e| e.pid != 3).count(), 5, "answer {answer:?}");
        three
    };
    assert!(!has_3(None), "no process 3: the killed session's file is stale");
    assert!(!has_3(Some(START + 1)), "pid 3 lives with another start time: reused, stale");
    assert!(has_3(Some(START)), "the pid lives and the start time equals procStart: read");
}

/// Break: a half-written file turning the whole read into a failure, dropping the other sessions, or being
/// remembered as bad so the session flickers out of the list until restart. A bug.
#[test]
fn a_file_cut_mid_write_is_skipped_now_and_read_once_complete() {
    let tmp = tempfile::tempdir().unwrap();
    let home = claude_code::home::ClaudeHome::at(tmp.path());
    let id = "00000000-0000-4000-8000-000000000301";
    let complete = common::registry_json(301, id, ",\"status\":\"busy\"");
    common::write_session_file(&home, "301.json", &complete[..complete.len() - 20]);
    common::write_session_file(&home, "302.json", "this is not json");
    common::write_session_file(&home, "303.json", &common::registry_json(303, "00000000-0000-4000-8000-000000000303", ""));

    let first = registry::read(&home, &Known::default(), &live);
    assert_eq!(status_of(&first, 301), None, "the cut file is skipped");
    assert_eq!(status_of(&first, 302), None, "the file that does not parse is skipped");
    assert_eq!(status_of(&first, 303), Some(Status::Idle), "the others are read");
    assert_eq!(first.entries.len(), 1);

    common::write_session_file(&home, "301.json", &complete);
    let second = registry::read(&home, &first.known(), &live);
    assert_eq!(status_of(&second, 301), Some(Status::Working), "read again once complete");
    assert_eq!(second.entries.len(), 2);
    // And again with what the second read knew: still there.
    let third = registry::read(&home, &second.known(), &live);
    assert_eq!(status_of(&third, 301), Some(Status::Working));
}
