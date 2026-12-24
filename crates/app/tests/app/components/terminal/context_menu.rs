//! The terminal's own menu: Copy and Paste at a right-click, and who gets the mouse and the keys meanwhile.

use std::path::Path;

use super::*;

const AT: (f32, f32) = (700., 400.);
const ELSEWHERE: (f32, f32) = (1100., 650.);

type Rows = Vec<(String, bool, Option<String>)>;

impl Fixture {
    /// The open menu's rows: text, enabled, reason; none while it is closed.
    fn terminal_menu(&self, cx: &mut TestAppContext) -> Option<Rows> {
        self.frame(cx);
        let rows = cx.update(|cx| {
            let view = self.shell(cx)?;
            view.read(cx).menu_shown(cx)
        })?;
        Some(rows.into_iter().map(|row| (row.label, row.enabled, row.reason)).collect())
    }

    fn mouse_click(&self, at: (f32, f32), button: MouseButton, mods: Modifiers, cx: &mut TestAppContext) {
        let at = point(px(at.0), px(at.1));
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        window.simulate_mouse_down(at, button, mods);
        window.simulate_mouse_up(at, button, mods);
        self.frame(cx);
    }

    pub(super) fn right_click(&self, at: (f32, f32), cx: &mut TestAppContext) {
        self.mouse_click(at, MouseButton::Right, Modifiers::default(), cx);
    }

    fn select_all_lines(&self, cx: &mut TestAppContext) {
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        window.simulate_mouse_down(point(px(290.), px(70.)), MouseButton::Left, Modifiers::default());
        window.simulate_mouse_move(point(px(1270.), px(765.)), MouseButton::Left, Modifiers::default());
        window.simulate_mouse_up(point(px(1270.), px(765.)), MouseButton::Left, Modifiers::default());
    }

    /// Read from the view: the copy key goes to the menu while it is open.
    fn kept_selection(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.shell(cx)?.read(cx).selection())
    }

    fn menu_left(&self, cx: &mut TestAppContext) -> f32 {
        self.rect("terminal-menu", cx).0
    }
}

fn clipboard(cx: &mut TestAppContext) -> String {
    cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
}

fn opened(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture) {
    let (guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.run("echo hello", cx);
    // Output that comes later would clear a selection: the prompt after it is the last of it.
    app.wait_until("the prompt", cx, |app, cx| app.terminal_text(cx).trim_end().ends_with("\n$"));
    (guard, app)
}

/// `cat -v` with these terminal modes on: it shows every byte it gets.
fn program(modes: &str, cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("prog"), format!("printf '{modes}'\nstty raw -echo\nprintf READY\ncat -v\n")).unwrap();
    let app = open(cx, Some(&folder));
    app.run("sh prog", cx);
    app.wait_for_text("READY", cx);
    (guard, app)
}

/// What the program got, up to a mark typed now.
fn received(app: &Fixture, cx: &mut TestAppContext) -> String {
    app.keys("z z z z z", cx);
    app.wait_for_text("zzzzz", cx);
    let text = app.terminal_text(cx);
    text.rsplit("READY").next().unwrap().split("zzzzz").next().unwrap().to_string()
}

#[gpui_kit::test]
fn copy_puts_the_selection_on_the_clipboard_and_the_focus_returns(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("untouched".into()));
    app.select_all_lines(cx);
    app.right_click(AT, cx);
    let rows = app.terminal_menu(cx).expect("the menu is open");
    assert_eq!(rows, [("Copy".to_string(), true, None), ("Paste".to_string(), true, None)]);
    assert!(app.kept_selection(cx).is_some(), "the right-click keeps the selection");
    app.click("copy", cx);
    assert_eq!(app.terminal_menu(cx), None);
    assert!(clipboard(cx).contains("echo hello"), "{:?}", clipboard(cx));
    app.run("echo again", cx);
    app.wait_for_line("again", cx);
}

#[gpui_kit::test]
fn without_a_selection_copy_is_disabled_and_leaves_the_clipboard(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("untouched".into()));
    app.right_click(AT, cx);
    let rows = app.terminal_menu(cx).expect("the menu is open");
    assert_eq!(rows[0], ("Copy".to_string(), false, Some("nothing selected".to_string())));
    app.click("copy", cx);
    assert!(app.terminal_menu(cx).is_some(), "a disabled item does nothing");
    assert_eq!(clipboard(cx), "untouched");
}

