//! What the tests ask the system about a process: Linux reads `/proc`, elsewhere `ps` answers.

use std::ffi::OsStr;

/// The folder in which a program finds its own open descriptors.
pub(crate) const OWN_DESCRIPTORS: &str = if cfg!(target_os = "linux") { "/proc/self/fd" } else { "/dev/fd" };

#[cfg(not(target_os = "linux"))]
fn ps(args: &[&str]) -> String {
    let ps = std::process::Command::new("ps").args(args).output().expect("ps runs");
    String::from_utf8_lossy(&ps.stdout).into_owned()
}

/// The letter of the process's state (`S` sleeping, `Z` zombie); none once it is reaped.
#[cfg(target_os = "linux")]
pub(crate) fn process_state(pid: u32) -> Option<char> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit(')').next()?.trim().chars().next()
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn process_state(pid: u32) -> Option<char> {
    ps(&["-o", "stat=", "-p", &pid.to_string()]).trim().chars().next()
}

/// Reaped or a zombie.
pub(crate) fn process_gone(pid: u32) -> bool {
    matches!(process_state(pid), None | Some('Z'))
}

/// Empty for a moment in a process whose program has only just been started.
#[cfg(target_os = "linux")]
pub(crate) fn process_command_line(pid: u32) -> String {
    String::from_utf8_lossy(&std::fs::read(format!("/proc/{pid}/cmdline")).unwrap()).into_owned()
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn process_command_line(pid: u32) -> String {
    ps(&["-ww", "-o", "command=", "-p", &pid.to_string()]).trim().into()
}

/// The variables of the process, as `NAME=value`.
#[cfg(target_os = "linux")]
pub(crate) fn process_environment(pid: u32) -> Vec<String> {
    let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap();
    environ.split(|byte| *byte == 0).map(|entry| String::from_utf8_lossy(entry).into_owned()).collect()
}

/// `ps` puts them behind the command line, parted by spaces: a value with a space in it comes apart.
#[cfg(not(target_os = "linux"))]
pub(crate) fn process_environment(pid: u32) -> Vec<String> {
    let line = ps(&["-E", "-ww", "-o", "command=", "-p", &pid.to_string()]);
    line.split_whitespace().map(String::from).collect()
}

/// The processes whose arguments hold `flag` followed by `value`.
#[cfg(target_os = "linux")]
pub(crate) fn processes_given(flag: &str, value: &OsStr) -> Vec<u32> {
    let given = |pid: &u32| {
        let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let args: Vec<&[u8]> = line.split(|byte| *byte == 0).collect();
        args.windows(2).any(|pair| pair[0] == flag.as_bytes() && pair[1] == value.as_encoded_bytes())
    };
    let processes = std::fs::read_dir("/proc").unwrap();
    let pids = processes.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok());
    pids.filter(given).collect()
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn processes_given(flag: &str, value: &OsStr) -> Vec<u32> {
    let wanted = format!(" {flag} {} ", value.to_str().expect("a UTF-8 path"));
    let given = |line: &str| {
        let (pid, command) = line.trim_start().split_once(' ')?;
        format!("{command} ").contains(&wanted).then(|| pid.parse().ok())?
    };
    ps(&["-A", "-ww", "-o", "pid=,command="]).lines().filter_map(given).collect()
}

/// How many children the process has, zombies included.
#[cfg(target_os = "linux")]
pub(crate) fn child_count(parent: u32) -> usize {
    let tasks = std::fs::read_dir(format!("/proc/{parent}/task")).unwrap();
    let listed = tasks.map(|task| std::fs::read_to_string(task.unwrap().path().join("children")).unwrap_or_default());
    listed.map(|children| children.split_whitespace().count()).sum()
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn child_count(parent: u32) -> usize {
    ps(&["-A", "-o", "ppid="]).lines().filter(|line| line.trim().parse() == Ok(parent)).count()
}
