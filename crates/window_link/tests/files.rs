//! A file goes to the window that has its folder open.

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use window_link::{Listener, open};

// Breaks (bug): the file goes to no window although one has its project open, or to the wrong one; a
// closed or a crashed window takes it.
#[test]
fn a_file_goes_to_the_window_with_the_closest_folder() {
    let guard = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(guard.path()).unwrap();
    fs::create_dir_all(root.join("project/sub")).unwrap();
    let dir = root.join("windows");
    let window = |folder: &str| -> (Listener, Receiver<PathBuf>) {
        let (send, files) = channel();
        (Listener::start(&dir, &root.join(folder), move |file| drop(send.send(file))).unwrap(), files)
    };
    let next = |files: &Receiver<PathBuf>| files.recv_timeout(Duration::from_secs(5)).unwrap();
    let (inside, beside) = (root.join("project/sub/ä b\n.txt"), root.join("other.txt"));

    assert!(!open(&dir, &inside), "no window at all");
    let (_outer, outer) = window("project");
    let (inner, within) = window("project/sub");
    assert!(open(&dir, &inside));
    assert_eq!(next(&within), inside);
    assert!(!open(&dir, &beside), "outside every folder");
    drop(inner);
    fs::write(dir.join("1.json"), format!("{{\"folder\":\"{}\",\"key\":\"k\"}}", root.join("project/sub").display()))
        .unwrap();
    assert!(open(&dir, &inside));
    assert_eq!(next(&outer), inside);
    assert!(within.try_recv().is_err() && outer.try_recv().is_err());
}
