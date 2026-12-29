//! A test that could hang or fill the memory runs in a process of its own, under a time limit and a memory limit.

use crate::os::HAS_SH;
use std::io::{Read as _, Seek as _};
use std::process::Command;
use std::time::{Duration, Instant};

const CHILD: &str = "WORKBENCH_BOUNDED_TEST";
const TIME_LIMIT: Duration = Duration::from_secs(30);
/// Virtual memory of the child, in KiB.
const MEMORY_KIB: u32 = 1024 * 1024;

/// `true`: this is the bounded process, run the test's body. Else the named test was run in one and has passed.
/// `module` is the caller's `module_path!()`. Without `sh` (Windows) the body runs unbounded.
pub(crate) fn in_bounds(module: &str, test: &str) -> bool {
    if !HAS_SH || std::env::var_os(CHILD).is_some() {
        return true;
    }
    let inside = module.split_once("::").map_or("", |(_, inside)| inside);
    let name = format!("{inside}::{test}");
    let mut output = tempfile::tempfile().unwrap();
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(format!("ulimit -v {MEMORY_KIB} 2>/dev/null; exec \"$0\" \"$@\""))
        .arg(std::env::current_exe().unwrap())
        .args([name.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .stdout(output.try_clone().unwrap())
        .stderr(output.try_clone().unwrap())
        .spawn()
        .unwrap();
    let end = Instant::now() + TIME_LIMIT;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() >= end {
            child.kill().unwrap();
            child.wait().unwrap();
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let mut text = Vec::new();
    output.rewind().unwrap();
    output.read_to_end(&mut text).unwrap();
    let text = String::from_utf8_lossy(&text);
    let Some(status) = status else { panic!("{name} ran longer than {TIME_LIMIT:?}:\n{text}") };
    // "1 passed": a mistyped name would run no test and succeed.
    assert!(status.success() && text.contains("1 passed"), "{name} failed ({status}):\n{text}");
    false
}
