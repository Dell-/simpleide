//! The host's idle test, alone in its own test binary: the process counts every thread's CPU and context switches, so
//! no other test may run beside it. Linux (`/proc`).
#![cfg(target_os = "linux")]

mod host_common;
mod temp_home;

use std::time::Duration;

use host_common::{Control, Data, Host};
use temp_home::temp_home_env;
use terminal::protocol::Role;

/// (utime + stime ticks of the process, context switches of every thread but this one), from `/proc`.
fn sample() -> (u64, u64) {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let fields: Vec<&str> = stat.rsplit(')').next().unwrap().split_whitespace().collect();
    let ticks = fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap();
    let own = std::fs::read_link("/proc/thread-self").unwrap().file_name().unwrap().to_str().unwrap().to_string();
    let mut switches = 0;
    for task in std::fs::read_dir("/proc/self/task").unwrap().flatten() {
        if task.file_name().to_str() == Some(own.as_str()) {
            continue;
        }
        let Ok(status) = std::fs::read_to_string(task.path().join("status")) else { continue };
        switches += status
            .lines()
            .filter(|l| l.starts_with("voluntary_ctxt_switches") || l.starts_with("nonvoluntary_ctxt_switches"))
            .filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
            .sum::<u64>();
    }
    (ticks, switches)
}

// Break: a polling loop in any host thread (a sleep-and-check accept, relay or control reader). A thread that
// blocks in a read does not wake: no CPU ticks and no context switches over 2 s with one attached, quiet shell.
#[test]
fn an_idle_host_with_an_attached_window_and_a_quiet_shell_burns_no_cpu_and_wakes_no_thread() {
    let host = Host::start();
    let dir = tempfile::tempdir().unwrap();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    let mut data = Data::attach(&host, 1);
    data.run("echo quiet-$((1+1))", "quiet-2");
    std::thread::sleep(Duration::from_millis(500)); // the prompt and the last reads settle
    let (ticks_before, switches_before) = sample();
    std::thread::sleep(Duration::from_secs(2));
    let (ticks_after, switches_after) = sample();
    assert!(ticks_after - ticks_before <= 1, "{} CPU ticks while idle", ticks_after - ticks_before);
    assert!(switches_after - switches_before <= 4, "{} thread wake-ups while idle", switches_after - switches_before);
}
