//! `os::parent_of`, `os::start_time` and `os::user_id`: real processes started by the test.
mod common;

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command};

    use super::common;
    use claude_code::os;

    /// A child that is killed and waited for when the test ends, whatever happens.
    struct Guard(Child);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn sleep_binary() -> PathBuf {
        ["/bin/sleep", "/usr/bin/sleep"].iter().map(PathBuf::from).find(|p| p.exists()).expect("a sleep binary")
    }

    /// Starts `program 30` (killed by the guard) with a temporary HOME and XDG folders, never the user's.
    fn start(program: &Path, root: &Path) -> Guard {
        let child = Command::new(program)
            .arg("30")
            .env_clear()
            .envs(common::temp_home_env(root))
            .spawn()
            .expect("the child starts");
        Guard(child)
    }

    /// Break: the parent read from the wrong stat word, a start time that is not stable between two calls, or one
    /// that is the same for every process. A bug.
    #[test]
    fn a_child_has_this_process_as_parent_and_its_own_start_time() {
        let tmp = tempfile::tempdir().unwrap();
        // The clock tick is 10 ms: a child started within the test binary's first tick would share its start time.
        std::thread::sleep(std::time::Duration::from_millis(100));
        let child = start(&sleep_binary(), tmp.path());
        let pid = child.0.id();
        assert_eq!(os::parent_of(pid), Some(std::process::id()));
        let first = os::start_time(pid).expect("the child's start time");
        assert_eq!(os::start_time(pid), Some(first), "stable between two calls");
        let own = os::start_time(std::process::id()).expect("this process's start time");
        assert_ne!(first, own);
        assert!(first > 0 && own > 0);
        // A process that does not exist is unknown, not a guess.
        assert_eq!(os::parent_of(4_194_303), None);
        assert_eq!(os::start_time(4_194_303), None);
    }

    /// Break: the stat line cut at the first `)` (or the last `(`) instead of the last `)`: a process name that holds
    /// `) (` shifts every word. A bug.
    #[test]
    fn a_process_name_with_parentheses_does_not_shift_the_fields() {
        let tmp = tempfile::tempdir().unwrap();
        let odd = tmp.path().join("a) (b");
        std::fs::copy(sleep_binary(), &odd).unwrap();
        let child = start(&odd, tmp.path());
        let pid = child.0.id();
        assert_eq!(os::parent_of(pid), Some(std::process::id()));
        let plain = start(&sleep_binary(), tmp.path());
        // Started in order (the child after this process, the plain child after it): the start times are too.
        let odd_start = os::start_time(pid).expect("start time of the odd-named child");
        let plain_start = os::start_time(plain.0.id()).expect("start time of the plain child");
        let own = os::start_time(std::process::id()).unwrap();
        assert!(own <= odd_start && odd_start <= plain_start, "{own} <= {odd_start} <= {plain_start}");
    }

    /// Break: the user id read from the environment (`$UID` is not exported) or a constant. A bug.
    #[test]
    fn the_user_id_is_the_owner_of_a_file_this_process_makes() {
        use std::os::unix::fs::MetadataExt;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("mine");
        std::fs::write(&file, "x").unwrap();
        let owner = std::fs::metadata(&file).unwrap().uid();
        assert_eq!(os::user_id(), Some(owner));
    }
}

/// Break: a platform without `/proc` answering a guess instead of "unknown". A bug.
#[cfg(not(target_os = "linux"))]
#[test]
fn on_another_system_the_answers_are_unknown() {
    assert_eq!(claude_code::os::parent_of(std::process::id()), None);
    assert_eq!(claude_code::os::start_time(std::process::id()), None);
    assert_eq!(claude_code::os::user_id(), None);
}
