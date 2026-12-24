//! Forgetting a session (it removes only the paths of its table).
mod common;

use std::fs;
use std::path::PathBuf;

use claude_code::forget::{forget, ForgetError};
use claude_code::threads;
use common::{session_files, uuid_of, World};

fn never_live(_pid: u32) -> Option<u64> {
    None
}

/// Break: the delete of one session touching another, a shared file, the registry or the scratch folder;
/// a file of the session left behind. A bug.
#[test]
fn forget_removes_the_sessions_files_and_nothing_else() {
    let world = World::new(true);
    let before = world.snapshot();
    let (in_home, in_app, in_temp) = session_files(&world.session);
    for (root, rel) in in_home.iter().map(|r| (world.home.dir(), r)).chain(in_app.iter().map(|r| (world.app.as_path(), r))).chain(in_temp.iter().map(|r| (world.temp.as_path(), r))) {
        assert!(root.join(rel).exists(), "precondition: {rel}");
    }

    forget(&world.home, &world.app, &world.folder, &world.session, &never_live).expect("forgotten");

    for rel in &in_home {
        assert!(!world.home.dir().join(rel).exists(), "{rel} is gone");
    }
    for rel in &in_app {
        assert!(!world.app.join(rel).exists(), "{rel} is gone");
    }
    for rel in &in_temp {
        assert!(!world.temp.join(rel).exists(), "{rel} is gone");
    }
    // The session's folders go too, not only their files.
    let id = &world.session;
    for dir in [format!("projects/-p/{id}"), format!("file-history/{id}"), format!("session-env/{id}")] {
        assert!(!world.home.dir().join(&dir).exists(), "{dir}");
    }
    assert!(!world.app.join(format!("claude/images/{id}")).exists());
    assert!(!world.temp.join(format!("-p/{id}")).exists());
    // Every other file, the other session's, the shared ones and the scratch folder, is byte-identical.
    assert_eq!(world.snapshot(), world.without_session(before, true));
    assert_eq!(fs::read_to_string(world.temp.join("s/1/scratchpad/note.txt")).unwrap(), "note");
    assert_eq!(fs::read_to_string(world.home.dir().join("history.jsonl")).unwrap(), "{\"display\":\"a\"}\n");
}

/// Break: `forget` taking the temporary folder from somewhere else (`/tmp`) when the home
/// has none, or failing because there is none. A bug.
#[test]
fn without_a_temporary_folder_forget_skips_that_part() {
    let world = World::new(false);
    assert_eq!(world.home.temp(), None);
    let before = world.snapshot();
    forget(&world.home, &world.app, &world.folder, &world.session, &never_live).expect("forgotten");
    let (in_home, in_app, _) = session_files(&world.session);
    assert!(in_home.iter().all(|r| !world.home.dir().join(r).exists()));
    assert!(in_app.iter().all(|r| !world.app.join(r).exists()));
    assert_eq!(world.snapshot(), world.without_session(before, false), "the temporary folder is untouched");
}

/// Break: a registry entry of another session, or a stale one (the pid lives with another start time), refusing the
/// delete; the registry file removed. A bug.
#[test]
fn a_stale_registry_entry_does_not_block_and_is_not_removed() {
    let world = World::new(true);
    let text = common::registry_json(4242, &world.session, "");
    common::write_session_file(&world.home, "4242.json", &text);
    let before = world.snapshot();
    // The pid lives, but its start time is not the file's procStart (100000): reused.
    forget(&world.home, &world.app, &world.folder, &world.session, &|pid| (pid == 4242).then_some(999)).expect("forgotten");
    assert_eq!(world.snapshot(), world.without_session(before, true));
    assert!(world.home.dir().join("sessions/4242.json").exists());
}

