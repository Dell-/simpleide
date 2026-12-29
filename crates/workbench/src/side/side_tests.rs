//! Tests of the `.side` store. Scratch projects only; no GPUI.

use super::fixtures_tests::*;
use super::*;
use std::collections::BTreeSet;
use std::fs;
use std::process::Command;
use std::time::Duration;

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| item.to_string()).collect()
}

// Break: read creates `.side` or the file (bug: a mere opening dirties the project).
#[test]
fn reading_creates_nothing() {
    let project = project();
    fs::write(project.path().join("a.txt"), "x").unwrap();
    let before = tree(project.path());
    assert_eq!(read(project.path(), CONCERN).unwrap(), None);
    assert_eq!(tree(project.path()), before);
    fs::create_dir(project.path().join(".side")).unwrap();
    assert_eq!(read(project.path(), CONCERN).unwrap(), None);
    assert!(tree(&project.path().join(".side")).is_empty());
}

// Break: a write equal to the baseline rewrites the file (a dirty `git status` at every save).
#[test]
fn a_write_equal_to_the_baseline_touches_nothing_and_makes_no_folder() {
    let project = project();
    let baseline = Baseline(file_bytes(&["panel = a"]));
    let result = write(project.path(), CONCERN, &doc(&[("panel", "a")]), Some(&baseline)).unwrap();
    assert_eq!(result, Written::Unchanged);
    assert!(!project.path().join(".side").exists());
}

// Break: a merged result equal to the file's bytes is rewritten anyway (the baseline is stale, the file is right).
#[test]
fn a_write_whose_merged_bytes_equal_the_file_leaves_its_mtime_alone() {
    let project = project();
    let document = doc(&[("panel", "a")]);
    written_baseline(project.path(), &document, None);
    age(&layout_file(project.path()), Duration::from_secs(100_000));
    let before = fs::metadata(layout_file(project.path())).unwrap().modified().unwrap();
    let stale = Baseline(file_bytes(&["panel = zzz"]));
    for baseline in [None, Some(&stale)] {
        assert_eq!(write(project.path(), CONCERN, &document, baseline).unwrap(), Written::Unchanged);
    }
    assert_eq!(fs::metadata(layout_file(project.path())).unwrap().modified().unwrap(), before);
    assert_eq!(disk(project.path()), file_bytes(&["panel = a"]));
}

// Break: the folder or the file is not created, or the baseline returned differs from the bytes on disk.
#[test]
fn the_first_changed_write_creates_and_the_next_replaces() {
    let project = project();
    let first = write(project.path(), CONCERN, &doc(&[("panel", "a")]), None).unwrap();
    let Written::Created(baseline) = first else { panic!("expected Created, got {first:?}") };
    assert_eq!(baseline.0, disk(project.path()));
    assert_eq!(baseline.0, file_bytes(&["panel = a"]));
    let second = write(project.path(), CONCERN, &doc(&[("panel", "b")]), Some(&baseline)).unwrap();
    let Written::Replaced(baseline) = second else { panic!("expected Replaced, got {second:?}") };
    assert_eq!(baseline.0, disk(project.path()));
    assert_eq!(baseline.0, file_bytes(&["panel = b"]));
}

// Break: `.side` made with mode 0700 (a project folder keeps the user's umask); the expected mode is the one a plain
// create_dir gets beside it.
#[test]
#[cfg(unix)]
fn the_side_folder_has_the_umask_mode_not_0700() {
    use std::os::unix::fs::PermissionsExt;
    let project = project();
    fs::create_dir(project.path().join("plain")).unwrap();
    write(project.path(), CONCERN, &doc(&[("panel", "a")]), None).unwrap();
    let mode = |name: &str| fs::metadata(project.path().join(name)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(".side"), mode("plain"));
}

// Break: machine-specific text in a versioned file, CRLF, a lost escape, unstable bytes.
#[test]
fn the_bytes_are_plain_lf_text_with_nothing_of_this_machine_and_round_trip() {
    let project = project();
    let pairs = vec![
        ("panel".to_string(), b"left".to_vec()),
        ("width".to_string(), b"a\nb\\c".to_vec()),
        ("split".to_string(), vec![b'x', 0xff, b'y']),
    ];
    let document = Document::new(HEADER, OWNED, pairs.clone());
    written_baseline(project.path(), &document, None);
    let bytes = disk(project.path());
    let want = format!("{HEADER}\nformat = 1\npanel = left\nwidth = a\\nb\\\\c\nsplit = x\\xffy\n");
    assert_eq!(bytes, want.into_bytes());
    let path_text = project.path().to_string_lossy().into_owned();
    assert!(!String::from_utf8_lossy(&bytes).contains(&path_text));
    let other = tempfile::tempdir().unwrap();
    written_baseline(other.path(), &document, None);
    assert_eq!(disk(other.path()), bytes, "the same document must give the same bytes in another project");
    let read_back = read(project.path(), CONCERN).unwrap().unwrap();
    assert_eq!(read_back.pairs(), pairs);
}

