//! A change Claude Code asks about, in a tab of the Editor.

use editor_component::test_support::{ChangeView, Hold, Step};
use gpui_kit::Entity;

use super::*;

const SOON: Duration = Duration::from_millis(400);
const LATER: Duration = Duration::from_millis(200);

/// A window with `a.txt` in its folder, and a chat.
type Chat = (Vec<tempfile::TempDir>, PathBuf, Fixture, WebSocket<TcpStream>);

fn chatting(cx: &mut TestAppContext) -> Chat {
    chatting_in(window_of, cx)
}

fn chatting_in(window: impl FnOnce(&Path, &Path, &mut TestAppContext) -> Fixture, cx: &mut TestAppContext) -> Chat {
    let ((home_guard, home), (guard, folder)) = (dir(), dir());
    std::fs::create_dir(home.join(".claude")).unwrap();
    std::fs::write(folder.join("a.txt"), "one\ntwo\n").unwrap();
    let app = window(&home, &folder, cx);
    app.wait_until("the lock file", cx, |_, _| locks(&home).len() == 1);
    let client = connect(&locks(&home)[0]);
    (vec![home_guard, guard], folder, app, client)
}

fn ask(client: &mut WebSocket<TcpStream>, id: u32, path: &Path, text: &str) {
    let arguments =
        json!({ "old_file_path": path, "new_file_path": path, "new_file_contents": text, "tab_name": format!("{id}") });
    call(client, id, "openDiff", arguments);
}

fn call(client: &mut WebSocket<TcpStream>, id: u32, tool: &str, arguments: Value) {
    let params = json!({ "name": tool, "arguments": arguments });
    send(client, json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params }));
}

/// The next answer to a request: its id, and its texts or none for an error.
fn answer(client: &mut WebSocket<TcpStream>) -> (u64, Option<Vec<String>>) {
    loop {
        let message: Value = serde_json::from_str(client.read().expect("an answer").to_text().unwrap()).unwrap();
        let Some(id) = message["id"].as_u64() else { continue };
        let text = |one: &Value| one["text"].as_str().unwrap().to_string();
        return (id, message["result"]["content"].as_array().map(|texts| texts.iter().map(text).collect()));
    }
}

fn accepted(text: &str) -> Option<Vec<String>> {
    Some(vec!["FILE_SAVED".into(), text.into()])
}

impl Fixture {
    fn change(&self, cx: &mut TestAppContext) -> Option<Entity<ChangeView>> {
        cx.update(|cx| self.app.read(cx).active_view(cx)?.downcast::<ChangeView>().ok())
    }

    /// The bold words of the change on screen; empty without one.
    fn change_lead(&self, cx: &mut TestAppContext) -> String {
        self.change(cx).map(|view| cx.update(|cx| view.read(cx).lead())).unwrap_or_default()
    }

    fn wait_for_change(&self, lead: &str, cx: &mut TestAppContext) {
        self.wait_until(lead, cx, |app, cx| app.change_lead(cx).contains(lead));
        self.frame(cx);
    }

    fn let_pass(&self, time: Duration, cx: &mut TestAppContext) {
        cx.executor().advance_clock(time);
        cx.run_until_parked();
        self.frame(cx);
    }

    /// The tab of a change, also one that waits in the strip.
    fn change_tab(&self, cx: &mut TestAppContext) -> Option<String> {
        let panels = self.panel_numbers(cx);
        let strips = panels.into_iter().filter_map(|panel| cx.update(|cx| self.app.read(cx).drawn_strip(panel, cx)));
        let mut tabs = strips.collect::<Vec<_>>().into_iter().flat_map(|strip| strip.tabs);
        tabs.find(|tab| tab.description.as_ref().is_some_and(|it| it.text == "Claude Code's change"))
            .map(|tab| format!("tab-{}", tab.item))
    }

    fn wait_for_no_change(&self, cx: &mut TestAppContext) {
        self.wait_until("the tab gone", cx, |app, cx| app.change(cx).is_none());
    }
}

