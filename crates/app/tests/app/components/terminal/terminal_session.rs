//! The terminal: keys, copy and paste, scrolling, the key to paint probe, the window close ending every shell, the selection drag.

use super::*;

#[gpui_kit::test]
fn the_terminal_runs_in_the_opened_folder_and_takes_typed_keys(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.run("pwd", cx);
    app.wait_for_text(folder.to_str().unwrap(), cx);
    app.run("echo hello", cx);
    app.wait_for_line("hello", cx);
}

#[gpui_kit::test]
fn without_a_folder_there_is_no_terminal(cx: &mut TestAppContext) {
    let app = open(cx, None);
    assert!(!cx.update(|cx| app.app.read(cx).has_terminal(cx)));
}

#[gpui_kit::test]
fn ctrl_c_interrupts_the_running_program_and_tab_reaches_it(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    // The tty echoes typed text even while a program runs: only a line of the program's own output, not the typed
    // one, shows that the interrupt ended `sleep` and the shell took the next command.
    app.run("sleep 100", cx);
    std::thread::sleep(Duration::from_millis(300));
    app.keys("ctrl-c", cx);
    app.run("echo back", cx);
    app.wait_for_line("back", cx);
    // `cat -A` shows a tab that arrived as ^I; the echo alone would show blanks.
    app.run("cat -A", cx);
    app.keys("tab enter", cx);
    app.wait_for_text("^I$", cx);
    app.keys("ctrl-d", cx);
    app.run("echo focus", cx);
    app.wait_for_line("focus", cx);
}