#[gpui_kit::test]
fn paste_sends_the_clipboard_like_the_key_does(cx: &mut TestAppContext) {
    let (_guard, app) = program("\\033[?2004h", cx);
    cx.write_to_clipboard(ClipboardItem::new_string("echo pasted".into()));
    app.right_click(AT, cx);
    app.click("paste", cx);
    assert_eq!(app.terminal_menu(cx), None);
    let got = received(&app, cx);
    assert!(got.contains("^[[200~echo pasted^[[201~"), "bracketed, once: {got:?}");
    assert_eq!(got.matches("pasted").count(), 1);
}

#[gpui_kit::test]
fn no_key_reaches_the_program_while_the_menu_is_open_and_escape_returns_the_focus(cx: &mut TestAppContext) {
    let (_guard, app) = program("", cx);
    app.right_click(AT, cx);
    app.keys("q tab shift-tab w", cx);
    assert!(app.terminal_menu(cx).is_some());
    app.keys("escape", cx);
    assert_eq!(app.terminal_menu(cx), None);
    assert_eq!(received(&app, cx).trim(), "", "nothing, not even the Escape");
}

#[gpui_kit::test]
fn a_press_in_the_terminal_only_closes_the_menu(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.select_all_lines(cx);
    app.right_click(AT, cx);
    app.mouse_click(ELSEWHERE, MouseButton::Left, Modifiers::default(), cx);
    assert_eq!(app.terminal_menu(cx), None);
    assert!(app.selection_exists(cx), "the closing press does not clear the selection");
    app.run("echo again", cx);
    app.wait_for_line("again", cx);
}

#[gpui_kit::test]
fn another_right_click_moves_the_menu(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.right_click(AT, cx);
    let before = app.menu_left(cx);
    app.right_click((AT.0 + 150., AT.1 + 100.), cx);
    assert!(app.terminal_menu(cx).is_some());
    assert_eq!(app.menu_left(cx), before + 150.);
    app.keys("escape", cx);
    app.run("echo again", cx);
    app.wait_for_line("again", cx);
}

#[gpui_kit::test]
fn a_program_with_the_mouse_gets_the_right_click_and_shift_opens_the_menu(cx: &mut TestAppContext) {
    let (_guard, app) = program("\\033[?1000h\\033[?1006h", cx);
    app.mouse_click(AT, MouseButton::Right, Modifiers::shift(), cx);
    assert!(app.terminal_menu(cx).is_some());
    app.mouse_click(ELSEWHERE, MouseButton::Left, Modifiers::default(), cx);
    assert_eq!(app.terminal_menu(cx), None);
    assert_eq!(received(&app, cx).trim(), "", "neither the menu's click nor the closing one is reported");
    app.right_click(AT, cx);
    assert_eq!(app.terminal_menu(cx), None);
    app.wait_for_text("^[[<2;", cx);
}

/// A named pipe in the folder: what the shell reads from it comes when the test says.
fn pipe(folder: &Path) -> PathBuf {
    let path = folder.join("pipe");
    assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
    path
}

/// Writes to the pipe from a thread: a shell that never opens it then fails the test's wait instead of blocking the test.
fn send(pipe: PathBuf, text: &'static str) {
    std::thread::spawn(move || std::fs::write(pipe, text).unwrap());
}

#[gpui_kit::test]
fn copy_goes_out_when_output_takes_the_selection_away(cx: &mut TestAppContext) {
    let (guard, app) = opened(cx);
    let pipe = pipe(guard.path());
    app.run("cat pipe", cx);
    app.wait_for_text("cat pipe", cx);
    app.select_all_lines(cx);
    app.right_click(AT, cx);
    assert!(app.terminal_menu(cx).expect("the menu is open")[0].1);
    send(pipe, "\x1b[2J");
    app.wait_until("Copy to go out", cx, |app, cx| app.terminal_menu(cx).is_some_and(|rows| !rows[0].1));
    assert_eq!(app.kept_selection(cx), None);
}

#[gpui_kit::test]
fn when_the_shell_ends_under_the_menu_the_next_terminal_gets_the_keys(cx: &mut TestAppContext) {
    let (guard, app) = opened(cx);
    let pipe = pipe(guard.path());
    app.click("new-terminal", cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"));
    app.run("cat pipe; exit", cx);
    app.right_click(AT, cx);
    assert!(app.terminal_menu(cx).is_some());
    send(pipe, "");
    app.wait_until("sh 2 to end", cx, |app, cx| app.tabs(cx) == ["sh 1"]);
    app.run("echo in the first", cx);
    app.wait_for_line("in the first", cx);
}
