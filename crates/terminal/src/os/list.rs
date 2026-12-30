//! What the lists of processes of macOS and Windows say, read apart from the calls, so that every system tests the
//! reading.

use crate::Running;

/// The room for the pids of a first look, and of the one larger try after a list that filled it.
const ROOMS: [usize; 2] = [64, 4096];

/// The pids `list` finds. It is given the room and answers how many pids it wrote and the system's error number,
/// zero before the call, as macOS's list calls answer 0 for a failure too. `None` for every doubt.
pub(super) fn listed(mut list: impl FnMut(&mut [i32]) -> (i32, i32)) -> Option<Vec<i32>> {
    for room in ROOMS {
        let mut pids = vec![0; room];
        let (count, error) = list(&mut pids);
        if error != 0 {
            return None;
        }
        let count = usize::try_from(count).ok()?;
        // A list that filled its room may be cut short.
        if count < room {
            pids.truncate(count);
            return Some(pids);
        }
    }
    None
}

/// What runs behind a shell that holds its terminal, from the list of its children. `look` gives a process's start
/// time and name.
#[cfg(any(target_os = "macos", test))]
pub(super) fn running_behind(children: Option<Vec<i32>>, look: impl FnMut(i32) -> Option<(u64, String)>) -> Running {
    match children {
        None => Running::Unknown,
        Some(children) if children.is_empty() => Running::Idle,
        Some(children) => {
            let oldest = children.into_iter().filter_map(look).min_by_key(|(started, _)| *started);
            Running::Background(oldest.map(|(_, name)| name))
        }
    }
}

/// What runs in a Windows terminal, from the list of its job: every program there but the shell and console hosts.
#[cfg(any(windows, test))]
pub(super) fn running_in_job(pids: Option<Vec<i32>>, shell: i32, name: impl FnMut(i32) -> Option<String>) -> Running {
    let Some(pids) = pids else {
        return Running::Unknown;
    };
    let console_host =
        |name: &String| name.eq_ignore_ascii_case("conhost") || name.eq_ignore_ascii_case("OpenConsole");
    let mut programs = pids
        .into_iter()
        .filter(|pid| *pid != shell)
        .map(name)
        .filter(|name| !name.as_ref().is_some_and(console_host))
        .peekable();
    if programs.peek().is_none() {
        return Running::Idle;
    }
    Running::Front(programs.flatten().next())
}

/// The name of the group's leader, else of a member: the leader may have gone while the group runs on (`a | b`).
#[cfg(any(target_os = "macos", test))]
pub(super) fn name_in_group(
    group: i32,
    members: impl FnOnce() -> Option<Vec<i32>>,
    mut look: impl FnMut(i32) -> Option<(u64, String)>,
) -> Option<String> {
    let found = look(group).or_else(|| members()?.into_iter().find_map(look));
    found.map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list call that finds `found` pids, numbered from 1, in whatever room it gets.
    fn finds(found: usize) -> impl FnMut(&mut [i32]) -> (i32, i32) {
        move |room| {
            let written = found.min(room.len());
            (1..).zip(&mut room[..written]).for_each(|(pid, place)| *place = pid);
            (written as i32, 0)
        }
    }

    fn pids(count: usize) -> Vec<i32> {
        (1..=count as i32).collect()
    }

    // Bug: a list cut short at the end of its room taken as whole.
    #[test]
    fn a_list_is_whole_when_it_leaves_room_and_one_larger_try_follows_one_that_did_not() {
        assert_eq!(listed(finds(0)), Some(Vec::new()));
        assert_eq!(listed(finds(3)), Some(pids(3)));
        assert_eq!(listed(finds(ROOMS[0])), Some(pids(ROOMS[0])));
        assert_eq!(listed(finds(ROOMS[1])), None);
    }

    // Bug: the call's 0 for a failure read as "no children", and a program ended without a question.
    #[test]
    fn a_list_call_that_failed_is_unknown_never_idle() {
        let failed = |_: &mut [i32]| (0, 3);
        assert_eq!(listed(failed), None);
        assert_eq!(listed(|_: &mut [i32]| (-1, 0)), None);
        assert_eq!(running_behind(listed(failed), |_| None), Running::Unknown);
        assert_eq!(running_behind(listed(finds(ROOMS[1])), |_| None), Running::Unknown);
        assert_eq!(running_behind(listed(finds(0)), |_| None), Running::Idle);
    }

    // Bug: a child listed first or with the lowest pid named instead of the oldest; a child that cannot be looked at
    // (another user's) taken for none.
    #[test]
    fn a_shell_with_children_has_them_in_the_background_named_by_the_oldest_that_answers() {
        let look = |pid: i32| match pid {
            1 => Some((300, "newer".to_string())),
            2 => Some((200, "older".to_string())),
            _ => None,
        };
        let named = Running::Background(Some("older".into()));
        assert_eq!(running_behind(Some(vec![3, 1, 2]), look), named);
        assert_eq!(running_behind(Some(vec![3]), look), Running::Background(None));
    }

    // Bug: a program in the job read as none, or the shell or a console host named as one.
    #[test]
    fn a_job_runs_its_first_named_program_beside_the_shell_and_console_hosts() {
        let name = |pid: i32| match pid {
            1 => Some("cmd".to_string()),
            2 => Some("ConHost".to_string()),
            3 => Some("openconsole".to_string()),
            4 => Some("ping".to_string()),
            5 => Some("node".to_string()),
            _ => None,
        };
        let running = |pids: &[i32]| running_in_job(Some(pids.to_vec()), 1, name);
        assert_eq!(running(&[1]), Running::Idle);
        assert_eq!(running(&[2, 1, 3]), Running::Idle);
        assert_eq!(running(&[]), Running::Idle);
        assert_eq!(running(&[1, 2, 4, 5]), Running::Front(Some("ping".into())));
        assert_eq!(running(&[9, 5]), Running::Front(Some("node".into())));
        assert_eq!(running(&[1, 9]), Running::Front(None));
        assert_eq!(running_in_job(None, 1, name), Running::Unknown);
    }

    // Bug: no name for a group whose leader has ended while another member runs on.
    #[test]
    fn a_group_is_named_by_its_leader_and_else_by_a_member() {
        let look = |pid: i32| (pid != 9).then(|| (1, format!("p{pid}")));
        assert_eq!(name_in_group(7, || panic!("the leader answers"), look), Some("p7".into()));
        assert_eq!(name_in_group(9, || Some(vec![9, 8]), look), Some("p8".into()));
        assert_eq!(name_in_group(9, || Some(vec![9]), look), None);
        assert_eq!(name_in_group(9, || None, look), None);
    }
}
