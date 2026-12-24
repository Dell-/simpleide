//! The tab strip: tabs, +, close, restart, a folder that is gone.

use std::time::Duration;

use super::*;
use crate::scratch_env::scratch;

#[gpui_kit::test]
fn plus_adds_a_tab_in_the_open_folder_and_the_first_one_keeps_running(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.run("sleep 100", cx);
    app.wait_for_text("sleep 100", cx);
    app.click("new-terminal", cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"));
    assert!(!app.terminal_text(cx).contains("sleep 100"), "each tab has its own screen");
    app.run("pwd", cx);
    app.wait_for_text(folder.to_str().unwrap(), cx);
    app.select_tab("sh 1", cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 1"));
    app.frame(cx);
    assert!(app.terminal_text(cx).contains("sleep 100"));
    assert!(!app.terminal_text(cx).contains(folder.to_str().unwrap()));
}

#[gpui_kit::test]
fn a_new_tab_takes_the_smallest_number_no_open_tab_uses(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.click("new-terminal", cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2", "sh 3"]);
    app.close_tab("sh 2", cx);
    app.wait_until("the tab to close", cx, |this, cx| this.tabs(cx) == ["sh 1", "sh 3"]);
    app.click("new-terminal", cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 3", "sh 2"]);
}

#[gpui_kit::test]
fn closing_the_active_tab_activates_the_one_to_its_right_else_its_left(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.click("new-terminal", cx);
    app.select_tab("sh 2", cx);
    app.close_tab("sh 2", cx);
    app.wait_until("the tab to close", cx, |this, cx| this.tabs(cx) == ["sh 1", "sh 3"]);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 3"));
    app.close_tab("sh 3", cx);
    app.wait_until("the tab to close", cx, |this, cx| this.tabs(cx) == ["sh 1"]);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 1"));
}

#[gpui_kit::test]
fn typing_after_the_active_tab_closes_reaches_the_tab_that_became_active(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.close_tab("sh 2", cx);
    app.wait_until("the tab to close", cx, |this, cx| this.tabs(cx) == ["sh 1"]);
    app.frame(cx);
    app.run("echo after close", cx);
    app.wait_for_line("after close", cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 1"));
}

#[gpui_kit::test]
fn many_tabs_in_a_narrow_window_keep_plus_and_restart_inside_it(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let width = px(640.);
    let app = open_sized(cx, size(width, px(800.)), Some(&folder), "/bin/sh", None);
    for _ in 0..9 {
        app.click("new-terminal", cx);
    }
    assert_eq!(app.tabs(cx).len(), 10);
    app.frame(cx);
    for id in ["new-terminal", "restart-terminal"] {
        let bounds = cx.update_window(app.window.into(), |_, window, _| window.find(id).bounds()).unwrap();
        assert!(bounds.right() <= width, "{id} must stay inside the window: {bounds:?}");
    }
    app.restart(cx);
    assert_eq!(app.tabs(cx).len(), 10, "restart keeps the tab");
    app.click("new-terminal", cx);
    assert_eq!(app.tabs(cx).len(), 11, "+ still works with the strip full");
}

fn tab_is_inside_strip(app: &Fixture, name: &str, cx: &mut TestAppContext) -> bool {
    let id = app.numbered("tab", name, cx);
    cx.update_window(app.window.into(), |_, window, _| {
        let strip = window.find("tabs").bounds();
        let tab = window.find(id).bounds();
        tab.left() >= strip.left() && tab.right() <= strip.right()
    })
    .unwrap()
}

#[gpui_kit::test]
fn a_new_tab_and_a_clicked_clipped_tab_are_scrolled_into_view(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_sized(cx, size(px(640.), px(800.)), Some(&folder), "/bin/sh", None);
    for n in 2..=9 {
        app.click("new-terminal", cx);
        app.frame(cx);
        app.frame(cx);
        assert!(tab_is_inside_strip(&app, &format!("sh {n}"), cx), "the new tab sh {n} must be visible");
    }
    // Wheel back to the start, then click the first tab that is only partly visible.
    cx.update_window(app.window.into(), |_, window, cx| {
        window.scroll("tabs", ScrollDelta::Pixels(point(px(5000.), px(0.))), cx)
    })
    .unwrap();
    app.frame(cx);
    let app_tabs: Vec<(String, String)> = app.tabs(cx).into_iter().map(|name| (app.numbered("tab", &name, cx), name)).collect();
    // A tab cut off at the strip's edge with its left part in view; the click lands on that part.
    let clipped = cx
        .update_window(app.window.into(), |_, window, _| {
            let strip = window.find("tabs").bounds();
            let cut = |(id, _): &&(String, String)| {
                let tab = window.find(id.clone()).bounds();
                tab.right() > strip.right() && tab.left() + px(8.) < strip.right()
            };
            app_tabs.iter().find(cut).map(|(_, name)| name.clone())
        })
        .unwrap()
        .expect("a tab cut off at the edge");
    let clipped_id = app.numbered("tab", &clipped, cx);
    cx.update_window(app.window.into(), |_, window, cx| {
        window.click_at(clipped_id, point(px(4.), px(10.)), cx)
    })
    .unwrap();
    cx.run_until_parked();
    app.frame(cx);
    app.frame(cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some(clipped.as_str()));
    assert!(tab_is_inside_strip(&app, &clipped, cx), "the clicked tab {clipped} must be fully visible");
}

// Breaks: the kept active tab comes back outside its strip, which then names another terminal than the screen shows.
#[gpui_kit::test]
fn a_kept_active_tab_past_the_strips_edge_is_in_view_after_the_folder_is_opened_again(cx: &mut TestAppContext) {
    scratch();
    let (_guard, folder) = dir();
    let open_narrow = |cx: &mut TestAppContext| {
        open_chosen_sized(cx, size(px(640.), px(800.)), layout_keep::ALL, &Choices::all_on(), Some(&folder))
    };
    let first = open_narrow(cx);
    for _ in 0..8 {
        first.click("new-terminal", cx);
    }
    first.frame(cx);

    let second = open_narrow(cx);
    second.wait_until("the kept tabs", cx, |a, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        a.tabs(cx).len() == 9
    });
    second.pass_time(1, cx);
    assert_eq!(second.active_tab(cx).as_deref(), Some("sh 9"));
    assert!(tab_is_inside_strip(&second, "sh 9", cx), "the active tab must be visible");
}

#[gpui_kit::test]
fn exit_in_the_last_tab_empties_the_work_area_and_new_terminal_opens_one(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.run("exit", cx);
    app.wait_until("the panel to leave", cx, |this, cx| this.shows_empty_state(cx));
    assert!(app.tabs(cx).is_empty());
    assert!(!cx.update(|cx| app.app.read(cx).has_terminal(cx)));
    assert!(app.has_tree(cx), "the tree stays as it was");
    assert_eq!(app.empty_lines(cx), ["Nothing is open.", "New Terminal", "Or use the icons in the strip below."]);
    // Focus is on the empty state's button: Enter is its action.
    app.press_enter(cx);
    assert_eq!(app.tabs(cx), ["sh 1"]);
    assert!(!app.shows_empty_state(cx));
    app.run("pwd", cx);
    app.wait_for_text(folder.to_str().unwrap(), cx);
}

#[gpui_kit::test]
fn restart_gives_the_same_tab_a_fresh_shell_in_the_open_folder_and_leaves_the_others(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::create_dir(folder.join("src")).unwrap();
    let app = open(cx, Some(&folder));
    app.run("echo other", cx);
    app.wait_for_line("other", cx);
    app.click("new-terminal", cx);
    app.run("cd src", cx);
    app.run("echo marker", cx);
    app.wait_for_line("marker", cx);
    app.restart(cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"));
    app.wait_until("the cleared screen", cx, |this, cx| {
        let text = this.terminal_text(cx);
        !text.trim().is_empty() && !text.contains("marker")
    });
    app.run("pwd", cx);
    app.wait_for_line(folder.to_str().unwrap(), cx);
    app.select_tab("sh 1", cx);
    app.frame(cx);
    assert!(app.terminal_text(cx).contains("other"), "the other tab is unchanged");
}

#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn restart_ends_the_old_shells_program_within_two_seconds(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("go"), FOREVER).unwrap();
    let app = open(cx, Some(&folder));
    let program = start_program(&app, &folder, "1", cx);
    app.restart(cx);
    wait_until_gone(program, Duration::from_secs(2));
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A shell that exists when the tabs open and is gone at the restart. It prints `up` once the system has read its file:
/// removed before that, the shell ends at once and the restart has nothing to ask about.
#[cfg(unix)]
fn vanishing_shell() -> (tempfile::TempDir, PathBuf) {
    let (guard, dir) = dir();
    let shell = dir.join("fish");
    std::fs::write(&shell, "#!/bin/sh\necho up\nexec /bin/sh\n").unwrap();
    make_executable(&shell);
    (guard, shell)
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_restart_that_cannot_start_keeps_the_tab_and_shows_the_shell_notice(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (_shell_guard, shell) = vanishing_shell();
    let app = open_with(cx, Some(&folder), shell.to_str().unwrap(), None);
    app.wait_for_line("up", cx);
    app.click("new-terminal", cx);
    app.wait_for_line("up", cx);
    assert_eq!(app.tabs(cx), ["fish 1", "fish 2"]);
    std::fs::remove_file(&shell).unwrap();
    app.restart(cx);
    assert_eq!(app.tabs(cx), ["fish 1", "fish 2"]);
    assert_eq!(app.not_started(cx).unwrap()[0], "fish 2 did not start.");
    assert_eq!(app.notices(cx), [format!("Cannot start the shell {}: no such file.", shell.display())]);
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_restart_that_cannot_start_in_the_last_tab_keeps_it(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (_shell_guard, shell) = vanishing_shell();
    let app = open_with(cx, Some(&folder), shell.to_str().unwrap(), None);
    app.wait_for_line("up", cx);
    std::fs::remove_file(&shell).unwrap();
    app.restart(cx);
    assert_eq!(app.tabs(cx), ["fish 1"]);
    assert!(app.not_started(cx).is_some());
    assert_eq!(app.notices(cx).len(), 1);
}

#[gpui_kit::test]
fn plus_and_restart_do_nothing_while_the_open_folder_is_gone(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let proj = folder.join("proj");
    std::fs::create_dir(&proj).unwrap();
    let app = open(cx, Some(&proj));
    app.wait_for_files("listing", cx, |a, cx| a.has_tree(cx));
    app.run("echo marker", cx);
    app.wait_for_line("marker", cx);
    std::fs::remove_dir(&proj).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    app.click("new-terminal", cx);
    assert_eq!(app.tabs(cx), ["sh 1"], "the terminals keep running, and + opens none");
    app.click("restart-terminal", cx);
    assert!(app.terminal_text(cx).contains("marker"), "restart does nothing");
    assert_eq!(app.restart_confirm(cx), None, "and asks nothing");
}

#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn closing_the_window_ends_every_tab_first_and_waits_once(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("go"), format!("trap '' HUP\n{FOREVER}")).unwrap();
    let app = open(cx, Some(&folder));
    let mut programs = vec![start_program(&app, &folder, "1", cx)];
    for tag in ["2", "3"] {
        app.click("new-terminal", cx);
        programs.push(start_program(&app, &folder, tag, cx));
    }
    let closed = Instant::now();
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    let waited = closed.elapsed();
    // One wait of 1.5 s for all tabs: not none, and not one per tab.
    assert!((Duration::from_millis(1400)..Duration::from_millis(1900)).contains(&waited), "waited {waited:?}");
    for program in programs {
        wait_until_gone(program, Duration::from_secs(5));
    }
    // What ignores the hang-up is killed by the host, 2 s after it.
    assert!(closed.elapsed() < Duration::from_secs(4), "took {:?}", closed.elapsed());
}
