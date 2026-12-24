//! A terminal whose shell did not start: one notice for one reason, Try Again, and when it goes.

use contract::{TerminalInput, TerminalOpening, dispatch_pair};

use super::starting::{Gate, silent_shell};
use super::*;
use crate::components::agent_tools::terminals::rename_tab;

pub(super) const AGAIN: &str = "Install or repair it, then try again. Or fix the SHELL variable (when it is not set, /bin/sh is \
                     used), then open simple-ide again.";
const GONE: &str = "Close its tab and open a terminal in another folder.";
#[cfg(unix)]
const CLOSED: &str = "Check that its disk or network share is connected and that you may open it, then try again.";
const MISSING: &str = "/no/such/fish";

fn no_such_file(shell: &str) -> String {
    format!("Cannot start the shell {shell}: no such file.")
}

fn gone(folder: &Path) -> String {
    format!("Cannot start a terminal in {}: the folder no longer exists.", folder.display())
}

type Toast = (String, String, Vec<String>);

fn with_button(title: &str) -> Toast {
    (title.into(), AGAIN.into(), vec!["Try Again".into()])
}

impl Fixture {
    pub(crate) fn toasts(&self, cx: &mut TestAppContext) -> Vec<Toast> {
        let shown = self.shown_notices(cx);
        shown.into_iter().zip(self.drawn(cx)).map(|(n, d)| (d.title.text, d.detail.text, n.actions)).collect()
    }

    fn toast_id(&self, title: &str, cx: &mut TestAppContext) -> u64 {
        self.shown_notices(cx).into_iter().find(|notice| notice.title == title).expect(title).id
    }

    pub(crate) fn try_again(&self, title: &str, cx: &mut TestAppContext) {
        let id = self.toast_id(title, cx);
        self.frame(cx);
        self.click(gpui_kit::SharedString::from(format!("toast-action-{id}-Try Again")), cx);
        self.frame(cx);
    }

    fn has_shell(&self, tab: &str, cx: &mut TestAppContext) -> bool {
        self.select_tab(tab, cx);
        cx.update(|cx| self.shell(cx).is_some())
    }
}

fn executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::write(path, "#!/bin/sh\nexec /bin/sh\n").unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

// Breaks: a notice per tab; a button that seems dead, restarts a working terminal or starts one of the failed ones; a
// tab brought to the front or the focus lost to the toast; keys typed into the dead tab reaching the new shell; a
// reason that cannot be had back.
#[gpui_kit::test]
fn one_notice_speaks_for_the_tabs_of_one_reason_and_try_again_starts_them(cx: &mut TestAppContext) {
    let ((_guard, folder), (_shell_guard, shells)) = (dir(), dir());
    let shell = shells.join("fish");
    executable(&shell);
    let title = no_such_file(shell.to_str().unwrap());
    let app = open_with(cx, Some(&folder), shell.to_str().unwrap(), None);
    app.run("echo first", cx);
    app.wait_for_line("first", cx);
    std::fs::remove_file(&shell).unwrap();
    app.click("new-terminal", cx);
    app.click("new-terminal", cx);
    assert_eq!(app.toasts(cx), [with_button(&title)]);

    let closed = app.toast_id(&title, cx);
    app.frame(cx);
    app.click(("toast-close", closed as usize), cx);
    assert!(app.toasts(cx).is_empty());
    assert!(app.not_started(cx).is_some(), "the lines stay");
    app.frame(cx);
    app.click("restart-terminal", cx);
    assert_eq!(app.restart_confirm(cx), None);
    assert_eq!(app.toasts(cx), [with_button(&title)]);

    let pressed = app.toast_id(&title, cx);
    app.try_again(&title, cx);
    assert_eq!(app.toasts(cx), [with_button(&title)]);
    assert_ne!(app.toast_id(&title, cx), pressed, "it went and came back");
    app.keys("o l d enter", cx);

    executable(&shell);
    app.select_tab("fish 1", cx);
    app.try_again(&title, cx);
    app.wait_for_shells(cx);
    assert!(app.toasts(cx).is_empty());
    assert_eq!(app.active_tab(cx).as_deref(), Some("fish 1"));
    assert!(app.terminal_focused(cx));
    assert!(app.terminal_text(cx).contains("first"), "a working terminal is left alone");
    assert!(app.has_shell("fish 2", cx));
    assert!(app.has_shell("fish 3", cx));
    app.run("echo new", cx);
    app.wait_for_line("new", cx);
    assert!(!app.terminal_text(cx).contains("old"));
}