// Breaks (bug): a change takes the keyboard, is accepted by a click meant for what was there before, or gives another text
// than the one shown; the program writes the file itself; one answer goes to both questions.
#[gpui_kit::test]
fn the_user_accepts_one_change_and_rejects_the_next(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), "one\nTWO\nthree\n");
    app.wait_for_change("Claude Code proposes a change of a.txt:", cx);
    ask(&mut client, 2, &folder.join("new.txt"), "new\n");
    let view = app.change(cx).unwrap();
    assert_eq!(cx.update(|cx| view.read(cx).counts(cx)), (2, 1));
    app.let_pass(SOON, cx);
    for button in ["change-accept", "change-reject"] {
        app.click(button, cx);
    }
    app.let_pass(LATER, cx);
    assert!(app.change_lead(cx).contains("a.txt"), "answered too early");

    app.click("change-accept", cx);
    app.wait_for_change("Claude Code proposes a new file new.txt:", cx);
    assert_eq!(answer(&mut client), (1, accepted("one\nTWO\nthree\n")));
    assert_eq!(std::fs::read_to_string(folder.join("a.txt")).unwrap(), "one\ntwo\n");
    app.click("change-reject", cx);
    assert!(app.change(cx).is_some(), "the press for the one before");
    app.let_pass(SOON + LATER, cx);
    app.click("change-reject", cx);
    app.wait_for_no_change(cx);
    assert_eq!(answer(&mut client), (2, Some(vec!["DIFF_REJECTED".into()])));
}

// Breaks: an answered change hides the hidden Editor panel it showed, with the file the user has there.
#[gpui_kit::test]
fn an_answered_change_leaves_the_panel_it_showed(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\ntwo\n", cx);
    app.click("kind-editor", cx);
    app.frame(cx);
    assert!(!app.panel_with("a.txt", cx).shown, "precondition: the panel is hidden");
    ask(&mut client, 1, &folder.join("a.txt"), "one\n");
    app.wait_for_change("a.txt", cx);
    app.let_pass(SOON + LATER, cx);
    app.click("change-accept", cx);
    app.wait_for_no_change(cx);
    assert!(app.panel_with("a.txt", cx).shown);
}

// Breaks (bug): closing the tab or the window accepts the change; an answer in the terminal closes another question's tab, or
// a chat that is gone leaves its tab.
#[gpui_kit::test]
fn a_tab_that_goes_accepts_nothing(cx: &mut TestAppContext) {
    let (guards, folder, app, mut client) = chatting(cx);
    for (id, name) in [(1, "one.txt"), (2, "two.txt"), (3, "three.txt")] {
        ask(&mut client, id, &folder.join(name), "text\n");
        app.wait_until(name, cx, |app, cx| app.shows(app.numbered("tab", name, cx), cx));
    }
    app.wait_for_change("one.txt", cx);
    call(&mut client, 9, "close_tab", json!({ "tab_name": "2" }));
    app.wait_until("the second tab gone", cx, |app, cx| !app.shows(app.numbered("tab", "two.txt", cx), cx));
    assert!(app.change_lead(cx).contains("one.txt"));
    let mut answers = [answer(&mut client), answer(&mut client)];
    answers.sort();
    assert_eq!(answers, [(2, None), (9, None)]);

    let close = app.numbered("close", "one.txt", cx);
    app.click(close, cx);
    app.wait_for_change("three.txt", cx);
    assert_eq!(answer(&mut client), (1, None));

    let mut other = connect(&locks(guards[0].path())[0]);
    ask(&mut other, 4, &folder.join("four.txt"), "text\n");
    app.wait_until("the fourth", cx, |app, cx| app.shows(app.numbered("tab", "four.txt", cx), cx));
    drop(client);
    app.wait_for_change("four.txt", cx);
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    // The connection may end before the answer; an acceptance is what must not come.
    while let Ok(message) = other.read() {
        assert!(!message.to_text().unwrap_or_default().contains("FILE_SAVED"));
    }
}

