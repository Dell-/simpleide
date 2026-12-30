//! Background terminals: runs the terminals in a program beside the window, so that a restart or an update does not end
//! them.

use std::io;
use std::path::PathBuf;
use std::process::Child;

use contract::{CannotRun, Component, Contributes, LaunchFacts, Point as _, RuntimeProblem, Start};
use gpui_kit::component::IconName;
use terminal::host::{self, HelperProblem};
use terminal_points::{HostProgram, HostStart, ShellHost};
use workbench::{RuntimeFault, HostLaunchFault, host_cannot_run};

const ID: &str = "terminal-host";

pub const COMPONENT: Component = Component {
    id: ID,
    name: "Background terminals",
    // A stand-in, as Terminal's own.
    icon: IconName::FolderOpen,
    written_for: 13,
    can_run: Some(check),
    keeps: Some(terminal::protocol::PROTOCOL),
    requires: &["terminal"],
    replaces: None,
    contributes: &[Contributes { point: ShellHost::ID, what: "Terminal: your terminals keep running through a restart or an update" }],
    start,
};

fn start(start: &mut Start) {
    start.contribute::<ShellHost>(HostProgram { component: ID, start: start_host });
}

fn start_host(start: HostStart<'_>) -> io::Result<Child> {
    host::spawn(&start.launch.helper(host::HELPER_NAME), start.runtime, start.env)
}

fn check(facts: &dyn LaunchFacts) -> Result<(), CannotRun> {
    if !host::on_this_system() {
        return Err(cannot_run(HostLaunchFault::NotOnThisSystem, facts));
    }
    if let Some(problem) = host::helper_problem(&facts.helper(host::HELPER_NAME)) {
        let fault = match problem {
            HelperProblem::Missing => HostLaunchFault::HelperMissing,
            HelperProblem::NotAFile | HelperProblem::NotExecutable => HostLaunchFault::HelperUnusable,
        };
        return Err(cannot_run(fault, facts));
    }
    let folder =
        facts.runtime().map_err(|problem| cannot_run(HostLaunchFault::Runtime(runtime_fault(&problem)), facts))?;
    if !host::socket_fits(&folder) {
        return Err(cannot_run(HostLaunchFault::Runtime(RuntimeFault::PathTooLong(&folder)), facts));
    }
    Ok(())
}

fn runtime_fault(problem: &RuntimeProblem) -> RuntimeFault<'_> {
    match problem {
        RuntimeProblem::NoPlace => RuntimeFault::NoHome,
        RuntimeProblem::Unusable { folder, fault } => match fault {
            contract::RuntimeFault::NotAFolder => RuntimeFault::NotAFolder(folder),
            contract::RuntimeFault::AnotherUsers => RuntimeFault::AnotherUsers(folder),
            contract::RuntimeFault::Refused(text) => RuntimeFault::Refused(folder, text),
        },
    }
}

fn cannot_run(fault: HostLaunchFault, facts: &dyn LaunchFacts) -> CannotRun {
    let home = facts.var("HOME").map(PathBuf::from);
    let (reason, fix) = host_cannot_run(fault, home.as_deref());
    let not_on_this_system = fault == HostLaunchFault::NotOnThisSystem;
    CannotRun { reason, fix, not_on_this_system }
}
