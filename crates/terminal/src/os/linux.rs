//! What Linux's process folder says about the programs of a shell's terminal.

use rustix::process::Pid;

/// The name the system reports for the group's leader, else for another member: the leader may have gone while
/// the group runs on (`a | b`). Read in `/proc`.
pub(super) fn program_name(group: Pid) -> Option<String> {
    let comm = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok();
    let group = group.as_raw_nonzero().get() as u32;
    let name = comm(group).or_else(|| {
        let members =
            std::fs::read_dir("/proc").ok()?.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok());
        members.filter(|pid| group_of(*pid) == Some(group)).find_map(comm)
    })?;
    Some(name.trim_end_matches('\n').to_string())
}

/// The process group in `/proc/<pid>/stat`: the third field after the name, which may itself hold spaces.
fn group_of(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit(')').next()?.split_whitespace().nth(2)?.parse().ok()
}
