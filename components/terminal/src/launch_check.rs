//! Whether Terminal can run in this launch.

use std::path::PathBuf;

use contract::{CannotRun, LaunchFacts, RuntimeProblem};
use terminal::ShellPath;
use terminal::host::{self, HelperProblem};
use workbench::{RuntimeFault, TerminalLaunchFault, terminal_cannot_run};

pub(crate) fn check(shell: ShellPath, facts: &dyn LaunchFacts) -> Result<(), CannotRun> {
    match shell {
        ShellPath::Host => check_host(facts),
        ShellPath::Direct => Ok(()),
        ShellPath::None => Err(cannot_run(TerminalLaunchFault::NotOnThisSystem, facts)),
    }
}

fn check_host(facts: &dyn LaunchFacts) -> Result<(), CannotRun> {
    if let Some(problem) = host::helper_problem(&facts.helper(host::HELPER_NAME)) {
        let fault = match problem {
            HelperProblem::Missing => TerminalLaunchFault::HelperMissing,
            HelperProblem::NotAFile | HelperProblem::NotExecutable => TerminalLaunchFault::HelperUnusable,
        };
        return Err(cannot_run(fault, facts));
    }
    let folder =
        facts.runtime().map_err(|problem| cannot_run(TerminalLaunchFault::Runtime(runtime_fault(&problem)), facts))?;
    if !host::socket_fits(&folder) {
        return Err(cannot_run(TerminalLaunchFault::Runtime(RuntimeFault::PathTooLong(&folder)), facts));
    }
    Ok(())
}

pub(crate) fn runtime_fault(problem: &RuntimeProblem) -> RuntimeFault<'_> {
    match problem {
        RuntimeProblem::NoPlace => RuntimeFault::NoHome,
        RuntimeProblem::Unusable { folder, fault } => match fault {
            contract::RuntimeFault::NotAFolder => RuntimeFault::NotAFolder(folder),
            contract::RuntimeFault::AnotherUsers => RuntimeFault::AnotherUsers(folder),
            contract::RuntimeFault::Refused(text) => RuntimeFault::Refused(folder, text),
        },
    }
}

fn cannot_run(fault: TerminalLaunchFault, facts: &dyn LaunchFacts) -> CannotRun {
    let home = facts.var("HOME").map(PathBuf::from);
    let (reason, fix) = terminal_cannot_run(fault, home.as_deref());
    let not_on_this_system = fault == TerminalLaunchFault::NotOnThisSystem;
    CannotRun { reason, fix, not_on_this_system }
}
