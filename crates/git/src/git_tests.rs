//! Against real repositories in temporary folders.

use std::fs;
use std::path::Path;
use std::process::Command;

use super::*;

fn git(root: &Path, args: &[&str]) {
    let mut command = Command::new("git");
    for name in crate::command::OTHER_REPOSITORY {
        command.env_remove(name);
    }
    let output = command
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgSign=false"])
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", root.join("empty-config"))
        .output()
        .expect("git must be available for this test");
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn blame_maps_current_rows_to_their_authors_and_dates() {
    let sandbox = tempfile::tempdir().unwrap();
    let root = sandbox.path();
    git(root, &["init", "-q"]);
    let path = root.join("a file.txt");
    fs::write(&path, "first\nlast\n").unwrap();
    git(root, &["add", "."]);
    git(root, &[
        "commit", "-qm", "First", "--author=Alice <alice@example.invalid>", "--date=2025-01-02T00:30:00+0200",
    ]);
    fs::write(&path, "first\nsecond\nlast\n").unwrap();
    git(root, &["add", "."]);
    git(root, &[
        "commit", "-qm", "Second", "--author=Bob <bob@example.invalid>", "--date=2025-02-03T23:30:00-0400",
    ]);

    let spans = blame(&path, b"first\nunsaved\nsecond\nlast\n").expect("history");
    let rows = spans
        .iter()
        .flat_map(|span| {
            let author = span.attribution.as_deref().map(|a| (a.author.as_str(), a.date.as_str()));
            span.rows.clone().map(move |row| (row, author))
        })
        .collect::<Vec<_>>();
    assert_eq!(rows, [
        (0, Some(("Alice", "02.01.2025"))),
        (1, None),
        (2, Some(("Bob", "03.02.2025"))),
        (3, Some(("Alice", "02.01.2025"))),
    ]);
    assert!(blame(&root.join("untracked.txt"), b"new").is_err());
}

#[test]
fn git_status_matches_paths_in_an_open_subfolder_and_clears_after_commit() {
    let sandbox = tempfile::tempdir().unwrap();
    let root = sandbox.path();
    let sub = root.join("project");
    fs::create_dir(&sub).unwrap();
    assert_eq!(Statuses::read(&sub), Statuses::default());

    git(root, &["init", "-q"]);
    fs::write(root.join(".gitignore"), "build/\n*.skip\n").unwrap();
    for name in ["old name", "modified", "removed", "clean"] {
        fs::write(sub.join(name), name).unwrap();
    }
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "Initial"]);

    git(root, &["mv", "project/old name", "project/new name"]);
    fs::write(sub.join("modified"), "a different size").unwrap();
    fs::remove_file(sub.join("removed")).unwrap();
    fs::write(sub.join("added"), "").unwrap();
    git(root, &["add", "project/added"]);
    for dir in ["extras", "build"] {
        fs::create_dir(sub.join(dir)).unwrap();
        fs::write(sub.join(dir).join("item"), "").unwrap();
    }
    fs::write(sub.join("extras/a.skip"), "").unwrap();
    fs::write(root.join("outside"), "").unwrap();

    let changes = Statuses::read(&sub);
    let modified = sub.join("modified");
    let baseline = FileHead::find(&modified).unwrap();
    assert_eq!(baseline.read(&modified, 100).as_deref(), Some(b"modified".as_slice()));
    assert_eq!(baseline.read(&modified, 1), None);
    assert_eq!(FileHead::find(&sub.join("added")), Some(FileHead::Added));
    assert_eq!(FileHead::find(&sub.join("extras/item")), None);
    for (name, status) in [
        ("new name", Some(Status::Renamed)),
        ("old name", None),
        ("modified", Some(Status::Modified)),
        ("removed", Some(Status::Deleted)),
        ("added", Some(Status::Added)),
        ("extras/item", Some(Status::Untracked)),
        ("extras/a.skip", Some(Status::Ignored)),
        ("build/item", Some(Status::Ignored)),
        ("clean", None),
        ("outside", None),
    ] {
        assert_eq!(changes.for_path(Path::new(name)), status, "{name}");
    }
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "Changes"]);
    assert_ne!(FileHead::find(&modified), Some(baseline));
    assert_eq!(Statuses::read(&sub).for_path(Path::new("modified")), None);
    assert_eq!(Statuses::read(&sub.join("build")).for_path(Path::new("item")), Some(Status::Ignored));
}