fn git(project: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(project).args(args).output().ok()?;
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

// Break: a read or an unchanged write dirties a clean repository; a changed write touches more than `.side/layout`.
#[test]
fn in_a_git_repository_only_a_changed_write_shows_up() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("SKIPPED: git is not installed, nothing to check");
        return;
    }
    let project = project();
    let committed = written_baseline(project.path(), &doc(&[("panel", "a")]), None);
    git(project.path(), &["init", "-q"]).unwrap();
    git(project.path(), &["add", ".side/layout"]).unwrap();
    let identity = ["-c", "user.name=ann", "-c", "user.email=ann@example.org", "-c", "commit.gpgsign=false"];
    let mut commit = identity.to_vec();
    commit.extend(["commit", "-q", "-m", "layout"]);
    git(project.path(), &commit).unwrap();
    let status = || git(project.path(), &["status", "--porcelain"]).unwrap();
    assert_eq!(status(), "");
    let document = read(project.path(), CONCERN).unwrap().unwrap();
    assert_eq!(status(), "");
    let baseline = document.baseline().unwrap();
    assert_eq!(baseline, committed);
    assert_eq!(write(project.path(), CONCERN, &doc(&[("panel", "a")]), Some(&baseline)).unwrap(), Written::Unchanged);
    assert_eq!(status(), "");
    write(project.path(), CONCERN, &doc(&[("panel", "b")]), Some(&baseline)).unwrap();
    assert_eq!(status(), " M .side/layout\n");
}

// Break: garbage read as data, a damaged file overwritten without a call, a wrong line number.
#[test]
fn unreadable_files_are_reported_untouched_and_replaced_by_the_next_write() {
    let cases: Vec<(&str, Vec<u8>, Option<usize>)> = vec![
        ("conflict marks", b"# h\nformat = 1\n<<<<<<< HEAD\npanel = a\n=======\npanel = b\n>>>>>>> x\n".to_vec(), Some(3)),
        ("binary line", b"# h\nformat = 1\n\xff\xfe\x00 junk\nx-extra = 1\n".to_vec(), Some(3)),
        ("line without =", b"# h\nformat = 1\njust text\nx-extra = 1\n".to_vec(), Some(3)),
        ("missing format", b"# h\npanel = a\nx-extra = 1\n".to_vec(), None),
        ("second format", b"# h\nformat = 1\npanel = a\nformat = 1\nx-extra = 1\n".to_vec(), Some(4)),
        ("newer format", b"# h\nformat = 2\npanel = a\nx-extra = 1\n".to_vec(), None),
    ];
    for (name, bytes, line) in cases {
        let project = project();
        put(project.path(), &bytes);
        let error = read(project.path(), CONCERN).unwrap_err();
        match (&error, name) {
            (SideError::Newer { format, .. }, "newer format") => assert_eq!(*format, 2),
            (SideError::Format { line: got, .. }, _) if name != "newer format" => {
                if let Some(line) = line {
                    assert_eq!(*got, line, "{name}");
                }
            }
            _ => panic!("{name}: unexpected {error:?}"),
        }
        assert_eq!(disk(project.path()), bytes, "{name}: read must not touch the file");
        // Whatever the baseline, the damaged file is replaced whole: no unknown line of it comes back.
        let other = Baseline(file_bytes(&["panel = zzz"]));
        for baseline in [None, Some(&other)] {
            put(project.path(), &bytes);
            let result = write(project.path(), CONCERN, &doc(&[("panel", "n")]), baseline).unwrap();
            assert!(matches!(result, Written::Replaced(_)), "{name}: {result:?}");
            assert_eq!(disk(project.path()), file_bytes(&["panel = n"]), "{name}");
            assert_eq!(pairs_of(&read(project.path(), CONCERN).unwrap().unwrap()), kv(&["panel = n"]), "{name}");
        }
    }
}