// Breaks (bug): a change of the text that was there before replaces what another program wrote since, or the user's
// unsaved text is lost without a word.
#[gpui_kit::test]
fn a_file_changed_since_is_not_replaced(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    let path = folder.join("a.txt");
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\ntwo\n", cx);
    app.type_key("x", Some("x"), cx);
    ask(&mut client, 1, &path, "ONE\ntwo\n");
    // The keys are in the text: the question waits in the strip.
    app.wait_until("the tab", cx, |app, cx| app.change_tab(cx).is_some());
    assert!(app.change(cx).is_none(), "the change came in the place of the text the user types in");
    let id = app.change_tab(cx).unwrap();
    app.click(id, cx);
    app.wait_for_change("a.txt", cx);
    app.let_pass(SOON + LATER, cx);
    app.click("change-accept", cx);
    app.wait_for_change("a.txt has unsaved text in its tab:", cx);
    app.click("change-accept", cx);
    app.let_pass(SOON + LATER, cx);
    assert!(app.change(cx).is_some(), "the second press came too early");

    std::fs::write(&path, "theirs\n").unwrap();
    app.click("change-accept", cx);
    app.wait_for_change("a.txt has changed on disk:", cx);
    app.let_pass(SOON + LATER, cx);
    app.click("change-accept", cx);
    app.let_pass(SOON, cx);
    app.click("change-reject", cx);
    app.wait_until("the tab gone", cx, |app, cx| app.change_tab(cx).is_none());
    assert_eq!(answer(&mut client), (1, Some(vec!["DIFF_REJECTED".into()])));
}

// Breaks (bug): a change nobody sees is asked about in the terminal as if it was shown, or the notices of several pile up.
#[gpui_kit::test]
fn a_change_that_cannot_be_shown_is_told_and_not_answered(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    std::fs::write(folder.join("data"), b"\0\0").unwrap();
    for id in 1..3 {
        ask(&mut client, id, &folder.join("data"), "text\n");
        // The window works on the thread of the test: a read that waits would stop it.
        client.get_mut().set_nonblocking(true).unwrap();
        let mut told = None;
        app.wait_until("the answer", cx, |_, _| {
            told = client.read().ok().map(|message| message.to_text().unwrap().to_string());
            told.as_ref().is_some_and(|told| told.contains("\"id\""))
        });
        client.get_mut().set_nonblocking(false).unwrap();
        let told: Value = serde_json::from_str(&told.unwrap()).unwrap();
        assert_eq!((&told["id"], &told["error"]["code"]), (&json!(id), &json!(-32601)));
    }
    cx.run_until_parked();
    assert_eq!(app.notices(cx), [ide_link::DIFF_TITLE]);
}

// Breaks (bug): the tab of a question comes back as an open file with the layout, or the tree marks its file as open.
#[gpui_kit::test]
fn a_question_is_no_open_file(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting_in(|home, folder, cx| window_keeping(COMPONENTS, home, folder, cx), cx);
    ask(&mut client, 1, &folder.join("a.txt"), "x\n");
    app.wait_for_change("a.txt", cx);
    std::fs::write(folder.join("b.txt"), "b\n").unwrap();
    app.open_file(folder.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("b\n", cx);
    let kept = || std::fs::read_to_string(folder.join(".side/layout")).unwrap_or_default();
    app.wait_until("the kept layout", cx, |app, cx| {
        app.frame(cx);
        kept().contains("b.txt")
    });
    assert!(!kept().contains("a.txt"), "{}", kept());
}

// Breaks (bug): the user approves a text that reads otherwise than it is, or a file that is somewhere else than its path says.
#[cfg(unix)]
#[gpui_kit::test]
fn what_is_accepted_is_what_was_seen(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    std::os::unix::fs::symlink(folder.join("a.txt"), folder.join("link.txt")).unwrap();
    let text = "one\nt\u{202e}w\u{200b}o\n";
    ask(&mut client, 1, &folder.join("link.txt"), text);
    app.wait_for_change("a change of link.txt (link to ", cx);
    let view = app.change(cx).unwrap();
    let drawn = cx.update(|cx| view.read(cx).drawn_text(cx));
    assert!(drawn.contains("t<U+202E>w<U+200B>o"), "{drawn}");
    app.let_pass(SOON + LATER, cx);
    app.click("change-accept", cx);
    app.wait_for_no_change(cx);
    assert_eq!(answer(&mut client), (1, accepted(text)));
}

// Breaks (bug): the click that brings the window to the front accepts a change nobody has read.
#[gpui_kit::test]
fn the_click_that_raises_the_window_answers_nothing(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    ask(&mut client, 1, &folder.join("a.txt"), "x\n");
    app.wait_for_change("a.txt", cx);
    let mut window = gpui_kit::VisualTestContext::from_window(app.window.into(), cx);
    window.deactivate_window();
    app.let_pass(SOON + LATER, cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();
    app.frame(cx);
    app.click("change-reject", cx);
    assert!(app.change(cx).is_some(), "answered by the click that raised the window");
    app.let_pass(SOON + LATER, cx);
    app.click("change-reject", cx);
    app.wait_for_no_change(cx);
    assert_eq!(answer(&mut client), (1, Some(vec!["DIFF_REJECTED".into()])));
}

// Breaks (bug): a change answered in the terminal just after the press on Accept is accepted all the same.
#[gpui_kit::test]
fn a_question_that_ends_during_the_last_look_is_not_accepted(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), "x\n");
    app.wait_for_change("a.txt", cx);
    app.let_pass(SOON + LATER, cx);
    let hold = cx.update(|cx| Hold::new(Step::Look, cx));
    app.click("change-accept", cx);
    app.wait_until("the last look", cx, |_, _| hold.arrived() == 1);
    call(&mut client, 2, "close_tab", json!({ "tab_name": "1" }));
    app.wait_for_no_change(cx);
    hold.release_one();
    cx.run_until_parked();
    let mut answers = [answer(&mut client), answer(&mut client)];
    answers.sort();
    assert_eq!(answers, [(1, None), (2, None)]);
}

