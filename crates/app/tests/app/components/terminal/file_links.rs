//! A click on a file's name in the terminal.

use super::*;

const TERMINAL_AND_EDITOR: &[contract::Component] = &[terminal_component::COMPONENT, editor_component::COMPONENT];

fn view(app: &Fixture, cx: &mut TestAppContext) -> Entity<TerminalView> {
    cx.update(|cx| app.shell(cx)).expect("a terminal is shown")
}

// Breaks (bug): a program with the mouse (Claude Code) gets the click on a file's name and shows the
// file in the terminal; or it loses the clicks and the drags beside the name.
#[gpui_kit::test]
fn a_click_on_a_files_name_opens_it_and_a_drag_stays_the_programs(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    // Only the folder the program went to has the file.
    std::fs::create_dir_all(folder.join("deep/inner/sub")).unwrap();
    std::fs::write(folder.join("deep/inner/sub/a.txt"), "first\nsecond\n").unwrap();
    let program = "cd deep/inner\nprintf '\\033[?1049h\\033[H\\033[?1003h\\033[?1006hsub/a.txt:2 sub/none.txt\\r\\nREADY'\nstty raw -echo\ncat -v\n";
    std::fs::write(folder.join("prog"), program).unwrap();
    let app = open_list(cx, TERMINAL_AND_EDITOR, Some(&folder));
    app.run("sh prog", cx);
    app.wait_for_text("READY", cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    let view = view(&app, cx);
    let at = |col: usize| view.read_with(&*cx, |view, _| view.middle_of(0, col));
    let (none, name, further) = (at(16), at(3), at(5));
    let press = |window: &mut VisualTestContext, at: gpui_kit::Point<gpui_kit::Pixels>| {
        window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    };
    let reports = |cx: &mut TestAppContext| view.read_with(cx, |view, _| view.text().matches("^[[<0;").count());

    // A name without a file is the program's.
    window.simulate_mouse_move(none, None, Modifiers::default());
    press(&mut window, none);
    window.simulate_mouse_up(none, MouseButton::Left, Modifiers::default());
    app.wait_until("the click", cx, |_, cx| reports(cx) == 2);

    window.simulate_mouse_move(name, None, Modifiers::default());
    app.wait_until("the file is found", cx, |_, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        view.read_with(cx, |view, _| view.points_at_file())
    });
    press(&mut window, name);
    window.simulate_mouse_move(further, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(further, MouseButton::Left, Modifiers::default());
    app.wait_until("the drag", cx, |_, cx| reports(cx) == 4);

    window.simulate_mouse_move(name, None, Modifiers::default());
    app.wait_until("the file is found", cx, |_, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        view.read_with(cx, |view, _| view.points_at_file())
    });
    press(&mut window, name);
    window.simulate_mouse_up(name, MouseButton::Left, Modifiers::default());
    app.wait_for_editor_text("first\nsecond\n", cx);
    assert_eq!(reports(cx), 4, "the program heard nothing of the click");
}
