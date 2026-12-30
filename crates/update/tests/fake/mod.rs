//! Builds of `tests/bin/fake.rs`: real executables that an update installs and runs.

use std::env::consts::EXE_SUFFIX;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use update::Version;

pub const HELPER: &str = "simple-ide-terminal-host";

pub fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

pub fn soon() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

pub fn file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}{EXE_SUFFIX}"))
}

pub fn compile(into: &Path, role: &str, name: &str, version: &str) -> PathBuf {
    let program = file(into, name);
    let spec = format!("{role} {name} {version}");
    // Built by the lane beside the test programs, as a PC has no compiler.
    let built = std::env::current_exe().unwrap().with_file_name("fake.program");
    if built.exists() {
        fs::copy(built, &program).unwrap();
        let mut end = fs::OpenOptions::new().append(true).open(&program).unwrap();
        write!(end, "\nFAKE-SPEC:{spec}").unwrap();
        return program;
    }
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/bin/fake.rs");
    let mut rustc = Command::new("rustc");
    rustc.args(["--edition", "2024", source, "-o"]).arg(&program).env("FAKE_SPEC", spec).current_dir(into);
    assert!(rustc.status().unwrap().success());
    // On Windows the linker leaves the debug information beside the program.
    let _ = fs::remove_file(program.with_extension("pdb"));
    program
}

pub fn version_of(program: &Path) -> String {
    let answer = Command::new(program).arg("--version").output().unwrap();
    String::from_utf8(answer.stdout).unwrap().trim_end().into()
}

/// Ends the process when a test fails too: Windows cannot remove the folder of a running program.
pub struct Running(pub Child);

impl Running {
    /// Starts `program` and returns once it runs, held until this is dropped.
    pub fn hold(program: &Path, ready: &Path) -> Running {
        let running = Running(Command::new(program).arg("hold").arg(ready).spawn().unwrap());
        let deadline = soon();
        while !ready.exists() {
            assert!(Instant::now() < deadline, "{} did not start", program.display());
            sleep(Duration::from_millis(20));
        }
        running
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
