//! The other parts' routes to a terminal whose shell is not there, and an agent's right to it.

use contract::points::Running;
use contract::{
    DispatchIssuer, DispatchOutcome, DispatchReceipt, TerminalError, TerminalInput, TerminalOpening, TerminalTarget,
    dispatch_pair,
};

use super::starting::{Gate, close_the_last_and_expect_no_shell, held, silent_shell};
use super::*;

type Opened = (TerminalTarget, DispatchReceipt, DispatchIssuer);

impl Fixture {
    /// A terminal asked for by a program, as the agents' tool asks.
    fn agent_opens(&self, folder: &Path, line: &str, cx: &mut TestAppContext) -> Result<Opened, TerminalError> {
        let terminals = self.ports(cx).terminals;
        let (issuer, permit) = dispatch_pair();
        let input = TerminalInput::Typed(line.into());
        let opening = TerminalOpening { folder: folder.into(), input, by: Some("codex".into()) };
        let opened = cx.update(|cx| terminals.open(opening, permit, cx));
        cx.run_until_parked();
        self.frame(cx);
        opened.map(|(target, receipt)| (target, receipt, issuer))
    }

    fn assert_gone(&self, target: &TerminalTarget, cx: &mut TestAppContext) {
        let terminals = self.ports(cx).terminals;
        cx.update(|cx| {
            assert_eq!(terminals.paste(target, "old", cx), Err(TerminalError::Gone));
            assert_eq!(terminals.enter(target, cx), Err(TerminalError::Gone));
            assert_eq!(terminals.read(target, 10, cx).err(), Some(TerminalError::Gone));
            assert!(terminals.running(target, cx).is_err());
        });
    }

    fn listed(&self, cx: &mut TestAppContext) -> Vec<contract::TerminalFacts> {
        let terminals = self.ports(cx).terminals;
        cx.update(|cx| terminals.list(cx).unwrap())
    }
}

// Breaks: an agent told "no program runs" before the shell exists; a receipt that waits for the issuer's 10 s; a dead
// tab listed; a command run after it was given up.
#[gpui_kit::test]
fn an_agents_terminal_is_listed_while_it_waits_and_not_after_its_start_failed(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let gate = Gate::install(cx);
    gate.release(1);
    let app = open(cx, Some(&folder));
    app.wait_for_shell_view(cx);
    app.change_shell("/no/such/shell", cx);
    let (target, receipt, _issuer) = app.agent_opens(&folder, "echo never", cx).unwrap();
    let rows = app.listed(cx);
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[1].target.clone(), rows[1].opened_by.as_deref()), (target.clone(), Some("codex")));
    let terminals = app.ports(cx).terminals;
    let (reader, probe) =
        cx.update(|cx| (terminals.read(&target, 10, cx).unwrap(), terminals.running(&target, cx).unwrap()));
    assert_eq!((reader(), probe()), (String::new(), Running::Unknown));
    assert_eq!(receipt.try_outcome(), None);

    gate.release(1);
    app.wait_for_shells(cx);
    app.wait_until("the failure", cx, |this, cx| !this.notices(cx).is_empty());
    assert!(matches!(receipt.try_outcome(), Some(DispatchOutcome::Refused(_))));
    assert_eq!(app.listed(cx).len(), 1);
    assert_eq!(app.tabs(cx).len(), 2);
    app.assert_gone(&target, cx);
}

// Breaks: a command typed after it was withdrawn; an agent's command behind what the user typed while it waited.
#[gpui_kit::test]
fn an_agents_first_command_is_typed_before_the_held_input_and_not_when_taken_back(cx: &mut TestAppContext) {
    for take_back in [false, true] {
        let (_guard, folder) = dir();
        let shell = silent_shell(&folder);
        let gate = Gate::install(cx);
        gate.release(1);
        let app = open_with(cx, Some(&folder), "/bin/sh", None);
        app.wait_for_shell_view(cx);
        app.change_shell(&shell, cx);
        let (target, receipt, issuer) = app.agent_opens(&folder, "first", cx).unwrap();
        let terminals = app.ports(cx).terminals;
        cx.update(|cx| terminals.paste(&target, "second", cx).unwrap());
        if take_back {
            assert!(issuer.cancel());
        }
        gate.release(1);
        app.wait_for_got(&folder, if take_back { "second" } else { "first\rsecond" }, cx);
        assert_eq!(matches!(receipt.try_outcome(), Some(DispatchOutcome::Dispatched)), !take_back);
    }
}

