//! A process started by Restart: it opens at the restart file's size and removes the file after its
//! first frame. And the old window's side of a restart whose parts keep something.

use super::update_pill::{install_version, installed, setup};
use super::update_popover::{kill, write_script};
use super::*;
use crate::frame::hand_over::{TSTATE, part_gives, part_is_taken, part_saves};
use gpui_kit::WindowBounds;
use ::frame::test_support::start_bounds;
use update::RestartRequest;

fn bounds_for(request: Option<RestartRequest>, cx: &mut TestAppContext) -> WindowBounds {
    cx.update(|cx| start_bounds(request.as_ref(), cx))
}

#[gpui_kit::test]
fn a_restart_request_gives_the_window_its_size_and_its_maximised_state(cx: &mut TestAppContext) {
    let size_of = |bounds: &WindowBounds| match bounds {
        WindowBounds::Windowed(b) | WindowBounds::Maximized(b) => (f32::from(b.size.width), f32::from(b.size.height)),
        WindowBounds::Fullscreen(b) => (f32::from(b.size.width), f32::from(b.size.height)),
    };
    let normal = bounds_for(Some(RestartRequest { size: Some((1000., 700.)), maximized: false, record: None }), cx);
    assert!(matches!(normal, WindowBounds::Windowed(_)), "{normal:?}");
    assert_eq!(size_of(&normal), (1000., 700.));
    let maximised = bounds_for(Some(RestartRequest { size: Some((900., 600.)), maximized: true, record: None }), cx);
    assert!(matches!(maximised, WindowBounds::Maximized(_)), "{maximised:?}");
    assert_eq!(size_of(&maximised), (900., 600.), "the size it returns to");
}

#[gpui_kit::test]
fn without_a_restart_request_or_a_size_the_window_opens_at_the_usual_size(cx: &mut TestAppContext) {
    for request in [None, Some(RestartRequest { size: None, maximized: false, record: None })] {
        let bounds = bounds_for(request, cx);
        let WindowBounds::Windowed(b) = bounds else { panic!("{bounds:?}") };
        assert_eq!((f32::from(b.size.width), f32::from(b.size.height)), (1280., 800.));
    }
}

#[gpui_kit::test]
fn the_restart_file_is_removed_after_the_first_frame(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let file = folder.join("restart-file");
    RestartRequest { size: Some((800., 600.)), maximized: false, record: None }.write(&file).unwrap();
    let mut updates = no_updates();
    updates.restart_file = Some(file.clone());
    let app = open_updating(cx, size(px(800.), px(600.)), Some(&folder), "/bin/sh", None, updates);
    app.wait_until("the restart file to be removed", cx, |_, _| !file.exists());
}

const KEEPING: &[contract::Component] = &[
    file_tree_component::COMPONENT,
    terminal_component::COMPONENT,
    terminal_host_component::COMPONENT,
    updates_component::COMPONENT,
    TSTATE,
];

/// A window of 0.3.0 with the test part, an installed 0.3.1 that takes its restart file and then runs `then`, and
/// Restart pressed.
#[cfg(unix)]
fn restart_keeping(
    state: &Path,
    then: &str,
    cx: &mut TestAppContext,
) -> (tempfile::TempDir, tempfile::TempDir, PathBuf, Fixture) {
    let (install_guard, install) = installed();
    let takes = "cp \"$2\" \"$(dirname \"$0\")/restart-copy\"\nrm \"$2\"";
    write_script(&install.binary(), &format!("{takes}\n{then}"));
    install_version(&install, "0.3.1");
    let (guard, folder) = dir();
    let variables = [("XDG_STATE_HOME", state.as_os_str())];
    let updates = setup(&install, install.binary());
    let window = size(px(1280.), px(800.));
    let app = open_updating_of(cx, window, KEEPING, &variables, Some(&folder), "/bin/sh", None, updates);
    app.assert_shell_in_the_helper(cx);
    part_saves("one", Vec::new());
    app.wait_for_pill("Restart to Update", cx);
    app.open_popover_when_answered(cx);
    app.click("update-restart", cx);
    (install_guard, guard, install.dir().join("restart-copy"), app)
}

// Breaks (bug): the launch is not told which record to read, so the new window takes nothing.
#[cfg(unix)]
#[gpui_kit::test]
fn the_restart_file_names_the_record(cx: &mut TestAppContext) {
    let state = tempfile::tempdir().unwrap();
    part_is_taken();
    let (_install, _folder, copy, app) = restart_keeping(state.path(), "", cx);
    let started = Instant::now();
    while cx.update_window(app.window.into(), |_, _, _| ()).is_ok() {
        assert!(started.elapsed() < Duration::from_secs(15), "the window never closed");
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    let pid = std::process::id();
    let name = format!("{pid}-{}", workbench::record::process_start(pid).unwrap());
    let request = RestartRequest::read(&copy).expect("the restart file the new window got");
    assert_eq!(request.record, Some(name));
}

// Breaks (bug): the new program is started with no standard input, so what the old window gave is let go.
#[cfg(unix)]
#[gpui_kit::test]
fn the_new_program_reads_the_offered_input_on_its_standard_input(cx: &mut TestAppContext) {
    let state = tempfile::tempdir().unwrap();
    let input = state.path().join("input");
    std::fs::write(&input, "given to the new program\n").unwrap();
    part_gives(Ok(input));
    let (install, _folder, _copy, app) = restart_keeping(state.path(), "cat > \"$(dirname \"$0\")/stdin\"", cx);
    let read = install.path().join("stdin");
    app.wait_until("the new program to read its input", cx, |_, _| {
        std::fs::read_to_string(&read).is_ok_and(|text| text == "given to the new program\n")
    });
}

#[cfg(unix)]
const NOT_TAKEN: &str = "The new window did not take this window's terminals.";

/// Past the wait for the take: the hand-over has ended and the old window has said what it says.
#[cfg(unix)]
fn wait_until_stayed(app: &Fixture, cx: &mut TestAppContext) {
    app.wait_within(Duration::from_secs(20), "the notice of a window that stayed", cx, |app, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        !app.notices(cx).is_empty()
    });
    app.wait_for_pill("Restart to Update", cx);
}