// Break: a file the user rejected (whose bytes are the baseline) keeps its 2000 unknown lines for ever.
#[test]
fn a_file_the_user_rejected_is_replaced_and_its_unknown_lines_are_gone() {
    let project = project();
    let many: Vec<String> = (0..2000).map(|n| format!("x{n:04} = {n}")).collect();
    let mut lines = vec!["panel = a"];
    lines.extend(many.iter().map(String::as_str));
    put(project.path(), &file_bytes(&lines));
    let document = read(project.path(), CONCERN).unwrap().unwrap();
    let baseline = document.baseline().unwrap();
    let new = doc(&[("panel", "a"), ("panel", "b")]);
    assert!(matches!(write(project.path(), CONCERN, &new, Some(&baseline)).unwrap(), Written::Replaced(_)));
    assert_eq!(disk(project.path()), file_bytes(&["panel = a", "panel = b"]));
    assert!(read(project.path(), CONCERN).unwrap().is_some());
}

// Break: the cause of a failed write is lost: `.side` cannot be made because it is a regular file. Runs always.
#[test]
fn a_regular_file_named_side_gives_a_write_error_and_changes_nothing() {
    let project = project();
    fs::write(project.path().join(".side"), "mine").unwrap();
    let before = tree(project.path());
    let error = write(project.path(), CONCERN, &doc(&[("panel", "a")]), None).unwrap_err();
    let SideError::Write { path, .. } = error else { panic!("expected Write, got {error:?}") };
    assert!(path.starts_with(project.path().join(".side")), "the path names what failed: {path:?}");
    assert_eq!(tree(project.path()), before);
    assert_eq!(fs::read(project.path().join(".side")).unwrap(), b"mine");
}

// Break: a read-only project gives no Write error, leaves a temporary file, or the store remembers the failure.
// SKIPPED where the user ignores modes (root, as in many containers); the test above always runs.
#[test]
#[cfg(unix)]
fn a_read_only_project_gives_a_write_error_leaves_no_litter_and_the_next_write_tries_again() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    let project = project();
    let side = project.path().join(".side");
    written_baseline(project.path(), &doc(&[("panel", "a")]), None);
    let ignores_modes = {
        mode(&side, 0o555);
        let probe = fs::write(side.join("probe"), "x").is_ok();
        mode(&side, 0o755);
        let _ = fs::remove_file(side.join("probe"));
        probe
    };
    if ignores_modes {
        eprintln!("SKIPPED: the user ignores folder modes (root), nothing to check");
        return;
    }
    mode(&side, 0o555);
    let in_side = write(project.path(), CONCERN, &doc(&[("panel", "b")]), None);
    mode(&side, 0o755);
    assert!(matches!(in_side, Err(SideError::Write { .. })), "{in_side:?}");
    assert_eq!(names(&side), set(&["layout"]));
    assert_eq!(disk(project.path()), file_bytes(&["panel = a"]));
    // The project folder itself is read-only and has no `.side` yet.
    let bare = tempfile::tempdir().unwrap();
    mode(bare.path(), 0o555);
    let in_project = write(bare.path(), CONCERN, &doc(&[("panel", "a")]), None);
    mode(bare.path(), 0o755);
    assert!(matches!(in_project, Err(SideError::Write { .. })), "{in_project:?}");
    assert!(tree(bare.path()).is_empty());
    let again = write(bare.path(), CONCERN, &doc(&[("panel", "a")]), None).unwrap();
    assert!(matches!(again, Written::Created(_)), "{again:?}");
}

// Break: litter in a versioned folder, or deleting a user's file; the sweep takes only this concern's
// `.<concern>.<pid>.tmp` older than 60 s.
#[test]
fn leftover_temporary_files_are_swept_when_old_and_nothing_else_is_touched() {
    let project = project();
    let side = project.path().join(".side");
    put(project.path(), &file_bytes(&["panel = a"]));
    for name in [".layout.4242.tmp", ".layout.4243.tmp", "notes.txt", ".layout.mine.tmp", ".layout.bak"] {
        fs::write(side.join(name), "user or leftover").unwrap();
    }
    age(&side.join(".layout.4242.tmp"), Duration::from_secs(120));
    age(&side.join(".layout.mine.tmp"), Duration::from_secs(120));
    age(&side.join("notes.txt"), Duration::from_secs(120));
    write(project.path(), CONCERN, &doc(&[("panel", "b")]), None).unwrap();
    // The old leftover is gone; the young one (maybe another window's, at work) and every other file stay.
    assert_eq!(names(&side), set(&["layout", ".layout.4243.tmp", "notes.txt", ".layout.mine.tmp", ".layout.bak"]));
    assert_eq!(fs::read(side.join("notes.txt")).unwrap(), b"user or leftover");
}