// Breaks: a button for a tab that is gone, or a notice that goes while a tab still needs it.
#[gpui_kit::test]
fn the_notice_goes_with_the_last_of_its_tabs(cx: &mut TestAppContext) {
    let title = no_such_file(MISSING);

    let (_guard, folder) = dir();
    let app = open_with(cx, Some(&folder), MISSING, None);
    app.click("new-terminal", cx);
    app.close_tab("fish 1", cx);
    assert_eq!(app.toasts(cx), [with_button(&title)]);
    app.close_tab("fish 2", cx);
    assert!(app.toasts(cx).is_empty(), "closed");

    app.click("new-terminal-empty", cx);
    app.change_shell("/bin/sh", cx);
    app.frame(cx);
    app.click("restart-terminal", cx);
    app.wait_for_shell_view(cx);
    assert!(app.toasts(cx).is_empty(), "restarted from the strip");

    let ((_guard, folder), (_other_guard, other)) = (dir(), dir());
    let app = open_with(cx, Some(&folder), MISSING, None);
    std::fs::remove_dir(&folder).unwrap();
    app.wait_for_files("gone", cx, |app, cx| app.is_gone(cx));
    assert_eq!(app.toasts(cx), [with_button(&title)]);
    app.change_shell("/bin/sh", cx);
    app.click("open-folder-gone", cx);
    app.choose(&other, cx);
    app.wait_for_shells(cx);
    app.frame(cx);
    assert!(app.toasts(cx).is_empty(), "gone with its folder");
}

// Breaks: tabs started that nobody asked for; a tab that fails for another reason stays with its old notice.
#[gpui_kit::test]
fn each_reason_has_its_own_notice_and_button(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (one, two, three) = (no_such_file("/no/a/fish"), no_such_file("/no/b/fish"), no_such_file("/no/c/fish"));
    let app = open_with(cx, Some(&folder), "/no/a/fish", None);
    app.change_shell("/no/b/fish", cx);
    app.click("new-terminal", cx);
    assert_eq!(app.toasts(cx), [with_button(&one), with_button(&two)]);

    app.change_shell("/bin/sh", cx);
    app.try_again(&one, cx);
    app.wait_for_shells(cx);
    assert_eq!(app.toasts(cx), [with_button(&two)]);
    assert!(app.has_shell("fish 1", cx));
    assert!(!app.has_shell("fish 2", cx));

    app.change_shell("/no/c/fish", cx);
    app.frame(cx);
    app.click("restart-terminal", cx);
    assert_eq!(app.toasts(cx), [with_button(&three)]);
}

// Breaks: a system that starts no shell, where Terminal is off, blamed on the SHELL variable.
#[gpui_kit::test]
fn a_system_that_starts_no_shell_blames_no_shell(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    cx.update(|cx| terminal_component::test_support::use_shell_path(cx, ::terminal::ShellPath::None));
    let app = open(cx, Some(&folder));
    assert!(app.not_started(cx).is_some());
    let title = "Cannot start a terminal: it did not start.";
    assert_eq!(app.toasts(cx), [(title.into(), "Try again in a moment.".into(), vec!["Try Again".into()])]);
}

// Breaks: a folder that is gone blamed on the SHELL variable, with a button that can never help.
#[gpui_kit::test]
fn try_again_in_a_folder_that_is_gone_names_the_folder(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    let folder = root.join("project");
    std::fs::create_dir(&folder).unwrap();
    let app = open_with(cx, Some(&folder), MISSING, None);
    std::fs::remove_dir(&folder).unwrap();
    app.change_shell("/bin/sh", cx);
    app.try_again(&no_such_file(MISSING), cx);
    app.wait_for_shells(cx);
    assert_eq!(app.toasts(cx), [(gone(&folder), GONE.into(), Vec::new())]);
    assert!(app.not_started(cx).is_some());
}