// Breaks (bug): a new file is accepted that goes through a link to another place, with no word of it.
#[cfg(unix)]
#[gpui_kit::test]
fn a_new_file_through_a_link_names_its_place(cx: &mut TestAppContext) {
    use std::os::unix::fs::symlink;
    let (_guards, folder, app, mut client) = chatting(cx);
    let (_other, other) = dir();
    symlink(other.join("keys"), folder.join("notes.txt")).unwrap();
    symlink(&other, folder.join("linked")).unwrap();
    for (id, name, place) in [(1, "notes.txt", "keys"), (2, "linked/deep/new.txt", "deep/new.txt")] {
        ask(&mut client, id, &folder.join(name), "x\n");
        app.wait_for_change(&format!("a new file {name} (link to {}):", other.join(place).display()), cx);
        app.let_pass(SOON + LATER, cx);
        app.click("change-reject", cx);
        app.wait_for_no_change(cx);
    }
}

// Breaks (bug): every file of a project is called a link because the project was opened through one. Claude Code, started
// in the window's terminal, names its files by the real folder.
#[cfg(unix)]
#[gpui_kit::test]
fn a_project_opened_through_a_link_has_no_links_of_its_own(cx: &mut TestAppContext) {
    let ((_home, home), (_guard, real), (_links, links)) = (dir(), dir(), dir());
    std::fs::create_dir(home.join(".claude")).unwrap();
    std::fs::write(real.join("a.txt"), "one\n").unwrap();
    let folder = links.join("project");
    std::os::unix::fs::symlink(&real, &folder).unwrap();
    let app = window_of(&home, &folder, cx);
    app.wait_until("the lock file", cx, |_, _| locks(&home).len() == 1);
    let mut client = connect(&locks(&home)[0]);
    ask(&mut client, 1, &real.join("a.txt"), "x\n");
    app.wait_for_change("a change of a.txt:", cx);
}

// Breaks (bug): a line that is short as it came but very long as it is written out stops the window.
#[gpui_kit::test]
fn a_line_that_grows_too_long_is_not_shown(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), &"\u{1}".repeat(60 * 1024));
    app.wait_until("the notice", cx, |app, cx| !app.notices(cx).is_empty());
    assert!(app.change(cx).is_none());
}