// Break: bookkeeping files (a lock, an index) in the versioned folder, or a temporary file after success.
#[test]
fn the_side_folder_holds_exactly_the_concern_files_after_any_run() {
    let project = project();
    let document = doc(&[("panel", "a")]);
    let baseline = written_baseline(project.path(), &document, None);
    write(project.path(), CONCERN, &document, Some(&baseline)).unwrap();
    written_baseline(project.path(), &doc(&[("panel", "b")]), Some(&baseline));
    let other = Document::new("# .side/other", &["k"], vec![("k".to_string(), b"v".to_vec())]);
    write(project.path(), "other", &other, None).unwrap();
    assert_eq!(tree(project.path()), set(&[".side/", ".side/layout", ".side/other"]));
}

// Break: a cloned repository makes the app write through a link to a file elsewhere: the link must be
// replaced by a regular file and the target left alone.
#[test]
#[cfg(unix)]
fn a_symbolic_link_is_read_through_and_replaced_by_a_write_never_written_through() {
    let project = project();
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("elsewhere");
    fs::write(&target, file_bytes(&["panel = a"])).unwrap();
    fs::create_dir(project.path().join(".side")).unwrap();
    std::os::unix::fs::symlink(&target, layout_file(project.path())).unwrap();
    let document = read(project.path(), CONCERN).unwrap().unwrap();
    assert_eq!(pairs_of(&document), kv(&["panel = a"]));
    let baseline = document.baseline().unwrap();
    write(project.path(), CONCERN, &doc(&[("panel", "b")]), Some(&baseline)).unwrap();
    let meta = fs::symlink_metadata(layout_file(project.path())).unwrap();
    assert!(meta.is_file() && !meta.file_type().is_symlink(), "the link must be replaced by a regular file");
    assert_eq!(disk(project.path()), file_bytes(&["panel = b"]));
    assert_eq!(fs::read(&target).unwrap(), file_bytes(&["panel = a"]));
}

// Break: a concern naming a path outside `.side` is accepted. Debug builds only (a debug assertion).
#[test]
#[cfg(debug_assertions)]
fn a_concern_that_names_a_path_is_rejected_by_a_debug_assertion() {
    let project = project();
    for name in ["../x", "a/b", "a\\b", ".hidden", ".."] {
        let read_panics =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read(project.path(), name))).is_err();
        assert!(read_panics, "read accepted {name:?}");
        let write_panics = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            write(project.path(), name, &doc(&[("panel", "a")]), None)
        }))
        .is_err();
        assert!(write_panics, "write accepted {name:?}");
    }
    assert!(tree(project.path()).is_empty());
}

// Break: `.side` is a link to a folder elsewhere (a hostile clone) and the store writes, replaces or
// sweeps there, outside the project (AR-18). A bug if it fails; the error kind is not pinned, only that it is a
// write error and the outside folder is untouched.
#[test]
#[cfg(unix)]
fn a_side_folder_that_is_a_link_is_refused_and_nothing_is_written_through_it() {
    let project = project();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("layout"), file_bytes(&["panel = a", "x-keep = 1"])).unwrap();
    fs::write(outside.path().join(".layout.4242.tmp"), "an old file of somebody else").unwrap();
    age(&outside.path().join(".layout.4242.tmp"), Duration::from_secs(120));
    std::os::unix::fs::symlink(outside.path(), project.path().join(".side")).unwrap();
    let before = tree(outside.path());
    let error = write(project.path(), CONCERN, &doc(&[("panel", "b")]), None).unwrap_err();
    assert!(matches!(error, SideError::Write { .. }), "{error:?}");
    assert_eq!(tree(outside.path()), before, "the sweep or a temporary file touched the outside folder");
    assert_eq!(fs::read(outside.path().join("layout")).unwrap(), file_bytes(&["panel = a", "x-keep = 1"]));
    assert_eq!(fs::read(outside.path().join(".layout.4242.tmp")).unwrap(), b"an old file of somebody else");
    assert!(fs::symlink_metadata(project.path().join(".side")).unwrap().file_type().is_symlink());
}