/// A new window that lives on after its commit, having run `first`: the old window's notice has `second_line`, its
/// Close Window closes the window, and the process is reaped once it ends.
#[cfg(unix)]
fn stays_beside_a_living_new_window(state: &Path, first: &str, second_line: &str, cx: &mut TestAppContext) {
    let then = format!("{first}echo $$ > \"$(dirname \"$0\")/pid\"\nexec sleep 30");
    let (install, _folder, _copy, app) = restart_keeping(state, &then, cx);
    wait_until_stayed(&app, cx);
    let shown = app.shown_notices(cx);
    assert_eq!(shown.iter().map(|notice| notice.title.as_str()).collect::<Vec<_>>(), [NOT_TAKEN]);
    assert_eq!(shown[0].actions, ["Close Window"]);
    assert_eq!(shown[0].tone, contract::Tone::Info);
    assert_eq!(cx.update(|cx| app.app.read(cx).notice_details()), [second_line]);
    assert_eq!(app.popover(cx), None);
    app.frame(cx);
    assert!(app.terminal_focused(cx), "the notice takes no focus");
    let pid_file = install.path().join("pid");
    app.wait_until("the new window's pid", cx, |_, _| {
        std::fs::read_to_string(&pid_file).is_ok_and(|text| text.ends_with('\n'))
    });
    let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    app.click(gpui_kit::SharedString::from(format!("toast-action-{}-Close Window", shown[0].id)), cx);
    app.wait_closed(cx);
    kill(pid);
    // A zombie keeps its entry until its parent has waited for it.
    let started = Instant::now();
    while process_state(pid).is_some() {
        assert!(started.elapsed() < Duration::from_secs(5), "the ended new window {pid} was never reaped");
        std::thread::sleep(Duration::from_millis(10));
    }
}

// Breaks (bug): nothing said after `Stayed`, or a promise of a take by a window that never got the state.
#[cfg(unix)]
#[gpui_kit::test]
fn a_window_that_stayed_says_that_its_programs_keep_running_here(cx: &mut TestAppContext) {
    let state = tempfile::tempdir().unwrap();
    stays_beside_a_living_new_window(state.path(), "", "Their programs keep running here.", cx);
}

// Breaks (bug): the user is not told that this window will close by itself.
#[cfg(unix)]
#[gpui_kit::test]
fn a_window_whose_record_was_read_says_it_closes_once_the_terminals_are_taken(cx: &mut TestAppContext) {
    let state = tempfile::tempdir().unwrap();
    let reads = format!("rm {}/simple-ide/windows/*\n", state.path().display());
    let second_line =
        "Their programs keep running here. When the new window takes them, this window closes by itself.";
    stays_beside_a_living_new_window(state.path(), &reads, second_line, cx);
}

// Breaks (bug): nothing said about a new build that crashed, or a promise of a take by a window that is gone.
#[cfg(unix)]
#[gpui_kit::test]
fn a_new_window_that_ended_after_its_commit_is_reported_and_the_restart_offered_again(cx: &mut TestAppContext) {
    let state = tempfile::tempdir().unwrap();
    let (_install, _folder, _copy, app) = restart_keeping(state.path(), "exit 3", cx);
    wait_until_stayed(&app, cx);
    let shown = app.shown_notices(cx);
    let titles: Vec<_> = shown.iter().map(|notice| notice.title.as_str()).collect();
    assert_eq!(titles, ["Cannot restart simple-ide: the new window ended (exit status: 3)."]);
    assert_eq!(shown[0].actions, [""; 0]);
    assert_eq!(
        cx.update(|cx| app.app.read(cx).notice_details()),
        ["This window keeps running 0.3.0 with its terminals."]
    );
    app.open_popover_when_answered(cx);
}

// Breaks (bug): a restart that cannot begin is silent, launches all the same, or leaves the pill busy.
#[cfg(unix)]
#[gpui_kit::test]
fn a_hand_over_that_cannot_begin_is_reported_and_nothing_is_launched(cx: &mut TestAppContext) {
    let state = tempfile::tempdir().unwrap();
    std::fs::create_dir(state.path().join("simple-ide")).unwrap();
    std::fs::write(state.path().join("simple-ide/windows"), "in the way").unwrap();
    let (_install, _folder, copy, app) = restart_keeping(state.path(), "", cx);
    let notices = app.wait_for_notice(Duration::from_secs(15), cx);
    assert_eq!(notices.len(), 1);
    assert!(notices[0].starts_with("Cannot restart simple-ide: ") && notices[0].contains("os error"), "{notices:?}");
    app.wait_for_pill("Restart to Update", cx);
    app.quiet(Duration::from_millis(300), cx);
    assert!(!copy.exists(), "nothing was launched");
}