// Breaks (bug): a folder that is there and cannot be entered told as one that is gone, or as a broken shell; the shell
// started in another folder, where a command meant for this one runs.
#[cfg(unix)]
#[gpui_kit::test]
fn a_folder_that_cannot_be_entered_is_named_with_the_reason(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    for locked in [true, false] {
        let (_guard, root) = dir();
        let folder = root.join("project");
        std::fs::create_dir(&folder).unwrap();
        let gate = Gate::install(cx);
        gate.release(1);
        let app = open(cx, Some(&folder));
        app.wait_for_shell_view(cx);
        app.click("new-terminal", cx);
        app.wait_until("the held start", cx, |_, _| gate.begun() == 2);
        if locked {
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o000)).unwrap();
            if folder.join(".").metadata().is_ok() {
                eprintln!("SKIPPED: the user ignores file modes (root): no locked folder");
                gate.release(1);
                continue;
            }
        } else {
            std::fs::remove_dir(&folder).unwrap();
            // A link to itself: looking at it fails, and not with "not found".
            std::os::unix::fs::symlink(&folder, &folder).unwrap();
        }
        gate.release(1);
        app.wait_until("the failure", cx, |app, cx| app.not_started(cx).is_some());
        let toasts = app.toasts(cx);
        if locked {
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let reason = if locked { "permission denied".into() } else { loop_reason(&folder) };
        let title = format!("Cannot start a terminal in {}: {reason}.", folder.display());
        assert_eq!(toasts, [(title, CLOSED.into(), vec!["Try Again".into()])]);
    }
}

#[cfg(unix)]
fn loop_reason(link: &Path) -> String {
    link.metadata().unwrap_err().kind().to_string().to_lowercase()
}

// Breaks (bug): a row of a narrow panel that touches its edge.
#[gpui_kit::test]
fn the_lines_of_a_tab_without_a_shell_keep_20_px_from_the_edges_of_a_narrow_panel(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_sized(cx, size(px(600.), px(400.)), Some(&folder), MISSING, None);
    rename_tab("fish 1", "a name long enough to fill the row of a narrow panel", &app, cx);
    let panel = app.panel_numbers(cx)[0];
    assert_eq!(app.panel_rect(panel, cx).2, 320.);
    let area = app.rect("terminal-not-started", cx);
    for line in ["terminal-not-started-state", "terminal-not-started-ways"] {
        let row = app.rect(line, cx);
        assert!(row.0 >= area.0 + 20. && row.0 + row.2 <= area.0 + area.2 - 20., "{line}: {row:?} in {area:?}");
    }
}

// Breaks: the folder looked at before the turn of the request; what was typed while the tab waited sent to a
// neighbour or written into the notice.
#[gpui_kit::test]
fn a_folder_gone_before_the_turn_of_its_terminal_is_named(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    let folder = root.join("project");
    std::fs::create_dir(&folder).unwrap();
    let gate = Gate::install(cx);
    gate.release(1);
    let app = open(cx, Some(&folder));
    app.wait_for_shell_view(cx);
    app.click("new-terminal", cx);
    app.wait_until("the held start", cx, |_, _| gate.begun() == 2);
    app.keys("s e c r e t", cx);
    std::fs::remove_dir(&folder).unwrap();
    gate.release(1);
    app.wait_until("the failure", cx, |app, cx| app.not_started(cx).is_some());
    assert_eq!(app.toasts(cx), [(gone(&folder), GONE.into(), Vec::new())]);
    app.keys("enter", cx);
    app.select_tab("sh 1", cx);
    app.run("echo mine", cx);
    app.wait_for_line("mine", cx);
    assert!(!app.terminal_text(cx).contains("secret"));
}

// Breaks: an agent's command typed after Try Again, or its right to the tab coming back with the new shell.
#[gpui_kit::test]
fn try_again_gives_an_agents_tab_to_the_user(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let shell = silent_shell(&folder);
    let app = open(cx, Some(&folder));
    app.change_shell(MISSING, cx);
    let terminals = app.ports(cx).terminals;
    let (_issuer, permit) = dispatch_pair();
    let input = TerminalInput::Typed("never".into());
    let opening = TerminalOpening { folder: folder.clone(), input, by: Some("codex".into()) };
    let (target, _receipt) = cx.update(|cx| terminals.open(opening, permit, cx)).unwrap();
    app.wait_for_shells(cx);
    app.frame(cx);

    app.change_shell(&shell, cx);
    app.try_again(&no_such_file(MISSING), cx);
    app.wait_for_shells(cx);
    let terminals = app.ports(cx).terminals;
    let rows = cx.update(|cx| terminals.list(cx).unwrap());
    assert_eq!((rows.len(), rows[1].opened_by.as_deref()), (2, None));
    let panel = app.panels(cx)[0].id;
    assert!(app.strip(panel, cx).tabs.iter().all(|tab| tab.tooltip.1.is_none()), "no mark");
    cx.update(|cx| assert_eq!(terminals.paste(&target, "old", cx), Err(contract::TerminalError::Gone)));
    app.select_tab("fish 1", cx);
    app.wait_for_got(&folder, "", cx);
    app.wait_until("the new shell", cx, |app, cx| app.terminal_text(cx).contains("READY"));
    app.keys("x", cx);
    app.wait_for_got(&folder, "x", cx);
}