// Break: the temporary file is opened with a plain create, which follows a planted link and truncates and writes the
// link's target. Both names a store may use (`.<pid>.tmp`, `.<pid>.<n>.tmp`) are planted.
#[test]
#[cfg(unix)]
fn a_temporary_file_name_planted_as_a_link_is_not_written_through() {
    let project = project();
    let outside = tempfile::tempdir().unwrap();
    let victim = outside.path().join("victim");
    fs::write(&victim, "precious").unwrap();
    put(project.path(), &file_bytes(&["panel = a"]));
    let side = project.path().join(".side");
    let pid = std::process::id();
    for name in [format!(".layout.{pid}.tmp"), format!(".layout.{pid}.0.tmp")] {
        std::os::unix::fs::symlink(&victim, side.join(name)).unwrap();
    }
    write(project.path(), CONCERN, &doc(&[("panel", "b")]), None).unwrap();
    assert_eq!(fs::read(&victim).unwrap(), b"precious");
    assert_eq!(disk(project.path()), file_bytes(&["panel = b"]));
}

// Break: the temporary file is taken over (truncated) when its name exists: a plain create instead of create_new
// (two windows of one process, or a process with a reused pid, would share one half-written file). The names
// are another writer's in-flight files and stay as they are.
#[test]
fn a_temporary_file_that_exists_is_left_alone_and_the_write_uses_another_name() {
    let project = project();
    put(project.path(), &file_bytes(&["panel = a"]));
    let side = project.path().join(".side");
    let pid = std::process::id();
    let planted = [format!(".layout.{pid}.tmp"), format!(".layout.{pid}.0.tmp")];
    for name in &planted {
        fs::write(side.join(name), "in flight").unwrap();
    }
    write(project.path(), CONCERN, &doc(&[("panel", "b")]), None).unwrap();
    for name in &planted {
        assert_eq!(fs::read(side.join(name)).unwrap(), b"in flight", "{name}");
    }
    assert_eq!(disk(project.path()), file_bytes(&["panel = b"]));
}

// Break: the sweep knows only `.<concern>.<pid>.tmp` (a temporary file is named `.<concern>.<pid>.<n>.tmp`): an
// old leftover of the new form stays for ever; a name with a non-numeric part or a young file must stay.
#[test]
fn the_sweep_removes_old_leftovers_named_with_a_pid_and_a_counter() {
    let project = project();
    put(project.path(), &file_bytes(&["panel = a"]));
    let side = project.path().join(".side");
    for name in [".layout.4242.0.tmp", ".layout.4242.17.tmp", ".layout.4242.x.tmp", ".layout.4242.0.1.tmp", ".layout.4243.2.tmp"] {
        fs::write(side.join(name), "leftover").unwrap();
    }
    for name in [".layout.4242.0.tmp", ".layout.4242.17.tmp", ".layout.4242.x.tmp", ".layout.4242.0.1.tmp"] {
        age(&side.join(name), Duration::from_secs(120));
    }
    write(project.path(), CONCERN, &doc(&[("panel", "b")]), None).unwrap();
    assert_eq!(names(&side), set(&["layout", ".layout.4242.x.tmp", ".layout.4242.0.1.tmp", ".layout.4243.2.tmp"]));
}

