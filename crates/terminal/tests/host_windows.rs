//! The host as a whole on a real Windows, with the clients and the guard of the host's suites.
#![cfg(all(windows, feature = "test-support"))]

mod host_common;
mod temp_home;

use host_common::{Control, Data, Host, LIMIT, pid_alive};
use temp_home::temp_home_env;
use terminal::protocol::Role;

/// A host whose `cmd` reads no `AutoRun` of the PC's user.
fn host() -> Host {
    Host::start_with(|config| config.shell_arguments = vec!["/d".into()])
}

fn spawned(host: &Host, folder: &tempfile::TempDir) -> Control {
    let mut control = Control::open(host, Role::Open);
    control.spawn(1, folder.path(), temp_home_env(folder.path()));
    control
}

// Bug: the test's arguments stay on the test's thread, so a host's PowerShell writes the history of the PC's user.
#[test]
fn a_hosts_shell_is_started_with_the_arguments_of_the_test() {
    let folder = tempfile::tempdir().unwrap();
    let arguments = ["/d", "/k", "echo through^-the-host"].map(String::from);
    let host = Host::start_with(|config| config.shell_arguments = arguments.into());
    let mut control = spawned(&host, &folder);
    control.shell_pid(&host, 1);

    Data::attach(&host, 1).read_until("through-the-host", LIMIT);
}

// Bug: a shell that outlives its host, or a guard that cannot tell and so lets one stay behind on the PC.
#[test]
fn a_hosts_shell_is_alive_until_the_host_has_ended() {
    let folder = tempfile::tempdir().unwrap();
    let host = host();
    let mut control = spawned(&host, &folder);
    let shell = control.shell_pid(&host, 1);
    Data::attach(&host, 1).run("echo ran^-it", "ran-it");
    assert!(pid_alive(shell), "the shell runs");

    drop(host);

    assert!(!pid_alive(shell), "the shell is left behind");
}