// Breaks (bug): the edited text loses its line ends or gets a last line end it had not; the user accepts the text before the
// edit; a double click on Show Changes accepts what nobody has read.
#[gpui_kit::test]
fn the_edited_text_is_what_is_accepted(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), "one\r\ntwo\r\nend");
    app.wait_for_change("a change of a.txt:", cx);
    app.click("change-edit", cx);
    assert!(!app.shows("change-editor", cx), "a click made for what was there before");
    app.let_pass(SOON + LATER, cx);
    app.click("change-edit", cx);
    app.wait_for_change("Editing the proposed a.txt:", cx);
    assert!(!app.shows("change-accept", cx), "a text that is not shown can be accepted");
    app.type_key("x", Some("x"), cx);
    app.type_key("enter", None, cx);
    app.click("change-show", cx);
    app.wait_for_change("a change of a.txt:", cx);
    let view = app.change(cx).unwrap();
    let drawn = cx.update(|cx| view.read(cx).drawn_text(cx));
    assert!(drawn.contains("x\none\n"), "{drawn}");
    app.click("change-accept", cx);
    cx.run_until_parked();
    assert!(app.change(cx).is_some(), "accepted unread");
    app.let_pass(SOON + LATER, cx);
    app.click("change-accept", cx);
    app.wait_for_no_change(cx);
    assert_eq!(answer(&mut client), (1, accepted("x\r\none\r\ntwo\r\nend")));
}

// Breaks (bug): Reject sends the user's edits, or is not there while the text is edited.
#[gpui_kit::test]
fn a_rejected_edit_goes_nowhere(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), "x\n");
    app.wait_for_change("a.txt", cx);
    app.let_pass(SOON + LATER, cx);
    app.click("change-edit", cx);
    app.type_key("y", Some("y"), cx);
    app.click("change-reject", cx);
    app.wait_for_no_change(cx);
    assert_eq!(answer(&mut client), (1, Some(vec!["DIFF_REJECTED".into()])));
}

// Breaks (bug): an edit is shown over a newer file and then accepted; an edited line that is too long to draw takes the
// user's text away.
#[gpui_kit::test]
fn an_edit_that_cannot_be_shown_stays(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), "x\n");
    app.wait_for_change("a.txt", cx);
    app.let_pass(SOON + LATER, cx);
    app.click("change-edit", cx);
    cx.update(|cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("y".repeat(70 * 1024))));
    app.keys("ctrl-v", cx);
    app.click("change-show", cx);
    app.wait_for_change("Cannot show the changes of a.txt:", cx);
    assert!(app.shows("change-editor", cx));
    app.keys("ctrl-z", cx);
    std::fs::write(folder.join("a.txt"), "newer\n").unwrap();
    app.click("change-show", cx);
    app.wait_for_change("a.txt has changed on disk:", cx);
    assert!(app.shows("change-editor", cx) && !app.shows("change-accept", cx));
}

// Breaks (bug): a link that leads to another file of the same text since the question was shown is written through.
#[cfg(unix)]
#[gpui_kit::test]
fn a_link_that_moved_is_not_accepted(cx: &mut TestAppContext) {
    use std::os::unix::fs::symlink;
    let (_guards, folder, app, mut client) = chatting(cx);
    let link = folder.join("link.txt");
    std::fs::copy(folder.join("a.txt"), folder.join("same.txt")).unwrap();
    symlink(folder.join("a.txt"), &link).unwrap();
    ask(&mut client, 1, &link, "x\n");
    app.wait_for_change("a change of link.txt (link to ", cx);
    symlink(folder.join("same.txt"), folder.join("moved")).unwrap();
    std::fs::rename(folder.join("moved"), &link).unwrap();
    app.wait_for_change("has changed on disk:", cx);
}

// Breaks (bug): a file that changes while the edited text is put beside it is forgotten, and Accept is offered.
#[gpui_kit::test]
fn a_file_that_changes_during_show_changes_is_noticed(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), "x\n");
    app.wait_for_change("a.txt", cx);
    app.let_pass(SOON + LATER, cx);
    app.click("change-edit", cx);
    let hold = cx.update(|cx| Hold::new(Step::Patch, cx));
    app.click("change-show", cx);
    app.wait_until("the read", cx, |_, _| hold.arrived() == 1);
    std::fs::write(folder.join("a.txt"), "newer\n").unwrap();
    app.wait_for_change("a.txt has changed on disk:", cx);
    hold.release_one();
    app.wait_until("the two sides", cx, |app, cx| {
        app.frame(cx);
        !app.shows("change-editor", cx)
    });
    app.wait_for_change("a.txt has changed on disk:", cx);
}

