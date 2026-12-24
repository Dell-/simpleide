//! What a watch of many folders costs the system. Alone in its binary: it counts the whole process.

#![cfg(target_os = "linux")]

use std::collections::HashSet;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use file_tree::FolderWatch;

const BOUND: Duration = Duration::from_secs(5);

fn inotify_instances() -> usize {
    let links = std::fs::read_dir("/proc/self/fd").unwrap().filter_map(|fd| std::fs::read_link(fd.ok()?.path()).ok());
    links.filter(|link| link.as_os_str() == "anon_inode:inotify").count()
}

fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").unwrap().count()
}

#[test]
fn forty_folders_are_watched_with_one_instance_and_at_most_two_threads() {
    let dir = tempfile::tempdir().unwrap();
    let folders: Vec<_> = (0..40).map(|n| dir.path().join(format!("f{n}"))).collect();
    for folder in &folders {
        std::fs::create_dir(folder).unwrap();
    }
    assert_eq!(inotify_instances(), 0);
    let before = threads();

    let (tx, rx) = mpsc::channel();
    let mut watch = FolderWatch::start_folders(move |batch| {
        let _ = tx.send(batch);
    })
    .unwrap();
    watch.watch_only(&folders);
    let mut reported = HashSet::new();
    let end = Instant::now() + BOUND;
    while reported.len() < folders.len() {
        let batch = rx.recv_timeout(end.saturating_duration_since(Instant::now())).expect("every folder reported");
        reported.extend(batch);
    }
    assert_eq!(inotify_instances(), 1);
    assert!(threads() <= before + 2, "{} threads more", threads() - before);

    drop(watch);
    let end = Instant::now() + BOUND;
    while inotify_instances() != 0 {
        assert!(Instant::now() < end, "the instance stays");
        std::thread::yield_now();
    }
}