// Breaks (bug, security): opening a folder somebody sent runs a program its `.git/config` names.
#[cfg(unix)]
#[test]
fn a_repositorys_own_filters_and_converters_are_not_run() {
    for name in ["x", "with space", "a=b"] {
        let sandbox = tempfile::tempdir().unwrap();
        let root = sandbox.path().join("repository");
        fs::create_dir(&root).unwrap();
        let ran = sandbox.path().join("ran");
        git(&root, &["init", "-q"]);
        let path = root.join("file");
        fs::write(&path, "one\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "First"]);
        let run = format!("touch '{}'; cat", ran.display());
        // The attribute cannot hold a space or "=" in every form, so the harmless name stands beside the odd one.
        fs::write(root.join(".gitattributes"), "file filter=x diff=x\n").unwrap();
        for filter in ["x", name] {
            for key in ["clean", "smudge"] {
                git(&root, &["config", &format!("filter.{filter}.{key}"), &run]);
            }
            git(&root, &["config", &format!("filter.{filter}.required"), "true"]);
        }
        git(&root, &["config", "diff.x.textconv", &run]);
        git(&root, &["config", "core.fsmonitor", &run]);
        fs::write(&path, "two\n").unwrap();

        let statuses = Statuses::read(&root);
        let spans = blame(&path, b"one\nunsaved\n");
        assert!(!ran.exists(), "{name}: a program of the repository was run");
        if name.contains('=') {
            assert_eq!(statuses, Statuses::default(), "a filter that cannot be switched off stops the look");
            assert_eq!(spans, Err(Failed::Refused));
        } else {
            assert_eq!(statuses.for_path(Path::new("file")), Some(Status::Modified), "{name}");
            assert_eq!(spans.expect("history").len(), 2, "{name}");
        }
    }
}

// Breaks (bug, security): the same through a submodule, which Git reads with the submodule's own settings.
#[cfg(unix)]
#[test]
fn a_submodules_own_filters_are_not_run() {
    let sandbox = tempfile::tempdir().unwrap();
    let (root, inner) = (sandbox.path().join("outer"), sandbox.path().join("outer/inner"));
    fs::create_dir_all(&inner).unwrap();
    let ran = sandbox.path().join("ran");
    git(&inner, &["init", "-q"]);
    fs::write(inner.join("file"), "one\n").unwrap();
    fs::write(inner.join(".gitattributes"), "file filter=x\n").unwrap();
    git(&inner, &["add", "."]);
    git(&inner, &["commit", "-qm", "Inner"]);
    git(&root, &["init", "-q"]);
    git(&root, &["-c", "advice.addEmbeddedRepo=false", "add", "inner"]);
    git(&root, &["commit", "-qm", "Outer"]);
    git(&inner, &["config", "filter.x.clean", &format!("touch '{}'; cat", ran.display())]);
    fs::write(inner.join("file"), "two\n").unwrap();

    Statuses::read(&root);
    assert!(!ran.exists());
}

// Breaks (bug): the user's own filter is switched off too, so every file of Git LFS shows as modified; or (security) the
// repository gives the user's Git LFS a program to run.
#[test]
fn only_the_repositorys_own_filters_are_switched_off() {
    let off = |listed: &str| crate::command::switched_off(listed.as_bytes());
    let users = "system\0filter.a.clean\0global\0filter.lfs.process\0command\0filter.b.clean\0global\0lfs.extension.x.clean\0";
    assert_eq!(off(users), Some(Vec::new()));
    let own = ["filter.x.y.clean=", "filter.x.y.smudge=", "filter.x.y.process=", "filter.x.y.required=false"];
    for scope in ["local", "worktree"] {
        assert_eq!(off(&format!("{users}{scope}\0filter.x.y.clean\0")).unwrap(), own);
        assert_eq!(off(&format!("{scope}\0lfs.Extension.x.clean\0")), None);
    }
}

// Breaks (bug, security): a look at a partial clone fetches what it lacks, through a program its settings name.
#[cfg(unix)]
#[test]
fn a_missing_object_is_not_fetched() {
    let sandbox = tempfile::tempdir().unwrap();
    let (source, clone, ran) = (sandbox.path().join("source"), sandbox.path().join("clone"), sandbox.path().join("ran"));
    fs::create_dir(&source).unwrap();
    git(&source, &["init", "-q"]);
    git(&source, &["config", "uploadpack.allowFilter", "true"]);
    fs::write(source.join("file"), "one\n").unwrap();
    git(&source, &["add", "."]);
    git(&source, &["commit", "-qm", "First"]);
    let url = format!("file://{}", source.display());
    git(sandbox.path(), &["clone", "-q", "--no-checkout", "--filter=blob:none", &url, clone.to_str().unwrap()]);
    git(&clone, &["config", "remote.origin.url", "ssh://nowhere.invalid/x"]);
    git(&clone, &["config", "core.sshCommand", &format!("touch '{}'; false", ran.display())]);

    let head = FileHead::find(&clone.join("file")).expect("a committed file");
    assert_eq!(head.read(&clone.join("file"), 100), None);
    Statuses::read(&clone);
    let _ = blame(&clone.join("file"), b"one\n");
    assert!(!ran.exists());
}

// Breaks (bug): a window started from a Git hook or as Git's editor shows the state of that repository for every folder.
#[test]
fn what_git_says_of_another_repository_is_not_passed_on() {
    let folder = tempfile::tempdir().unwrap();
    let listed = Command::new("git").args(["rev-parse", "--local-env-vars"]).output().unwrap().stdout;
    let command = crate::command::command(folder.path()).unwrap();
    for name in String::from_utf8(listed).unwrap().lines().filter(|name| *name != "GIT_CONFIG_COUNT") {
        assert!(command.get_envs().any(|(key, value)| key == name && value.is_none()), "{name}");
    }
}

// Breaks: the note Git LFS commits in a file's place is taken for its text, and taking a change back writes it there.
#[test]
fn a_note_of_git_lfs_is_no_committed_text() {
    let folder = tempfile::tempdir().unwrap();
    git(folder.path(), &["init", "-q"]);
    let path = folder.path().join("file");
    fs::write(&path, "version https://git-lfs.github.com/spec/v1\noid sha256:0\nsize 1\n").unwrap();
    git(folder.path(), &["add", "."]);
    git(folder.path(), &["commit", "-qm", "First"]);
    assert_eq!(FileHead::find(&path).unwrap().read(&path, 1000), None);
}

// Breaks (bug, data loss): the committed text of a link is the name of its target, and taking a change back writes that
// name into the target.
#[cfg(unix)]
#[test]
fn a_link_has_no_committed_text_and_no_history() {
    let folder = tempfile::tempdir().unwrap();
    git(folder.path(), &["init", "-q"]);
    let (file, link) = (folder.path().join("AGENTS.md"), folder.path().join("CLAUDE.md"));
    fs::write(&file, "one\n").unwrap();
    std::os::unix::fs::symlink("AGENTS.md", &link).unwrap();
    git(folder.path(), &["add", "."]);
    git(folder.path(), &["commit", "-qm", "First"]);
    assert_eq!(FileHead::find(&link), None);
    assert_eq!(blame(&link, b"one\n"), Err(Failed::Refused));
    assert_eq!(blame(&file, b"one\n").expect("the file itself has a history").len(), 1);
}

// Breaks (bug): a pipe in the place of a file holds Git, and with it a thread of the window, for good.
#[cfg(unix)]
#[test]
fn a_git_that_does_not_end_is_stopped() {
    use std::time::{Duration, Instant};

    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    git(root, &["init", "-q"]);
    assert!(Command::new("mkfifo").arg(root.join("pipe")).status().unwrap().success());
    git(root, &["config", "include.path", root.join("pipe").to_str().unwrap()]);
    let mut command = crate::command::command(root).unwrap();
    command.args(["rev-parse", "--show-prefix"]);
    let started = Instant::now();
    // Longer than a pipe holds, so the writer waits too.
    assert_eq!(crate::command::run(command, &[b'x'; 1 << 20], Duration::from_millis(300)), Err(Failed::Stopped));
    assert!(started.elapsed() < Duration::from_secs(10));

    let mut waiting = Command::new("sh");
    waiting.current_dir(root).args(["-c", "echo $$ > id; exec sleep 600"]);
    assert_eq!(crate::command::run(waiting, &[], Duration::from_millis(500)), Err(Failed::Stopped));
    let id = fs::read_to_string(root.join("id")).unwrap();
    assert!(!Command::new("kill").args(["-0", id.trim()]).stderr(std::process::Stdio::null()).status().unwrap().success());
}

// Breaks (bug, security): a Git that does not know `GIT_NO_LAZY_FETCH` asks the address the repository names for a bundle,
// and then its credential helper for the password.
#[cfg(unix)]
#[test]
fn a_git_without_the_switch_for_lazy_fetches_loads_no_bundle() {
    use std::io::{Read, Write};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let sandbox = tempfile::tempdir().unwrap();
    let (source, clone, ran) = (sandbox.path().join("source"), sandbox.path().join("clone"), sandbox.path().join("ran"));
    fs::create_dir(&source).unwrap();
    git(&source, &["init", "-q"]);
    git(&source, &["config", "uploadpack.allowFilter", "true"]);
    fs::write(source.join("file"), "one\n").unwrap();
    git(&source, &["add", "."]);
    git(&source, &["commit", "-qm", "First"]);
    let url = format!("file://{}", source.display());
    git(sandbox.path(), &["clone", "-q", "--no-checkout", "--filter=blob:none", &url, clone.to_str().unwrap()]);

    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let bundle = format!("http://{}/bundle", server.local_addr().unwrap());
    let asked = Arc::new(AtomicBool::new(false));
    let seen = asked.clone();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let Ok(mut stream) = stream else { break };
            seen.store(true, Ordering::SeqCst);
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(
                b"HTTP/1.1 401 No\r\nWWW-Authenticate: Basic realm=\"x\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    git(&clone, &["config", "fetch.bundleURI", &bundle]);
    git(&clone, &["config", "credential.helper", &format!("!touch '{}'", ran.display())]);

    let mut command = crate::command::command(&clone).unwrap();
    command.env_remove("GIT_NO_LAZY_FETCH").args(["cat-file", "blob", "HEAD:file"]);
    assert_eq!(crate::command::run(command, &[], crate::command::ANSWER), Err(Failed::Refused));
    assert!(!asked.load(Ordering::SeqCst), "the address was asked");
    assert!(!ran.exists(), "the helper was run");
}

// Breaks (bug, data loss): a committed file whose commit cannot be read counts as added, and taking the change back
// empties it.
#[test]
fn a_file_is_added_only_when_the_commit_is_known_to_lack_it() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let sub = root.join("sub");
    fs::create_dir(&sub).unwrap();
    git(root, &["init", "-q"]);
    let (kept, new) = (sub.join("kept"), sub.join("new"));
    fs::write(&kept, "one\n").unwrap();
    git(root, &["add", "."]);
    assert_eq!(FileHead::find(&kept), Some(FileHead::Added), "before the first commit");
    git(root, &["commit", "-qm", "First"]);
    fs::write(&new, "two\n").unwrap();
    git(root, &["add", "."]);
    assert!(matches!(FileHead::find(&kept), Some(FileHead::Blob(_))));
    assert_eq!(FileHead::find(&new), Some(FileHead::Added));

    let tree = crate::command::output(root, &["rev-parse", "HEAD:sub"]).unwrap();
    let tree = String::from_utf8(tree).unwrap();
    let object = root.join(".git/objects").join(&tree[..2]).join(tree[2..].trim_end());
    fs::rename(&object, root.join("tree")).unwrap();
    assert_eq!(FileHead::find(&kept), None, "a missing folder of the commit");
    fs::rename(root.join("tree"), &object).unwrap();

    let branch = crate::command::output(root, &["symbolic-ref", "HEAD"]).unwrap();
    let branch = String::from_utf8(branch).unwrap().trim_end().to_owned();
    let head = root.join(".git").join(&branch);
    let commit = fs::read(&head).unwrap();
    fs::write(&head, "").unwrap();
    assert_eq!(FileHead::find(&kept), None, "a branch that cannot be read");
    fs::write(&head, commit).unwrap();

    git(root, &["pack-refs", "--all"]);
    let name = branch.strip_prefix("refs/heads/").unwrap().to_uppercase();
    git(root, &["symbolic-ref", "HEAD", &format!("refs/heads/{name}")]);
    assert_eq!(FileHead::find(&kept), None, "a packed branch under a name in another letter case");
}