impl Fixture {
    /// Opens the editor over the change on screen and types `x` before its text.
    fn type_x(&self, cx: &mut TestAppContext) {
        self.let_pass(SOON + LATER, cx);
        self.click("change-edit", cx);
        self.wait_for_change("Editing the proposed", cx);
        self.type_key("x", Some("x"), cx);
        self.frame(cx);
    }

    fn close_change(&self, name: &str, cx: &mut TestAppContext) {
        self.click(self.numbered("close", name, cx), cx);
        self.frame(cx);
    }
}

const TAB_QUESTION: [&str; 4] =
    ["Lose your edits of a.txt?", "They cannot be saved and are only in this tab.", "Close Without Saving", "Cancel"];

// Breaks (bug, data loss): the user's typed edits of a proposal go without a word when its tab or the window
// is closed, also once they stand beside the file; or Save All takes them for saved.
#[gpui_kit::test]
fn typed_edits_do_not_go_without_a_question(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), "one\n");
    app.wait_for_change("a.txt", cx);
    app.type_x(cx);
    app.close_change("a.txt", cx);
    assert_eq!(app.tab_lines(cx).expect("a question"), TAB_QUESTION);
    app.press_enter(cx);
    assert!(app.change(cx).is_some() && app.tab_lines(cx).is_none(), "Cancel has the focus");

    app.click("change-show", cx);
    app.wait_for_change("a change of a.txt:", cx);
    app.system_close(cx);
    let lines = app.wait_window_question(cx);
    assert_eq!(lines[..2], ["Lose your edits of a.txt?", "a.txt"], "{lines:?}");
    app.frame(cx);
    app.click("close-dialog-accept", cx);
    assert!(app.alive(cx) && app.window_lines(cx).is_some(), "there is nothing to save them to");
    app.click("close-dialog-cancel", cx);
    assert!(app.alive(cx) && app.change(cx).is_some());

    app.close_change("a.txt", cx);
    app.click("close-confirm-discard", cx);
    app.wait_for_no_change(cx);
    assert_eq!(answer(&mut client), (1, None));
    assert_eq!(std::fs::read_to_string(folder.join("a.txt")).unwrap(), "one\ntwo\n");
}

// Breaks (bug): a tab whose text is the proposed one again asks about edits that are not there, or says they are.
#[gpui_kit::test]
fn an_edit_taken_back_is_none(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), "one\r\nend");
    app.wait_for_change("a.txt", cx);
    app.type_x(cx);
    app.click("change-show", cx);
    app.wait_for_change("a change of a.txt:", cx);
    let view = app.change(cx).unwrap();
    assert!(cx.update(|cx| view.read(cx).is_edited()));
    app.let_pass(SOON + LATER, cx);
    app.click("change-edit", cx);
    app.wait_for_change("Editing the proposed", cx);
    app.keys("delete", cx);
    app.click("change-show", cx);
    app.wait_for_change("a change of a.txt:", cx);
    assert!(!cx.update(|cx| view.read(cx).is_edited()));
    app.close_change("a.txt", cx);
    app.wait_for_no_change(cx);
}