/// Break: a delete of a running session, or of a path built from an id that is not a UUID, or from a file's
/// text (`cwd`); an id no folder of the project holds. Each leaves the home byte-identical. A bug.
#[test]
fn forget_refuses_and_leaves_everything_as_it_was() {
    // A running session: a live registry entry of that sessionId.
    let world = World::new(true);
    common::write_session_file(&world.home, "4242.json", &common::registry_json(4242, &world.session, ""));
    let before = world.snapshot();
    let result = forget(&world.home, &world.app, &world.folder, &world.session, &|pid| (pid == 4242).then_some(100_000));
    assert!(result.is_err(), "a running session is not forgotten");
    assert_eq!(world.snapshot(), before, "running");

    // An id that is not a UUID: the bait is where a joined path would land.
    for bad in ["../x", "a/b", "", "not-a-uuid", "..", "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa/../.."] {
        let world = World::new(true);
        // Where a path joined from the text would land: a transcript, the session folders, a file-history folder.
        for bait in [
            format!("projects/-p/{bad}.jsonl"),
            format!("projects/-p/{bad}/f"),
            format!("file-history/{bad}/f"),
            format!("session-env/{bad}/f"),
            "x/y".to_string(),
        ] {
            let path = world.home.dir().join(bait);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "bait").unwrap();
        }
        let before = world.snapshot();
        let result = forget(&world.home, &world.app, &world.folder, bad, &never_live);
        assert!(result.is_err(), "{bad:?} is no session id");
        assert_eq!(world.snapshot(), before, "{bad:?}");
    }

    // An id held by no candidate folder of the open folder: files of that id elsewhere stay.
    let world = World::new(true);
    let stranger = uuid_of('c');
    for rel in [format!("projects/-q/{stranger}.jsonl"), format!("file-history/{stranger}/starter.json"), format!("session-env/{stranger}/s")] {
        let path = world.home.dir().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }
    let before = world.snapshot();
    assert!(forget(&world.home, &world.app, &world.folder, &stranger, &never_live).is_err());
    assert_eq!(world.snapshot(), before, "no transcript in a candidate folder");
}

/// The cwd case. Break: the folder to remove from taken from a record's `cwd` (the transcript sits in
/// `projects/-p` and says `/q`): `-q`'s files go and `-p`'s stay. A bug (AR-26).
#[test]
fn the_folder_is_the_one_holding_the_transcript_not_the_one_a_record_names() {
    let world = World::new(true);
    let id = &world.session;
    fs::write(world.home.dir().join(format!("projects/-p/{id}.jsonl")), common::user_line(id, common::FIRST, "/q", "hi")).unwrap();
    // Bait under the folder the records name.
    for rel in [format!("projects/-q/{id}/x"), format!("projects/-q/{id}.jsonl")] {
        let path = world.home.dir().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "bait").unwrap();
    }
    forget(&world.home, &world.app, &world.folder, id, &never_live).expect("forgotten");
    assert!(!world.home.dir().join(format!("projects/-p/{id}.jsonl")).exists());
    assert!(!world.home.dir().join(format!("projects/-p/{id}/x")).exists());
    assert_eq!(fs::read_to_string(world.home.dir().join(format!("projects/-q/{id}/x"))).unwrap(), "bait");
    assert_eq!(fs::read_to_string(world.home.dir().join(format!("projects/-q/{id}.jsonl"))).unwrap(), "bait");
}

/// Break: a half-deleted session reported as done; the thread files removed although Claude Code's
/// part failed; the error not naming the path or what is left. `<id>.jsonl` is a non-empty folder, which removing as
/// a file fails for every user (the tests may run as root). A bug.
#[test]
fn a_failure_part_way_stops_and_reports_the_path_and_what_is_left() {
    let world = World::new(true);
    let id = &world.session;
    let jsonl = world.home.dir().join(format!("projects/-p/{id}.jsonl"));
    fs::remove_file(&jsonl).unwrap();
    fs::create_dir_all(jsonl.join("inner")).unwrap();
    fs::write(jsonl.join("inner/file"), "x").unwrap();
    let thread_files = [threads::thread_file(&world.app, id), threads::lock_file(&world.app, id), threads::images_dir(&world.app, id)];
    let before = world.snapshot();

    let error = forget(&world.home, &world.app, &world.folder, id, &never_live).expect_err("removing the jsonl fails");
    let ForgetError::Failed { path, left, .. } = &error else { panic!("expected Failed, got {error:?}") };
    assert_eq!(*path, jsonl);
    for thread_file in &thread_files {
        assert!(thread_file.exists(), "{} stays when Claude Code's part failed", thread_file.display());
        assert!(left.contains(thread_file), "{} is named as left: {left:?}", thread_file.display());
    }
    let after: Vec<PathBuf> = world.snapshot().keys().cloned().collect();
    for key in before.keys().filter(|k| k.starts_with("app")) {
        assert!(after.contains(key), "{key:?} still there");
    }
}