#[gpui_kit::test]
fn ctrl_shift_c_copies_the_selection_and_sends_nothing_to_the_program(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.run("sleep 2", cx);
    app.run("echo hello", cx);
    // The shell is busy with the sleep, but the typed line is echoed: the drag needs it on the grid.
    app.wait_for_text("echo hello", cx);
    cx.write_to_clipboard(ClipboardItem::new_string("untouched".into()));
    // A drag from the top-left of the terminal to beyond its bottom-right selects the whole screen.
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_mouse_down(point(px(290.), px(70.)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(point(px(1270.), px(765.)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(point(px(1270.), px(765.)), MouseButton::Left, Modifiers::default());
    app.keys("ctrl-shift-c", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    assert!(copied.contains("echo hello"), "the selection is on the clipboard: {copied:?}");
    // An interrupt (0x03) would end the `sleep` at once, long before its two seconds.
    let started = Instant::now();
    app.wait_for_line("hello", cx);
    assert!(started.elapsed() > Duration::from_millis(1000), "the sleep was interrupted");
}

// Breaks (bug): with the key Windows has for both, a selection is not copied, a copy interrupts the program, or the
// key never interrupts again after a copy.
#[gpui_kit::test]
fn the_key_that_copies_or_interrupts_does_one_of_them(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    cx.update(|cx| {
        let action = cx.build_action("terminal::CopyOrInterrupt", None).unwrap();
        let context = gpui_kit::KeyBindingContextPredicate::parse("Terminal").unwrap().into();
        let key = gpui_kit::KeyBinding::load("ctrl-c", action, Some(context), false, None, cx).unwrap();
        cx.bind_keys([key]);
    });
    app.run("sleep 100", cx);
    app.wait_for_text("sleep 100", cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_mouse_down(point(px(290.), px(70.)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(point(px(1270.), px(765.)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(point(px(1270.), px(765.)), MouseButton::Left, Modifiers::default());
    app.keys("ctrl-c", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    assert!(copied.contains("sleep 100"), "the selection is on the clipboard: {copied:?}");
    assert!(!app.selection_exists(cx), "the selection went with the copy");
    assert!(!app.terminal_text(cx).contains("^C"), "the copy interrupted");
    app.keys("ctrl-c", cx);
    app.run("echo back", cx);
    app.wait_for_line("back", cx);
}

#[gpui_kit::test]
fn ctrl_shift_v_pastes_the_clipboard_without_running_it(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    cx.write_to_clipboard(ClipboardItem::new_string("echo pasted".into()));
    app.keys("ctrl-shift-v", cx);
    app.wait_for_text("echo pasted", cx);
    assert!(!app.terminal_text(cx).contains("\npasted"), "nothing ran yet");
    app.keys("enter", cx);
    app.wait_until("the pasted command's output", cx, |this, cx| {
        this.terminal_text(cx).lines().any(|line| line.trim() == "pasted")
    });
}

#[gpui_kit::test]
fn shift_page_up_scrolls_back_and_a_key_returns_to_the_bottom(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    run_seq_and_end(&app, cx);
    app.keys("shift-pageup", cx);
    assert!(!app.terminal_text(cx).contains("THEEND"), "scrolled back one page");
    app.keys("x", cx);
    assert!(app.terminal_text(cx).contains("THEEND"), "a key jumps to the bottom");
}

/// Fills the screen (`seq 1 300`), prints THEEND and waits until the screen is final: the line THEEND the command
/// printed (the echoed `echo THEEND` is a different line; the output may follow a prompt: `$ THEEND`) and the next prompt after it. Waiting for the text
/// "THEEND" alone matches the echo and lets the test act on a screen that is still changing.
fn run_seq_and_end(app: &Fixture, cx: &mut TestAppContext) {
    app.run("seq 1 300", cx);
    app.run("echo THEEND", cx);
    app.wait_until("THEEND printed and the next prompt shown", cx, |this, cx| {
        let text = this.terminal_text(cx);
        let mut lines = text.lines().map(str::trim);
        // Typed ahead during `seq`, the command's output follows the prompt on one line: "$ THEEND".
        lines.any(|line| line.trim_start_matches("$ ") == "THEEND") && lines.any(|line| !line.is_empty())
    });
}

/// Sends one scroll event at a point inside the terminal.
fn wheel(window: &mut VisualTestContext, delta: ScrollDelta) {
    window.simulate_event(ScrollEvent { position: point(px(700.), px(400.)), delta, ..Default::default() });
}

#[gpui_kit::test]
fn one_wheel_notch_scrolls_three_lines(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    run_seq_and_end(&app, cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    // The lines below `300` differ with the timing (the typed command is echoed in the middle of the `seq` output, or
    // after it): compare with the screen before the wheel, not with a fixed number.
    let shown = |text: String| text.lines().map(str::trim).filter(|line| !line.is_empty()).map(String::from).collect::<Vec<_>>();
    let before = shown(app.terminal_text(cx));
    // GPUI already counts a notch as 3 lines (X11 button, Wayland discrete step).
    wheel(&mut window, ScrollDelta::Lines(point(0., 3.)));
    let after = shown(app.terminal_text(cx));
    // Three lines up: the last visible line is the one that was three above the last one.
    assert_eq!(after.last(), Some(&before[before.len() - 4]), "one notch is three lines");
}

/// Runs a program on the alternate screen that shows every byte it receives (`cat -v`, raw tty, no echo) and wheels over it:
/// one notch down, then 34 px (two lines) up. `mode` is what the program sets besides the alternate screen.
fn wheel_over_an_alternate_screen_program(mode: &str, cx: &mut TestAppContext) -> String {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("alt"), format!("printf '\\033[?1049h{mode}'\nstty raw -echo\nprintf READY\ncat -v\n"))
        .unwrap();
    let app = open(cx, Some(&folder));
    app.run("sh alt", cx);
    app.wait_for_text("READY", cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    wheel(&mut window, ScrollDelta::Lines(point(0., -3.)));
    for _ in 0..4 {
        wheel(&mut window, ScrollDelta::Pixels(point(px(0.), px(8.5))));
    }
    app.wait_until("the arrows arrive", cx, |this, cx| this.terminal_text(cx).matches("^[").count() >= 5);
    app.terminal_text(cx)
}

#[gpui_kit::test]
fn on_the_alternate_screen_the_wheel_sends_arrow_keys_to_the_program(cx: &mut TestAppContext) {
    let text = wheel_over_an_alternate_screen_program("", cx);
    assert!(text.contains("^[[B^[[B^[[B^[[A^[[A"), "three Down, two Up arrows: {text:?}");
}

#[gpui_kit::test]
fn the_wheel_arrow_keys_follow_the_application_cursor_mode(cx: &mut TestAppContext) {
    let text = wheel_over_an_alternate_screen_program("\\033[?1h", cx);
    assert!(text.contains("^[OB^[OB^[OB^[OA^[OA"), "three Down, two Up arrows, ESC O form: {text:?}");
}

/// Runs a program that turns on the given DECSET modes on the alternate screen and shows every byte it receives.
fn mouse_program(modes: &str, cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, VisualTestContext) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("alt"), format!("printf '\\033[?1049h{modes}'\nstty raw -echo\nprintf READY\ncat -v\n"))
        .unwrap();
    let app = open(cx, Some(&folder));
    app.run("sh alt", cx);
    app.wait_for_text("READY", cx);
    let window = VisualTestContext::from_window(app.window.into(), cx);
    (guard, app, window)
}

/// The SGR reports the program got so far ("0;81;19M": button, column, row, press or release), once the sentinel
/// typed after the events came back through the same pipe.
fn sgr_reports(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    app.keys("z z z z z", cx);
    app.wait_for_text("zzzzz", cx);
    let text = app.terminal_text(cx);
    let events = text.split("zzzzz").next().unwrap_or_default().to_string();
    events.split("^[[<").skip(1).map(|r| r.split_inclusive(['M', 'm']).next().unwrap_or_default().to_string()).collect()
}

fn codes(reports: &[String]) -> Vec<&str> {
    reports.iter().map(|r| r.split(';').next().unwrap_or_default()).collect()
}

const AT: (f32, f32) = (700., 400.);

fn click(window: &mut VisualTestContext, button: MouseButton, mods: Modifiers) {
    let at = point(px(AT.0), px(AT.1));
    window.simulate_mouse_down(at, button, mods);
    window.simulate_mouse_up(at, button, mods);
}

#[gpui_kit::test]
fn a_program_with_mouse_tracking_gets_the_wheel_as_reports_at_the_pointer_not_arrows(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1000h\\033[?1006h", cx);
    wheel(&mut window, ScrollDelta::Lines(point(0., -3.)));
    // A notch is three lines: xterm and VTE send one report per notch; a touchpad sends one per three carried lines.
    for _ in 0..6 {
        wheel(&mut window, ScrollDelta::Pixels(point(px(0.), px(8.5))));
    }
    let reports = sgr_reports(&app, cx);
    assert_eq!(codes(&reports), ["65", "64"], "{reports:?}");
    let cell: Vec<_> = reports[0].split(';').skip(1).collect();
    assert!(reports.iter().all(|r| r.split(';').skip(1).collect::<Vec<_>>() == cell), "one pointer cell: {reports:?}");
    assert!(!app.terminal_text(cx).contains("^[[A"), "no arrow keys");
}

#[gpui_kit::test]
fn the_default_encoding_is_used_when_the_program_chose_none(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1000h", cx);
    wheel(&mut window, ScrollDelta::Lines(point(0., -3.)));
    app.wait_until("the reports", cx, |this, cx| this.terminal_text(cx).matches("^[[Ma").count() == 1);
}

#[gpui_kit::test]
fn shift_wheel_does_not_reach_a_program_with_mouse_tracking(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1000h\\033[?1006h", cx);
    let shift = Modifiers::shift();
    window.simulate_event(ScrollEvent {
        position: point(px(AT.0), px(AT.1)),
        delta: ScrollDelta::Lines(point(0., -3.)),
        modifiers: shift,
        ..Default::default()
    });
    wheel(&mut window, ScrollDelta::Lines(point(0., -3.)));
    assert_eq!(codes(&sgr_reports(&app, cx)), ["65"], "only the plain notch");
}

#[gpui_kit::test]
fn without_alternate_scroll_the_wheel_on_the_alternate_screen_sends_nothing(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1007l", cx);
    wheel(&mut window, ScrollDelta::Lines(point(0., -3.)));
    app.keys("z z z z z", cx);
    app.wait_for_text("zzzzz", cx);
    assert!(!app.terminal_text(cx).contains("^["), "no arrows: {:?}", app.terminal_text(cx));
}

#[gpui_kit::test]
fn a_click_is_reported_as_press_and_release_at_the_same_cell_and_selects_nothing(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1000h\\033[?1006h", cx);
    click(&mut window, MouseButton::Left, Modifiers::default());
    let reports = sgr_reports(&app, cx);
    assert_eq!(codes(&reports), ["0", "0"], "{reports:?}");
    assert!(reports[0].ends_with('M') && reports[1].ends_with('m'), "{reports:?}");
    assert_eq!(reports[0].trim_end_matches('M'), reports[1].trim_end_matches('m'));
}

#[gpui_kit::test]
fn the_middle_and_right_buttons_are_reported_and_modifiers_add_to_the_code(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1000h\\033[?1006h", cx);
    click(&mut window, MouseButton::Middle, Modifiers::default());
    click(&mut window, MouseButton::Right, Modifiers::default());
    click(&mut window, MouseButton::Left, Modifiers::control());
    click(&mut window, MouseButton::Left, Modifiers::alt());
    assert_eq!(codes(&sgr_reports(&app, cx)), ["1", "1", "2", "2", "16", "16", "8", "8"]);
}

#[gpui_kit::test]
fn motion_is_reported_only_as_far_as_the_program_asked(cx: &mut TestAppContext) {
    for (modes, expected) in [
        ("\\033[?1000h", vec!["0", "0"]),
        ("\\033[?1002h", vec!["0", "32", "0"]),
        ("\\033[?1003h", vec!["35", "0", "32", "0"]),
    ] {
        let (_guard, app, mut window) = mouse_program(&format!("{modes}\\033[?1006h"), cx);
        let (a, b) = (point(px(AT.0), px(AT.1)), point(px(AT.0 + 100.), px(AT.1)));
        window.simulate_mouse_move(a, None, Modifiers::default());
        window.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
        window.simulate_mouse_move(b, MouseButton::Left, Modifiers::default());
        window.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
        assert_eq!(codes(&sgr_reports(&app, cx)), expected, "{modes}");
    }
}

#[gpui_kit::test]
fn motion_inside_one_cell_is_reported_once(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1003h\\033[?1006h", cx);
    for dx in [0., 1., 2.] {
        window.simulate_mouse_move(point(px(AT.0 + dx), px(AT.1)), None, Modifiers::default());
    }
    assert_eq!(codes(&sgr_reports(&app, cx)), ["35"]);
}

#[gpui_kit::test]
fn shift_click_and_drag_select_in_our_view_and_report_nothing(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1000h\\033[?1006h", cx);
    let shift = Modifiers::shift();
    window.simulate_mouse_down(point(px(290.), px(70.)), MouseButton::Left, shift);
    window.simulate_mouse_move(point(px(1270.), px(765.)), MouseButton::Left, shift);
    window.simulate_mouse_up(point(px(1270.), px(765.)), MouseButton::Left, shift);
    assert!(app.selection_exists(cx), "Shift keeps the selection");
    assert!(sgr_reports(&app, cx).is_empty());
}

const OUTSIDE: (f32, f32) = (100., 400.);

#[gpui_kit::test]
fn a_release_without_a_reported_press_is_not_reported(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1000h\\033[?1006h", cx);
    let outside = point(px(OUTSIDE.0), px(OUTSIDE.1));
    // A click elsewhere (the tree) is not the program's business.
    window.simulate_mouse_down(outside, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    // A Shift press is our selection: its release is not reported either.
    window.simulate_mouse_down(point(px(AT.0), px(AT.1)), MouseButton::Left, Modifiers::shift());
    window.simulate_mouse_up(point(px(AT.0), px(AT.1)), MouseButton::Left, Modifiers::default());
    assert!(sgr_reports(&app, cx).is_empty());
}

#[gpui_kit::test]
fn a_reported_press_ends_with_one_release_wherever_the_button_comes_up(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1000h\\033[?1006h", cx);
    let outside = point(px(OUTSIDE.0), px(OUTSIDE.1));
    window.simulate_mouse_down(point(px(AT.0), px(AT.1)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    assert_eq!(codes(&sgr_reports(&app, cx)), ["0", "0"]);
}

#[gpui_kit::test]
fn a_release_with_shift_held_is_reported_without_the_shift_bit(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1000h\\033[?1006h", cx);
    let at = point(px(AT.0), px(AT.1));
    window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(at, MouseButton::Left, Modifiers::shift());
    assert_eq!(codes(&sgr_reports(&app, cx)), ["0", "0"], "the press had no Shift");
}

#[gpui_kit::test]
fn a_press_lost_to_another_window_is_not_released_by_a_later_click_elsewhere(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1000h\\033[?1006h", cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    window.simulate_mouse_down(point(px(AT.0), px(AT.1)), MouseButton::Left, Modifiers::default());
    window.deactivate_window();
    let outside = point(px(OUTSIDE.0), px(OUTSIDE.1));
    window.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    assert_eq!(codes(&sgr_reports(&app, cx)), ["0"], "only the press");
}

#[gpui_kit::test]
fn a_drag_that_leaves_the_terminal_keeps_reporting_motion_to_the_program(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1002h\\033[?1006h", cx);
    window.simulate_mouse_down(point(px(AT.0), px(AT.1)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(point(px(OUTSIDE.0), px(OUTSIDE.1)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(point(px(OUTSIDE.0), px(OUTSIDE.1)), MouseButton::Left, Modifiers::default());
    assert_eq!(codes(&sgr_reports(&app, cx)), ["0", "32", "0"]);
}

#[gpui_kit::test]
fn a_click_on_a_scrolled_back_view_reaches_the_program_at_its_screen_and_returns_to_the_bottom(
    cx: &mut TestAppContext,
) {
    let (_guard, folder) = dir();
    std::fs::write(
        folder.join("main"),
        "seq 1 300\nprintf '\\033[?1000h\\033[?1006h'\nstty raw -echo\nprintf BOTTOM\ncat -v\n",
    )
    .unwrap();
    let app = open(cx, Some(&folder));
    app.run("sh main", cx);
    app.wait_for_text("BOTTOM", cx);
    app.keys("shift-pageup", cx);
    assert!(!app.terminal_text(cx).contains("BOTTOM"), "scrolled back");
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    click(&mut window, MouseButton::Left, Modifiers::default());
    assert!(app.terminal_text(cx).contains("BOTTOM"), "the report jumps to the bottom");
}

#[gpui_kit::test]
fn motion_in_the_same_cell_is_reported_again_after_the_program_turned_tracking_off_and_on(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(
        folder.join("toggle"),
        "printf '\\033[?1049h\\033[?1003h\\033[?1006h'\nstty raw -echo\nprintf READY\n\
         (sleep 1; printf '\\033[?1003lOFF'; sleep 1; printf '\\033[?1003hBACK') &\ncat -v\n",
    )
    .unwrap();
    let app = open(cx, Some(&folder));
    app.run("sh toggle", cx);
    app.wait_for_text("READY", cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    let there = |dx: f32| point(px(AT.0 + dx), px(AT.1));
    window.simulate_mouse_move(there(0.), None, Modifiers::default());
    app.wait_for_text("OFF", cx);
    window.simulate_mouse_move(there(1.), None, Modifiers::default());
    app.wait_for_text("BACK", cx);
    window.simulate_mouse_move(there(2.), None, Modifiers::default());
    assert_eq!(codes(&sgr_reports(&app, cx)), ["35", "35"]);
}

#[gpui_kit::test]
fn many_small_touchpad_pixel_events_add_up_to_a_scroll(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    run_seq_and_end(&app, cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    // 30 events of 4 px each are 120 px, about seven lines; each alone is under half a line.
    for _ in 0..30 {
        wheel(&mut window, ScrollDelta::Pixels(point(px(0.), px(4.))));
    }
    assert!(!app.terminal_text(cx).contains("THEEND"), "the touchpad swipe scrolled back");
}

#[gpui_kit::test]
fn many_small_fractional_line_events_add_up_to_a_scroll(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    run_seq_and_end(&app, cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    // X11 smooth scrolling: 30 events of 0.1 line are three lines; each alone rounds to none.
    for _ in 0..30 {
        wheel(&mut window, ScrollDelta::Lines(point(0., 0.1)));
    }
    assert!(!app.terminal_text(cx).contains("THEEND"), "the smooth scroll went back");
}

#[gpui_kit::test]
fn a_fraction_left_over_is_dropped_when_the_direction_turns(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    run_seq_and_end(&app, cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    // +14 px, -1 px, +14 px are 0.82, -0.06 and 0.82 line: with the carry dropped at each turn no whole line is
    // reached; a carry kept across the turn would add up to 1.58 and move one line.
    let before = app.terminal_text(cx);
    for dy in [14., -1., 14.] {
        wheel(&mut window, ScrollDelta::Pixels(point(px(0.), px(dy))));
    }
    assert_eq!(app.terminal_text(cx), before, "a fraction does not survive the turn of direction");
}

#[gpui_kit::test]
fn a_fraction_left_over_is_dropped_when_a_key_sends_the_view_back_to_the_bottom(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    run_seq_and_end(&app, cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    app.keys("shift-pageup", cx);
    wheel(&mut window, ScrollDelta::Lines(point(0., 0.6)));
    app.keys("x", cx);
    assert!(app.terminal_text(cx).contains("THEEND"), "the key jumped to the bottom");
    // 0.6 + 0.6 would be a whole line if the first 0.6 had survived the jump.
    let before = app.terminal_text(cx);
    wheel(&mut window, ScrollDelta::Lines(point(0., 0.6)));
    assert_eq!(app.terminal_text(cx), before, "the fraction of the old view is gone");
}

#[gpui_kit::test]
fn a_move_after_the_window_lost_the_activation_is_not_reported_to_the_program(cx: &mut TestAppContext) {
    let (_guard, app, mut window) = mouse_program("\\033[?1002h\\033[?1006h", cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    window.simulate_mouse_down(point(px(AT.0), px(AT.1)), MouseButton::Left, Modifiers::default());
    window.deactivate_window();
    // Only the window-wide listener of the held press hears a move outside the terminal: it must be gone.
    window.simulate_mouse_move(point(px(OUTSIDE.0), px(OUTSIDE.1)), MouseButton::Left, Modifiers::default());
    assert_eq!(codes(&sgr_reports(&app, cx)), ["0"], "only the press");
}

#[gpui_kit::test]
fn a_shell_that_cannot_start_keeps_its_tab_and_shows_a_notice(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_with(cx, Some(&folder), "/no/such/shell", None);
    assert_eq!(app.tabs(cx), ["shell 1"]);
    assert_eq!(app.not_started(cx).unwrap()[0], "shell 1 did not start.");
    assert_eq!(app.notices(cx), ["Cannot start the shell /no/such/shell: no such file."]);
}

/// Runs `script` in the terminal, closes the window and returns how long the program of the script outlived it.
#[cfg(target_os = "linux")]
fn close_the_window_over(script: &str, cx: &mut TestAppContext) -> Duration {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("go"), script).unwrap();
    let app = open(cx, Some(&folder));
    app.run("sh go", cx);
    let pid_file = folder.join("pid");
    app.wait_until("the program to start", cx, |_, _| {
        std::fs::read_to_string(&pid_file).is_ok_and(|s| s.ends_with('\n'))
    });
    let program: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    let closed = Instant::now();
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    while !process_gone(program) {
        assert!(closed.elapsed() < Duration::from_secs(5), "the program outlived the window");
        std::thread::sleep(Duration::from_millis(10));
    }
    closed.elapsed()
}

#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn closing_the_window_ends_the_shell_and_its_program_within_two_seconds(cx: &mut TestAppContext) {
    let took = close_the_window_over("echo $$ > pid\nexec sleep 1000\n", cx);
    assert!(took < Duration::from_secs(2), "took {took:?}");
}

#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn closing_the_window_kills_a_program_that_ignores_the_hangup_two_seconds_after_the_close(cx: &mut TestAppContext) {
    let took = close_the_window_over("trap '' HUP\necho $$ > pid\nexec sleep 1000\n", cx);
    assert!(took < Duration::from_secs(4), "took {took:?}");
}

#[gpui_kit::test]
fn the_probe_stamps_the_key_to_paint_path(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let stamps = folder.join("stamps");
    let app = open_with(cx, Some(&folder), "/bin/sh", Some(stamps.clone()));
    app.keys("x", cx);
    app.wait_until("the key's echo to be painted", cx, |_, _| {
        std::fs::read_to_string(&stamps).is_ok_and(|s| s.lines().any(|l| l.starts_with("paint_end ")))
    });
    let names: Vec<String> =
        std::fs::read_to_string(&stamps).unwrap().lines().map(|l| l.split(' ').next().unwrap().to_string()).collect();
    let at = |name: &str| names.iter().position(|n| n == name).unwrap_or_else(|| panic!("no {name} in {names:?}"));
    assert!(at("start") < at("first_frame") && at("first_frame") < at("key"));
    assert!(at("key") < at("echo") && at("echo") < at("paint_end"));
}

/// Two panels with a screenful of text each; the second (the new one) has the focus.
fn two_full_panels(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, u32, u32) {
    let (guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.run("seq 1 60", cx);
    app.wait_for_line("60", cx);
    let second = app.split(first, cx);
    app.run("seq 1 60", cx);
    app.wait_for_line("60", cx);
    (guard, app, first, second)
}

impl Fixture {
    pub(crate) fn at(
        &self,
        panel: u32,
        fx: f32,
        fy: f32,
        cx: &mut TestAppContext,
    ) -> gpui_kit::Point<gpui_kit::Pixels> {
        let r = self.panel_rect(panel, cx);
        point(px(r.0 + r.2 * fx), px(r.1 + r.3 * fy))
    }

    pub(crate) fn pointer(&self, cx: &mut TestAppContext) -> VisualTestContext {
        VisualTestContext::from_window(self.window.into(), cx)
    }

    /// The focused terminal's selection through Ctrl-Shift-C (the clipboard held "untouched" before).
    pub(crate) fn selected_text(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.write_to_clipboard(ClipboardItem::new_string("untouched".into()));
        self.keys("ctrl-shift-c", cx);
        cx.read_from_clipboard().and_then(|item| item.text()).filter(|text| text != "untouched")
    }

    pub(crate) fn panel_selection(&self, panel: u32, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| {
            shell_of(self.app.read(cx).panel_view(panel, cx), cx).and_then(|view| view.read(cx).selection())
        })
    }

    pub(crate) fn selection_exists(&self, cx: &mut TestAppContext) -> bool {
        self.selected_text(cx).is_some()
    }
}

#[gpui_kit::test]
fn a_divider_drag_gripped_on_its_edge_over_a_terminal_selects_nothing_in_any_terminal(cx: &mut TestAppContext) {
    let (_guard, app, first, second) = two_full_panels(cx);
    let mut pointer = app.pointer(cx);
    // The 6 px target of the divider overlaps the left terminal's right edge: press there, then slide down the
    // rows, so no step resizes a panel (a resize would clear a selection by itself).
    let center = app.rect(("divider", 0u32), cx);
    let (x, y) = (px(center.0 + center.2 / 2. - 2.), px(center.1 + 40.));
    pointer.simulate_mouse_move(point(x, y), None, Modifiers::default());
    pointer.simulate_mouse_down(point(x, y), MouseButton::Left, Modifiers::default());
    for step in 1..=20 {
        pointer.simulate_mouse_move(point(x, y + px(12. * step as f32)), MouseButton::Left, Modifiers::default());
    }
    pointer.simulate_mouse_up(point(x, y + px(240.)), MouseButton::Left, Modifiers::default());
    assert_eq!(app.panel_selection(first, cx), None, "the left terminal selected nothing");
    assert_eq!(app.panel_selection(second, cx), None, "the right terminal selected nothing");
}

#[gpui_kit::test]
fn a_release_outside_the_window_ends_the_drag_and_keeps_the_selection_so_far(cx: &mut TestAppContext) {
    let (_guard, app, _first, second) = two_full_panels(cx);
    let mut pointer = app.pointer(cx);
    pointer.simulate_mouse_down(app.at(second, 0.5, 0.9, cx), MouseButton::Left, Modifiers::default());
    pointer.simulate_mouse_move(app.at(second, 0.5, 0.5, cx), MouseButton::Left, Modifiers::default());
    pointer.simulate_mouse_up(point(px(-50.), px(-50.)), MouseButton::Left, Modifiers::default());
    assert!(app.selection_exists(cx), "the selection made so far stays");
    // The drag is over: a later move with the button down (a drag that began elsewhere) extends nothing.
    pointer.simulate_mouse_down(point(px(5.), px(5.)), MouseButton::Left, Modifiers::default());
    pointer.simulate_mouse_move(app.at(second, 0.5, 0.1, cx), MouseButton::Left, Modifiers::default());
    let before = app.selected_text(cx);
    pointer.simulate_mouse_move(app.at(second, 0.5, 0.2, cx), MouseButton::Left, Modifiers::default());
    assert_eq!(app.selected_text(cx), before, "the selection did not grow");
}

#[gpui_kit::test]
fn a_deactivated_window_ends_the_drag(cx: &mut TestAppContext) {
    let (_guard, app, _first, second) = two_full_panels(cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    let mut pointer = app.pointer(cx);
    pointer.simulate_mouse_down(app.at(second, 0.5, 0.9, cx), MouseButton::Left, Modifiers::default());
    pointer.deactivate_window();
    pointer.simulate_mouse_move(app.at(second, 0.5, 0.1, cx), MouseButton::Left, Modifiers::default());
    assert!(!app.selection_exists(cx));
}

#[gpui_kit::test]
fn a_move_with_no_button_pressed_ends_the_drag(cx: &mut TestAppContext) {
    let (_guard, app, _first, second) = two_full_panels(cx);
    let mut pointer = app.pointer(cx);
    pointer.simulate_mouse_down(app.at(second, 0.5, 0.9, cx), MouseButton::Left, Modifiers::default());
    pointer.simulate_mouse_move(app.at(second, 0.5, 0.8, cx), None, Modifiers::default());
    pointer.simulate_mouse_move(app.at(second, 0.5, 0.1, cx), MouseButton::Left, Modifiers::default());
    assert!(!app.selection_exists(cx));
}

/// A shell that ignores the hang-up and the termination: it outlives `end` until the 2 s kill. It ends by itself once
/// its folder is removed: a test is over before that kill.
fn wb_stubborn_shell(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let path = dir.join("stubborn.sh");
    std::fs::write(&path, "#!/bin/sh\ntrap '' HUP TERM INT\nwhile [ -e \"$0\" ]; do sleep 1; done\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

// Breaks: the shell of a test lives on after it, with whatever lock the test run held.
#[test]
fn the_stubborn_shell_ends_when_its_folder_is_removed() {
    let (guard, _folder) = dir();
    let mut shell = std::process::Command::new(wb_stubborn_shell(guard.path())).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(shell.try_wait().unwrap().is_none(), "the setup: it runs while the folder is there");
    drop(guard);
    let started = std::time::Instant::now();
    while shell.try_wait().unwrap().is_none() && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let ended = shell.try_wait().unwrap().is_some();
    let _ = shell.kill();
    assert!(ended);
}

impl Fixture {
    pub(crate) fn wb_views_at_close(&self, cx: &mut TestAppContext) -> usize {
        cx.update(|cx| terminal_component::test_support::views_at_close(self.app.read(cx).parts(), cx))
    }
}

#[gpui_kit::test]
fn a_tab_closed_a_moment_before_the_window_closes_is_still_ended_by_it(cx: &mut TestAppContext) {
    let (guard, folder) = dir();
    let shell = wb_stubborn_shell(guard.path());
    let app = open_with(cx, Some(&folder), shell.to_str().unwrap(), None);
    assert_eq!(app.wb_views_at_close(cx), 1);
    let name = app.tabs(cx)[0].clone();
    app.close_tab(&name, cx);
    // The stubborn shell runs a child, so the tab asks first; the confirm closes it.
    app.wait_tab_question(cx);
    app.click("close-confirm-accept", cx);
    app.wait_until("the tab to close", cx, |this, cx| this.tabs(cx).is_empty());
    assert_eq!(app.wb_views_at_close(cx), 1, "its shell may still run until the kill after 2 s");
}

#[gpui_kit::test]
fn a_tab_restarted_a_moment_before_the_window_closes_has_its_old_shell_ended_by_it(cx: &mut TestAppContext) {
    let (guard, folder) = dir();
    let shell = wb_stubborn_shell(guard.path());
    let app = open_with(cx, Some(&folder), shell.to_str().unwrap(), None);
    app.restart(cx);
    assert_eq!(app.wb_views_at_close(cx), 2, "the new shell and the old one that may run until the kill");
}

#[gpui_kit::test]
fn the_shells_of_the_old_folder_are_still_ended_by_a_window_close_after_another_folder_opens(cx: &mut TestAppContext) {
    let (guard, one) = dir();
    let (_g2, two) = dir();
    let shell = wb_stubborn_shell(guard.path());
    let proj = one.join("proj");
    std::fs::create_dir(&proj).unwrap();
    let app = open_with(cx, Some(&proj), shell.to_str().unwrap(), None);
    app.wait_for_files("listing", cx, |a, cx| a.has_tree(cx));
    std::fs::rename(&proj, one.join("moved")).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    app.click("open-folder-gone", cx);
    app.choose(&two, cx);
    // The window asks before ending the old folder's shells; the answer is Open Project.
    app.wait_window_question(cx);
    app.click("close-dialog-accept", cx);
    assert_eq!(
        app.wb_views_at_close(cx),
        2,
        "the new folder's shell and the old one that may run until the kill"
    );
}

// Breaks (bug): the system is not told where the terminal's cursor is, so that macOS shows no mark of the keyboard language there;
// text in composition reaches the shell before it is complete, or not at all, or a plain key comes twice.
#[gpui_kit::test]
fn the_system_knows_the_cursor_and_the_shell_gets_composed_text_once_it_is_complete(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.wait_for_text("$", cx);
    let view = cx.update(|cx| app.shell(cx)).unwrap();
    let caret = |cx: &mut TestAppContext| {
        app.frame(cx);
        let bounds = cx.update_window(app.window.into(), |_, window, cx| {
            view.update(cx, |view, cx| view.bounds_for_range(0..0, Default::default(), window, cx))
        });
        bounds.unwrap().expect("the cursor's place")
    };
    let before = caret(cx);
    assert!(before.size.height > gpui_kit::px(0.));
    app.keys("e c h o space x", cx);
    app.wait_for_text("echo x", cx);
    let after = caret(cx);
    assert_eq!(after.origin.y, before.origin.y);
    let moved = (after.origin.x - before.origin.x) / before.size.width;
    assert!((moved - 6.).abs() < 0.01, "six cells: {moved}");

    let compose = |text: &str, complete: bool, cx: &mut TestAppContext| {
        cx.update_window(app.window.into(), |_, window, cx| {
            view.update(cx, |view, cx| {
                match complete {
                    true => view.replace_text_in_range(None, text, window, cx),
                    false => view.replace_and_mark_text_in_range(None, text, None, window, cx),
                }
                view.marked_text_range(window, cx)
            })
        })
        .unwrap()
    };
    assert_eq!(compose("´", false, cx), Some(0..1));
    app.frame(cx);
    assert_eq!(compose("é", true, cx), None);
    app.press_enter(cx);
    app.wait_for_line("xé", cx);
}