// Breaks (bug, data loss): an answer in the terminal, or a chat that is gone, takes the user's typed edits
// away, or leaves a tab that can still be accepted; a tab without edits stays.
#[gpui_kit::test]
fn a_question_that_is_over_leaves_the_typed_edits(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), "one\n");
    ask(&mut client, 2, &folder.join("b.txt"), "two\n");
    app.wait_for_change("a.txt", cx);
    app.wait_until("the second", cx, |app, cx| app.shows(app.numbered("tab", "b.txt", cx), cx));
    app.type_x(cx);
    let hold = cx.update(|cx| Hold::new(Step::Patch, cx));
    app.click("change-show", cx);
    app.wait_until("the read", cx, |_, _| hold.arrived() == 1);
    call(&mut client, 9, "close_tab", json!({ "tab_name": "1" }));
    app.wait_for_change("Claude Code no longer asks about a.txt:", cx);
    hold.release_one();
    app.let_pass(SOON + LATER, cx);
    assert!(app.change_lead(cx).contains("no longer asks"), "the sides that were being made came");
    for button in ["change-accept", "change-reject", "change-show", "change-edit"] {
        assert!(!app.shows(button, cx), "{button}");
    }
    app.click("change-copy", cx);
    let copied = cx.update(|cx| cx.read_from_clipboard()).and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("xone\n"));

    // The next question comes, not the tab that no longer asks.
    ask(&mut client, 3, &folder.join("c.txt"), "three\n");
    app.wait_until("the third", cx, |app, cx| app.shows(app.numbered("tab", "c.txt", cx), cx));
    app.click(app.numbered("tab", "b.txt", cx), cx);
    app.wait_for_change("b.txt", cx);
    app.let_pass(SOON + LATER, cx);
    app.click("change-reject", cx);
    app.wait_for_change("c.txt", cx);
    app.click(app.numbered("tab", "a.txt", cx), cx);
    app.wait_for_change("a.txt", cx);
    app.close_change("a.txt", cx);
    app.click("close-confirm-discard", cx);

    app.wait_for_change("c.txt", cx);
    app.type_x(cx);
    app.click("change-show", cx);
    app.wait_for_change("a new file c.txt:", cx);
    drop(client);
    app.wait_for_change("Claude Code no longer asks about c.txt:", cx);
    assert!(!app.shows("change-accept", cx) && app.shows("change-copy", cx));
}

// Breaks (bug): Show Changes pressed before the draw that takes it away asks anew about a change
// whose question is over.
#[gpui_kit::test]
fn a_press_before_the_draw_asks_nothing_anew(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    ask(&mut client, 1, &folder.join("a.txt"), "one\n");
    app.wait_for_change("a.txt", cx);
    app.type_x(cx);
    let change = app.change(cx).unwrap();
    let (x, y, width, height) = app.rect("change-show", cx);
    let position = gpui_kit::point(gpui_kit::px(x + width / 2.), gpui_kit::px(y + height / 2.));
    let button = gpui_kit::MouseButton::Left;
    let down = gpui_kit::MouseDownEvent { button, position, click_count: 1, ..Default::default() };
    let up = gpui_kit::MouseUpEvent { button, position, click_count: 1, ..Default::default() };
    cx.update_window(app.window.into(), |_, window, cx| {
        change.update(cx, |change, cx| change.end_question(cx));
        window.dispatch_event(gpui_kit::PlatformInput::MouseDown(down), cx);
        window.dispatch_event(gpui_kit::PlatformInput::MouseUp(up), cx);
    })
    .unwrap();
    app.let_pass(SOON + LATER, cx);
    assert!(app.change_lead(cx).contains("no longer asks"), "{}", app.change_lead(cx));
    assert!(!app.shows("change-accept", cx));
}

// Breaks (bug): a second round of edits is not what is accepted, or an Accept Anyway pressed for one text holds for the next.
#[gpui_kit::test]
fn each_round_of_edits_is_asked_about_anew(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut client) = chatting(cx);
    let path = folder.join("a.txt");
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\ntwo\n", cx);
    app.type_key("z", Some("z"), cx);
    ask(&mut client, 1, &path, "one\n");
    app.wait_until("the tab", cx, |app, cx| app.change_tab(cx).is_some());
    let id = app.change_tab(cx).unwrap();
    app.click(id, cx);
    app.wait_for_change("a change of a.txt:", cx);
    for _ in 0..2 {
        app.type_x(cx);
        app.click("change-show", cx);
        app.wait_for_change("a change of a.txt:", cx);
        app.let_pass(SOON + LATER, cx);
        app.click("change-accept", cx);
        app.wait_for_change("a.txt has unsaved text in its tab:", cx);
    }
    app.let_pass(SOON + LATER, cx);
    app.click("change-accept", cx);
    assert_eq!(answer(&mut client), (1, accepted("xxone\n")));
}
