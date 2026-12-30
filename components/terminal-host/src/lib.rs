//! Background terminals: runs the terminals in a program beside the window, so that a restart or an update does not end
//! them.

use std::io;
use std::path::Path;

use contract::{CannotRun, Component, Contributes, LaunchFacts, Point as _, RuntimeProblem, Start};
use gpui_kit::component::IconName;
use terminal::host::{self, FolderFault, HelperProblem, WindowRights};
use terminal_points::{HostCommand, HostProgram, HostStart, ShellHost};
use workbench::{RuntimeFault, HostLaunchFault, host_cannot_run};

const ID: &str = "terminal-host";

pub const COMPONENT: Component = Component {
    id: ID,
    name: "Background terminals",
    // A stand-in, as Terminal's own.
    icon: IconName::FolderOpen,
    written_for: 14,
    can_run: Some(check),
    keeps: Some(terminal::protocol::PROTOCOL),
    requires: &["terminal"],
    replaces: None,
    contributes: &[Contributes { point: ShellHost::ID, what: "Terminal: your terminals keep running through a restart or an update" }],
    start,
};

fn start(start: &mut Start) {
    start.contribute::<ShellHost>(HostProgram { component: ID, command: host_command });
}

fn host_command(start: HostStart<'_>) -> io::Result<HostCommand> {
    Ok(HostCommand { program: start.launch.helper(host::HELPER_NAME), env: start.env.to_vec() })
}

fn check(facts: &dyn LaunchFacts) -> Result<(), CannotRun> {
    if !host::on_this_system() {
        return Err(cannot_run(HostLaunchFault::NotOnThisSystem, facts));
    }
    check_on_a_host_system(host::window_rights(), host::folder_fault, facts)
}

/// The check where the system has a host, over what the system answers of the window's rights and of the folder.
pub fn check_on_a_host_system(
    rights: WindowRights,
    folder_fault: impl Fn(&Path) -> Option<FolderFault>,
    facts: &dyn LaunchFacts,
) -> Result<(), CannotRun> {
    // Before the folder: a window that gets no host makes none.
    match rights {
        WindowRights::Ordinary | WindowRights::AlwaysAdministrator => {}
        WindowRights::StartedAsAdministrator => {
            return Err(cannot_run(HostLaunchFault::StartedAsAdministrator, facts));
        }
        WindowRights::CannotTell => return Err(cannot_run(HostLaunchFault::CannotTellRights, facts)),
    }
    if let Some(problem) = host::helper_problem(&facts.helper(host::HELPER_NAME)) {
        let fault = match problem {
            HelperProblem::Missing => HostLaunchFault::HelperMissing,
            HelperProblem::NotAFile | HelperProblem::NotExecutable => HostLaunchFault::HelperUnusable,
        };
        return Err(cannot_run(fault, facts));
    }
    let made = facts.runtime();
    // The judge is asked about a folder the maker refused too: it can say more than "not a folder" of a link.
    let at = match &made {
        Ok(folder) | Err(RuntimeProblem::Unusable { folder, .. }) => Some(folder),
        Err(RuntimeProblem::NoPlace) => None,
    };
    if let Some((folder, fault)) = at.and_then(|folder| Some((folder, folder_fault(folder)?))) {
        let fault = match &fault {
            FolderFault::Link => RuntimeFault::Link(folder),
            FolderFault::AnotherUsers => RuntimeFault::AnotherUsers(folder),
            FolderFault::OpenToOthers => RuntimeFault::OpenToOthers(folder),
            FolderFault::Unreadable(text) => RuntimeFault::Refused(folder, text),
        };
        return Err(cannot_run(HostLaunchFault::Runtime(fault), facts));
    }
    let folder = made.map_err(|problem| cannot_run(HostLaunchFault::Runtime(runtime_fault(&problem)), facts))?;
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
    let home = workbench::home_to_shorten(|name| facts.var(name));
    let (reason, fix) = host_cannot_run(fault, home.as_deref());
    let not_on_this_system = fault == HostLaunchFault::NotOnThisSystem;
    let said_at_start = !matches!(fault, HostLaunchFault::StartedAsAdministrator | HostLaunchFault::CannotTellRights);
    CannotRun { reason, fix, not_on_this_system, said_at_start }
}