// Break: writes from several threads of one process (one pid) lose a writer to a name clash, fail, or leave a
// temporary file behind (each claims its own temporary file, no process-wide lock to hide a clash). Every write
// returns Ok; the last rename wins, so the file is one of the documents whole.
// The first writers also race to make `.side`: losing that race (AlreadyExists on the folder) is not a failure.
// Two windows that open one fresh project do that.
#[test]
fn parallel_writes_from_threads_all_succeed_and_leave_one_whole_document() {
    let project = project();
    let documents: Vec<(String, Document)> = (0..8)
        .map(|n| {
            let value = n.to_string().repeat(3000);
            let document = doc(&[("panel", &value), ("width", "1")]);
            (value, document)
        })
        .collect();
    let barrier = std::sync::Barrier::new(documents.len());
    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = documents
            .iter()
            .map(|(_, document)| {
                let barrier = &barrier;
                let project = project.path();
                scope.spawn(move || {
                    barrier.wait();
                    (0..10).filter_map(|_| write(project, CONCERN, document, None).err()).map(|e| format!("{e:?}")).collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|handle| handle.join().unwrap()).collect()
    });
    assert!(failures.is_empty(), "writes failed: {failures:?}");
    let on_disk = disk(project.path());
    let whole = documents.iter().any(|(value, _)| on_disk == file_bytes(&[&format!("panel = {value}"), "width = 1"]));
    assert!(whole, "the file is none of the documents ({} bytes)", on_disk.len());
    assert_eq!(names(&project.path().join(".side")), set(&["layout"]));
}

/// A valid layout file of exactly `size` bytes (one long value).
fn file_of_size(size: usize) -> Vec<u8> {
    let mut bytes = format!("{HEADER}\nformat = 1\npanel = ").into_bytes();
    let fill = size - bytes.len() - 1;
    bytes.extend(std::iter::repeat_n(b'a', fill));
    bytes.push(b'\n');
    assert_eq!(bytes.len(), size);
    bytes
}

// Break: a hostile or damaged file of any size is read into memory (over 1 MiB is unreadable). The file is
// valid text, so only its size can make it unreadable; it is replaced whole at the next write, unknown lines gone.
#[test]
fn a_concern_file_over_one_mebibyte_is_unreadable_and_replaced_whole_by_the_next_write() {
    let project = project();
    let mut bytes = file_of_size(1_048_576 + 1);
    bytes.extend_from_slice(b"x-extra = 1\n");
    put(project.path(), &bytes);
    let error = read(project.path(), CONCERN).unwrap_err();
    assert!(matches!(error, SideError::Read { .. } | SideError::Format { .. }), "{error:?}");
    let path = match error {
        SideError::Read { path, .. } | SideError::Format { path, .. } => path,
        other => panic!("{other:?}"),
    };
    assert_eq!(path, layout_file(project.path()));
    assert_eq!(disk(project.path()), bytes, "read must not touch the file");
    let other = Baseline(file_bytes(&["panel = zzz"]));
    for baseline in [None, Some(&other)] {
        put(project.path(), &bytes);
        let result = write(project.path(), CONCERN, &doc(&[("panel", "n")]), baseline).unwrap();
        assert!(matches!(result, Written::Replaced(_)), "{result:?}");
        assert_eq!(disk(project.path()), file_bytes(&["panel = n"]));
    }
}

// Break: the bound is applied off by one or to the pair count (unreadable is "larger than
// 1 MiB"): a file of exactly 1 MiB is still read.
#[test]
fn a_concern_file_of_exactly_one_mebibyte_is_still_read() {
    let project = project();
    put(project.path(), &file_of_size(1_048_576));
    let document = read(project.path(), CONCERN).unwrap().unwrap();
    assert_eq!(document.pairs().len(), 1);
}

// Break: a clone holds a link to something that is no file: a pipe blocks the reader for ever, an endless device is
// read until the memory ends (its length is 0, so the size limit lets it pass). `/dev/null` stands for the device.
#[test]
#[cfg(unix)]
fn what_is_no_regular_file_is_refused_without_reading_it_and_replaced_by_a_write() {
    let outside = tempfile::tempdir().unwrap();
    let pipe = outside.path().join("pipe");
    assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    for target in [Path::new("/dev/null"), &pipe] {
        let project = project();
        fs::create_dir(project.path().join(".side")).unwrap();
        std::os::unix::fs::symlink(target, layout_file(project.path())).unwrap();
        let (send, done) = std::sync::mpsc::channel();
        let root = project.path().to_path_buf();
        std::thread::spawn(move || {
            let result = read(&root, CONCERN);
            let written = write(&root, CONCERN, &doc(&[("panel", "b")]), None);
            let _ = send.send((result, written));
        });
        let (result, written) = done.recv_timeout(Duration::from_secs(10)).expect("the store waits for the pipe");
        let Err(SideError::Format { line: 0, reason, .. }) = result else { panic!("{target:?}: {result:?}") };
        assert_eq!(reason, "it is not a regular file");
        assert!(matches!(written, Ok(Written::Replaced(_))), "{target:?}: {written:?}");
        assert_eq!(disk(project.path()), file_bytes(&["panel = b"]));
    }
}

// Break: the limit is judged after the whole file is in memory (bug: a file that grows while it is read fills it).
#[test]
fn a_read_takes_one_byte_past_the_limit_and_no_more() {
    struct Endless(u64);
    impl std::io::Read for Endless {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let left = (MAX_FILE_BYTES + 1).checked_sub(self.0).filter(|left| *left > 0);
            let left = left.ok_or_else(|| std::io::Error::other("read past the limit"))?;
            let taken = buffer.len().min(left as usize);
            buffer[..taken].fill(b'#');
            self.0 += taken as u64;
            Ok(taken)
        }
    }
    assert_eq!(read_limited(Endless(0)).unwrap_err().kind(), std::io::ErrorKind::FileTooLarge);
}
