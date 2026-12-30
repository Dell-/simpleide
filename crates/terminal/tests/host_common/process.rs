//! What the tests ask the system about a process: Linux reads `/proc`, elsewhere `ps` answers.

/// The letter of the process's state (`S` sleeping, `Z` zombie); none once it is reaped.
#[cfg(target_os = "linux")]
pub fn state(pid: u32) -> Option<char> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit(')').next()?.trim().chars().next()
}

#[cfg(not(target_os = "linux"))]
pub fn state(pid: u32) -> Option<char> {
    let ps = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().expect("ps runs");
    String::from_utf8_lossy(&ps.stdout).trim().chars().next()
}

/// Alive = not reaped and not a zombie.
pub fn pid_alive(pid: u32) -> bool {
    !matches!(state(pid), None | Some('Z'))
}