// Breaks (bug): an agent's input is held for the shell while the user has the tab, its command is typed after they
// took it, their own keys are lost with it, or a tab that waits for its shell cannot be given back.
#[gpui_kit::test]
fn the_user_takes_a_terminal_that_still_waits_and_gives_it_back(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let shell = silent_shell(&folder);
    let gate = Gate::install(cx);
    gate.release(1);
    let app = open_with(cx, Some(&folder), "/bin/sh", None);
    app.wait_for_shell_view(cx);
    app.change_shell(&shell, cx);
    let (target, receipt, _issuer) = app.agent_opens(&folder, "first", cx).unwrap();
    assert_eq!(receipt.try_outcome(), None);
    let terminals = app.ports(cx).terminals;
    cx.update(|cx| terminals.paste(&target, "behind", cx).unwrap());
    let tab = app.tabs(cx).remove(1);
    app.select_tab(&tab, cx);
    app.frame(cx);
    assert!(app.shows("terminal-yours", cx));
    assert!(matches!(receipt.try_outcome(), Some(DispatchOutcome::Refused(_))), "the command is given up at once");
    app.keys("x", cx);
    cx.update(|cx| {
        assert_eq!(terminals.paste(&target, "lost", cx), Err(TerminalError::Busy));
        assert_eq!(terminals.enter(&target, cx), Err(TerminalError::Busy));
        assert_eq!(terminals.close(&target, cx), Err(TerminalError::Busy));
    });
    app.frame(cx);
    assert!(app.shows("terminal-asked", cx));
    assert!(app.listed(cx)[1].user_has_it);

    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    app.frame(cx);
    app.click("terminal-return", cx);
    app.frame(cx);
    assert!(!app.shows("terminal-badge", cx));
    app.keys("y", cx);
    cx.update(|cx| {
        assert_eq!(terminals.paste(&target, "lost", cx), Err(TerminalError::GivenBack));
        assert_eq!(terminals.paste(&target, "second", cx), Ok(()));
    });
    gate.release(1);
    app.wait_for_got(&folder, "xsecond", cx);
}

// Breaks: an agent that tries again for ever, leaving a tab per try; the user refused too.
#[gpui_kit::test]
fn an_agent_may_leave_sixteen_terminals_that_did_not_start(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_with(cx, Some(&folder), "/no/such/shell", None);
    for _ in 0..16 {
        app.agent_opens(&folder, "true", cx).unwrap();
        app.wait_for_shells(cx);
    }
    assert_eq!(app.tabs(cx).len(), 17, "the user's first and sixteen of the agent");
    let refused = app.agent_opens(&folder, "true", cx).map(|_| ()).unwrap_err();
    let words = "16 terminals asked for by agents did not start. Close them first.";
    assert_eq!(refused, TerminalError::Refused(words.into()));
    assert_eq!(app.tabs(cx).len(), 17);
    app.click("new-terminal", cx);
    assert_eq!(app.tabs(cx).len(), 18, "the user is never refused");
    app.close_tab("shell 2", cx);
    app.agent_opens(&folder, "true", cx).unwrap();
}

// Breaks: an agent's old right reaching the user's new shell, through the tab it opened.
#[gpui_kit::test]
fn restart_ends_an_agents_right_at_the_press(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let shell = silent_shell(&folder);
    let gate = Gate::install(cx);
    gate.release(2);
    let app = open_with(cx, Some(&folder), "/bin/sh", None);
    app.wait_for_shell_view(cx);
    let (target, _receipt, _issuer) = app.agent_opens(&folder, "true", cx).unwrap();
    app.wait_for_shells(cx);
    app.select_tab("sh 2", cx);
    app.wait_until("the agent's shell", cx, |this, cx| cx.update(|cx| this.shell(cx).is_some()));
    app.frame(cx);
    assert!(app.shows("terminal-badge", cx), "precondition: the user has taken it");
    app.change_shell(&shell, cx);
    app.restart(cx);
    app.frame(cx);
    assert!(!app.shows("terminal-badge", cx), "it is the user's own now");
    app.assert_gone(&target, cx);
    let terminals = app.ports(cx).terminals;
    cx.update(|cx| assert_eq!(terminals.close(&target, cx), Err(TerminalError::Gone)));
    let rows = app.listed(cx);
    assert_eq!((rows[1].opened_by.as_deref(), rows[1].user_has_it), (None, false));
    assert_ne!(rows[1].target, target);
    gate.release(1);
    app.wait_for_got(&folder, "", cx);
    app.wait_until("the new shell", cx, |this, cx| this.terminal_text(cx).contains("READY"));
    app.keys("x", cx);
    app.wait_for_got(&folder, "x", cx);
}

// Breaks: `close` of a waiting terminal that leaves the tab or its shell.
#[gpui_kit::test]
fn an_agent_closes_a_terminal_that_still_waits(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let shell = silent_shell(&folder);
    let (gate, app) = held(cx, &shell, &folder);
    app.wait_until("the start under way", cx, |_, _| gate.begun() == 1);
    let target = app.listed(cx).remove(0).target;
    let terminals = app.ports(cx).terminals;
    cx.update(|cx| terminals.close(&target, cx).unwrap());
    cx.run_until_parked();
    app.frame(cx);
    assert!(app.tabs(cx).is_empty());
    app.click("new-terminal-empty", cx);
    gate.release(2);
    app.wait_for_shell_view(cx);
    app.keys("n", cx);
    app.wait_for_got(&folder, "n", cx);
    close_the_last_and_expect_no_shell(&app, &folder, cx);
}
