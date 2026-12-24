//! The failures of installing and restarting an update: the toast, what the installed
//! program is afterwards, the pill and the shells. Linux only, like the popover tests they build on.
#![cfg(target_os = "linux")]

use super::update_pill::{
    RUNNING_PROGRAM, install_running_program, install_version, installed, running, running_with_limit,
};
use super::update_popover::{publish_fake, says, shell_pid, write_script};
use super::*;
use update::Install;

const OLD_BYTES: &[u8] = RUNNING_PROGRAM;
const LIMIT: Duration = Duration::from_secs(15);
/// The step limit of the timeout tests: the texts still say 10 s, the wait is a tenth of it.
const SHORT_STEP: Duration = Duration::from_secs(1);
/// Longer than the short step, far under the real ten seconds: a window that kept the 10 s would miss it.
const SHORT_WAIT: Duration = Duration::from_secs(5);

/// A window of 0.3.0 whose installed manifest says 0.3.0 and a build 0.3.1 waiting, the shell's pid noted.
fn waiting(
    cx: &mut TestAppContext,
    on_version: &str,
    otherwise: &str,
) -> (tempfile::TempDir, Install, tempfile::TempDir, Fixture, u32) {
    waiting_with_limit(cx, on_version, otherwise, Duration::from_secs(10))
}

fn waiting_with_limit(
    cx: &mut TestAppContext,
    on_version: &str,
    otherwise: &str,
    step_limit: Duration,
) -> (tempfile::TempDir, Install, tempfile::TempDir, Fixture, u32) {
    let (d, install) = installed();
    install_running_program(&install);
    publish_fake(&install, "0.3.1", on_version, otherwise);
    let (f, app) = running_with_limit(cx, &install, step_limit);
    app.wait_for_pill("Update to 0.3.1", cx);
    let pid = shell_pid(&app, cx);
    (d, install, f, app, pid)
}

/// Install Update from the popover, with Enter on the focused button.
fn install_update(app: &Fixture, cx: &mut TestAppContext) {
    app.open_popover(cx);
    app.press_enter(cx);
    app.frame(cx);
}

/// The window is back to normal after a failure: no popover, the shell alive.
fn assert_untouched(app: &Fixture, pid: u32, cx: &mut TestAppContext) {
    assert_eq!(app.popover(cx), None, "the popover is closed after a failure");
    assert!(!process_gone(pid), "the shell goes on");
}

#[gpui_kit::test]
fn a_manifest_that_cannot_be_kept_fails_the_install_and_leaves_the_program_as_it_was(cx: &mut TestAppContext) {
    let (_d, install, _f, app, pid) = waiting(cx, &says("0.3.1"), "exit 0");
    let blocker = install.dir().join("manifest.previous");
    std::fs::create_dir(&blocker).unwrap();
    std::fs::write(blocker.join("x"), b"x").unwrap();
    install_update(&app, cx);
    let notices = app.wait_for_notice(LIMIT, cx);
    assert_eq!(notices, ["Cannot install 0.3.1: is a directory."]);
    assert_eq!(std::fs::read(install.binary()).unwrap(), OLD_BYTES);
    app.wait_for_pill("Update to 0.3.1", cx);
    assert_untouched(&app, pid, cx);
}

#[gpui_kit::test]
fn a_build_that_does_not_start_fails_the_install_and_leaves_the_program_as_it_was(cx: &mut TestAppContext) {
    let (_d, install, _f, app, pid) = waiting(cx, "exit 1", "exit 0");
    install_update(&app, cx);
    let notices = app.wait_for_notice(LIMIT, cx);
    assert_eq!(notices, ["Cannot install 0.3.1: the new build does not start (--version ended with exit status: 1)."]);
    assert_eq!(std::fs::read(install.binary()).unwrap(), OLD_BYTES);
    assert_eq!(app.pill(cx).as_deref(), Some("Update to 0.3.1"));
    assert_untouched(&app, pid, cx);
}

#[gpui_kit::test]
fn a_build_that_does_not_answer_in_ten_seconds_fails_the_install_with_the_timeout_text(cx: &mut TestAppContext) {
    let (_d, install, _f, app, pid) = waiting_with_limit(cx, "exec sleep 30", "exit 0", SHORT_STEP);
    install_update(&app, cx);
    assert_eq!(app.pill(cx).as_deref(), Some("Installing…"));
    let notices = app.wait_for_notice(SHORT_WAIT, cx);
    assert_eq!(notices, ["Cannot install 0.3.1: no answer after 10 s."]);
    assert_eq!(std::fs::read(install.binary()).unwrap(), OLD_BYTES);
    assert_eq!(app.pill(cx).as_deref(), Some("Update to 0.3.1"));
    assert_untouched(&app, pid, cx);
}

/// Install through the popover, then Restart from the Restart to Update popover.
fn install_and_restart(app: &Fixture, cx: &mut TestAppContext) {
    install_update(app, cx);
    app.wait_within(Duration::from_secs(5), "Restart to Update", cx, |this, cx| {
        this.pill(cx).as_deref() == Some("Restart to Update")
    });
    app.open_popover_when_answered(cx);
    app.click("update-restart", cx);
}

#[gpui_kit::test]
fn a_new_build_that_exits_is_replaced_by_the_kept_previous_one_and_the_pill_offers_the_update_again(
    cx: &mut TestAppContext,
) {
    let (_d, install, _f, app, pid) = waiting(cx, &says("0.3.1"), "exit 1");
    install_and_restart(&app, cx);
    let notices = app.wait_for_notice(LIMIT, cx);
    assert_eq!(notices, ["Cannot start simple-ide 0.3.1: the new window ended (exit status: 1)."]);
    assert_eq!(std::fs::read(install.binary()).unwrap(), OLD_BYTES, "0.3.0 was put back, byte for byte");
    app.wait_for_pill("Update to 0.3.1", cx);
    assert_untouched(&app, pid, cx);
}

#[gpui_kit::test]
fn when_the_previous_build_cannot_be_put_back_the_window_shows_no_pill(cx: &mut TestAppContext) {
    let (_d, install, _f, app, pid) = waiting(cx, &says("0.3.1"), "exit 1");
    install_update(&app, cx);
    app.wait_for_pill("Restart to Update", cx);
    std::fs::remove_file(install.previous()).unwrap();
    let new_build = std::fs::read(install.binary()).unwrap();
    app.open_popover_when_answered(cx);
    app.click("update-restart", cx);
    let notices = app.wait_for_notice(LIMIT, cx);
    assert_eq!(notices.len(), 1);
    assert!(notices[0].starts_with("Cannot put simple-ide 0.3.0 back after 0.3.1 did not start: "), "{notices:?}");
    app.wait_for_files("no pill", cx, |this, cx| this.pill(cx).is_none());
    app.quiet(Duration::from_millis(600), cx);
    assert_eq!(app.pill(cx), None, "both actions would fail again");
    assert_eq!(std::fs::read(install.binary()).unwrap(), new_build, "the installed program stays the new build");
    assert_untouched(&app, pid, cx);
}

#[gpui_kit::test]
fn a_program_that_cannot_be_started_is_reported_and_nothing_is_put_back(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    install_version(&install, "0.3.1"); // by the installer; the program is not executable
    let (_f, app) = running(cx, &install);
    app.wait_for_pill("Restart to Update", cx);
    let pid = shell_pid(&app, cx);
    app.open_popover_when_answered(cx);
    app.click("update-restart", cx);
    let notices = app.wait_for_notice(LIMIT, cx);
    assert_eq!(notices, ["Cannot restart simple-ide: permission denied (os error 13)."]);
    assert_eq!(std::fs::read(install.binary()).unwrap(), b"the running program");
    app.quiet(Duration::from_millis(300), cx);
    assert_eq!(app.pill(cx).as_deref(), Some("Restart to Update"));
    assert_untouched(&app, pid, cx);
}

#[gpui_kit::test]
fn a_new_window_that_does_not_answer_in_ten_seconds_gives_no_answer_after_10_s_and_never_the_install_text(
    cx: &mut TestAppContext,
) {
    let (_d, install) = installed();
    install_version(&install, "0.3.1");
    write_script(&install.binary(), "echo $$ > \"$(dirname \"$0\")/fakepid\"\nexec sleep 30");
    let (_f, app) = running_with_limit(cx, &install, SHORT_STEP);
    app.wait_for_pill("Restart to Update", cx);
    let pid = shell_pid(&app, cx);
    app.open_popover_when_answered(cx);
    app.click("update-restart", cx);
    assert_eq!(app.pill(cx).as_deref(), Some("Restarting…"));
    let notices = app.wait_for_notice(SHORT_WAIT, cx);
    assert_eq!(notices, ["Cannot restart simple-ide: no answer after 10 s."]);
    app.quiet(Duration::from_millis(300), cx);
    assert_eq!(app.pill(cx).as_deref(), Some("Restart to Update"));
    assert_untouched(&app, pid, cx);
}
