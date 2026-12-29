//! From 1 MiB the tab is there at once, with the loading bar until the text shows.

use contract::Opening;
use gpui_kit::{point, px};

use super::*;
use crate::frame::layout_keep::ALL;
use crate::scratch_env::scratch;

const MIB: usize = 1024 * 1024;

/// `bytes` of 64-byte lines, each starting with its number.
fn lines_of(bytes: usize) -> String {
    let mut text: String = (1..=bytes.div_ceil(64)).map(|line| format!("{line:<63}\n")).collect();
    text.truncate(bytes);
    text
}

/// A folder with these files of 1 MiB.
fn big_files(names: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    for name in names {
        std::fs::write(folder.join(name), lines_of(MIB)).unwrap();
    }
    (guard, folder)
}

fn hold_opens(cx: &mut TestAppContext) -> Hold {
    cx.update(|cx| Hold::new(Step::Open, cx))
}

impl Fixture {
    fn loading(&self, cx: &mut TestAppContext) -> bool {
        self.frame(cx);
        self.shows("text-loading", cx)
    }

    fn release(&self, hold: &Hold, cx: &mut TestAppContext) {
        hold.release_one();
        cx.run_until_parked();
        self.frame(cx);
    }

    fn keep_file(&self, path: &Path, cx: &mut TestAppContext) {
        self.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    }
}

// Breaks (bug): no tab or no bar while a file is read, a bar for a small file or a picture, a bar that stays.
#[gpui_kit::test]
fn a_file_of_1_mib_or_more_has_its_tab_and_the_loading_bar_until_its_text_shows(cx: &mut TestAppContext) {
    let mut picture = b"P6\n700 500\n255\n".to_vec();
    picture.resize(picture.len() + 700 * 500 * 3, 0);
    for (name, bytes, at_once) in [
        ("small.txt", lines_of(MIB - 1).into_bytes(), false),
        ("big.txt", lines_of(MIB).into_bytes(), true),
        ("p.ppm", picture, false),
    ] {
        // A folder per row: the layout kept for a folder would bring the tab of the row before back.
        let (_guard, folder) = dir();
        std::fs::write(folder.join(name), bytes).unwrap();
        let app = opened(cx, &folder);
        let hold = hold_opens(cx);
        app.keep_file(&folder.join(name), cx);
        let tabs: &[&str] = if at_once { &[name] } else { &[] };
        assert_eq!(app.tabs(cx), tabs, "{name} while it is read");
        assert_eq!(app.loading(cx), at_once, "{name}");
        if at_once {
            let (left, top, width, _) = app.panel_rect(app.panels(cx)[0].id, cx);
            let bar = app.bounds_of("text-loading", cx);
            assert_eq!((bar.origin, bar.size.width), (point(px(left), px(top + 35.)), px(width)), "under the strip");
        }
        assert_eq!(app.editor_text(cx), None);
        app.release(&hold, cx);
        app.wait_until("the tab", cx, |app, cx| app.tabs(cx) == [name] && !app.loading(cx));
        drop(hold);
    }
}

// Breaks (bug, data loss): typing or Save while the file is read changes the file or the text; another file cannot be
// opened meanwhile.
#[gpui_kit::test]
fn a_loading_tab_takes_no_text_and_no_save_and_blocks_nothing(cx: &mut TestAppContext) {
    let (_guard, folder) = big_files(&["big.txt"]);
    std::fs::write(folder.join("b.txt"), "second\n").unwrap();
    let big = folder.join("big.txt");
    let app = opened(cx, &folder);
    let hold = hold_opens(cx);
    app.keep_file(&big, cx);
    assert_eq!(app.tabs(cx), ["big.txt"]);
    // A dropped hold lets the reads that follow through.
    drop(hold_opens(cx));
    app.keep_file(&folder.join("b.txt"), cx);
    app.wait_for_editor_text("second\n", cx);
    app.select_tab("big.txt", cx);
    app.frame(cx);
    let text = std::fs::read(&big).unwrap();
    std::fs::remove_file(&big).unwrap();
    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    assert!(!big.exists(), "a tab with no text writes nothing");
    std::fs::write(&big, &text).unwrap();
    app.release(&hold, cx);
    app.wait_for_editor_text(&lines_of(MIB), cx);
    app.type_key("x", Some("x"), cx);
    assert!(app.editor_text(cx).unwrap().starts_with("x1 "), "the text has the focus once it is there");
}

// Breaks (bug, data loss): a part that saves a tab with no text yet writes an empty file where the file was deleted.
#[gpui_kit::test]
async fn a_loading_tab_refuses_a_save(cx: &mut TestAppContext) {
    let (_guard, folder) = big_files(&["big.txt"]);
    let big = folder.join("big.txt");
    let app = opened(cx, &folder);
    let _hold = hold_opens(cx);
    app.keep_file(&big, cx);
    std::fs::remove_file(&big).unwrap();
    let answer = cx.update(|cx| {
        let view = app.app.read(cx).active_view(cx).unwrap().downcast::<TextView>().unwrap();
        view.update(cx, |view, cx| view.ask_save(cx))
    });
    assert_eq!(answer.await, contract::Saved::Refused);
    assert!(!big.exists());
}

// Breaks (bug): closing a loading tab asks, or the read that ends afterwards brings it back or posts something; a file
// asked for again while the old read is in flight gets no tab.
#[gpui_kit::test]
fn a_loading_tab_closes_and_the_late_answer_leaves_nothing(cx: &mut TestAppContext) {
    let (_guard, folder) = big_files(&["big.txt"]);
    let big = folder.join("big.txt");
    let app = opened(cx, &folder);
    let hold = hold_opens(cx);
    app.keep_file(&big, cx);
    app.close_tab("big.txt", cx);
    assert_eq!((app.tab_lines(cx), app.tabs(cx).len()), (None, 0), "nothing to ask");
    app.release(&hold, cx);
    assert!(app.tabs(cx).is_empty() && app.notices(cx).is_empty());
    assert!(app.panels(cx).is_empty(), "{:?}", app.panels(cx));
    app.wait_until("the document entry to go", cx, |_, _| live_documents() == 0);

    app.keep_file(&big, cx);
    app.close_tab("big.txt", cx);
    app.keep_file(&big, cx);
    assert_eq!(app.tabs(cx), ["big.txt"]);
    assert!(app.loading(cx));
    app.release(&hold, cx);
    app.wait_for_editor_text(&lines_of(MIB), cx);
    assert_eq!(app.tabs(cx), ["big.txt"]);
}

// Breaks (bug): the loading tab of the left project shows up in the new one.
#[gpui_kit::test]
fn a_project_switch_drops_a_loading_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = big_files(&["big.txt"]);
    let (_other_guard, other) = dir();
    let app = opened(cx, &folder);
    let hold = hold_opens(cx);
    app.keep_file(&folder.join("big.txt"), cx);
    assert_eq!(app.tabs(cx), ["big.txt"]);
    app.switch_to(&other, cx);
    app.release(&hold, cx);
    assert!(app.tabs(cx).is_empty() && app.notices(cx).is_empty(), "{:?}", app.tabs(cx));
}

// Breaks (bug): a double click while the file is read makes a second tab or leaves the preview.
#[gpui_kit::test]
fn a_second_request_goes_to_the_loading_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = big_files(&["big.txt"]);
    let app = opened(cx, &folder);
    let hold = hold_opens(cx);
    app.click_file("big.txt", cx);
    assert_eq!(app.preview_labels(cx), ["big.txt"]);
    app.keep_file(&folder.join("big.txt"), cx);
    assert_eq!(app.tabs(cx), ["big.txt"]);
    assert!(app.preview_labels(cx).is_empty());
    assert_eq!(hold.arrived(), 1, "one read");
    app.release(&hold, cx);
    app.wait_for_editor_text(&lines_of(MIB), cx);
    assert_eq!(app.tabs(cx), ["big.txt"]);
}

// Breaks (bug): every click leaves one more loading tab, or the replaced one comes back when its read ends.
#[gpui_kit::test]
fn the_next_click_replaces_a_loading_preview(cx: &mut TestAppContext) {
    let (_guard, folder) = big_files(&["a.txt", "b.txt"]);
    let app = opened(cx, &folder);
    let hold = hold_opens(cx);
    app.click_file("a.txt", cx);
    app.click_file("b.txt", cx);
    assert_eq!(app.tabs(cx), ["b.txt"]);
    app.release(&hold, cx);
    app.release(&hold, cx);
    app.wait_for_editor_text(&lines_of(MIB), cx);
    assert_eq!(app.tabs(cx), ["b.txt"]);
}

// Breaks (bug): the place of a `Reveal` is lost when the tab is there before the text.
#[gpui_kit::test]
fn a_reveal_of_a_loading_file_is_applied_when_its_text_is_there(cx: &mut TestAppContext) {
    let (_guard, folder) = big_files(&["big.txt"]);
    let app = opened(cx, &folder);
    let hold = hold_opens(cx);
    app.reveal(&folder.join("big.txt"), (120, 5), Opening::Reveal, cx);
    assert!(app.loading(cx));
    app.release(&hold, cx);
    app.wait_for_cursor((119, 4), cx);
}

/// `a.txt` and `b.txt` in ordinary tabs with `a.txt` shown, and `big.log`, whose read can be refused.
fn two_tabs_and_a_refused_file(cx: &mut TestAppContext) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "a\n").unwrap();
    std::fs::write(folder.join("b.txt"), "b\n").unwrap();
    std::fs::write(folder.join("big.log"), lines_of(MIB)).unwrap();
    let app = opened(cx, &folder);
    app.keep_file(&folder.join("a.txt"), cx);
    app.keep_file(&folder.join("b.txt"), cx);
    app.wait_for_editor_text("b\n", cx);
    app.select_tab("a.txt", cx);
    app.wait_for_editor_text("a\n", cx);
    (guard, folder, app)
}

/// Holds the look at the file and the read, so that a test can take the file away once the loading tab is decided.
fn hold_a_refusal(cx: &mut TestAppContext) -> (Hold, Hold) {
    (cx.update(|cx| Hold::new(Step::Identity, cx)), hold_opens(cx))
}

impl Fixture {
    /// Takes `big.log` away once its look is taken, so that it has its loading tab and its read finds nothing.
    fn start_refused_read(&self, folder: &Path, identity: &Hold, cx: &mut TestAppContext) {
        self.wait_until("the look at the file", cx, |_, _| identity.arrived() == 1);
        std::fs::remove_file(folder.join("big.log")).unwrap();
        self.release(identity, cx);
        assert!(self.tabs(cx).contains(&"big.log".to_string()), "precondition: the loading tab");
    }

    fn end_refused_read(&self, folder: &Path, (identity, open): &(Hold, Hold), cx: &mut TestAppContext) {
        self.start_refused_read(folder, identity, cx);
        self.end_started_read(open, cx);
    }

    fn end_started_read(&self, open: &Hold, cx: &mut TestAppContext) {
        self.release(open, cx);
        self.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
        self.frame(cx);
    }

    fn assert_tabs_as_before(&self, cx: &mut TestAppContext) {
        assert_eq!(self.tabs(cx), ["a.txt", "b.txt"]);
        assert_eq!(self.active_tab(cx).as_deref(), Some("a.txt"));
    }
}

// Breaks (bug): a file that turns out to be no text takes the focus out of the tree with its loading tab, so the next
// keys edit another file.
#[gpui_kit::test]
fn a_refused_file_leaves_the_focus_in_the_tree(cx: &mut TestAppContext) {
    for gesture in ["click", "enter"] {
        let (_guard, folder, app) = two_tabs_and_a_refused_file(cx);
        app.click_file("a.txt", cx);
        let holds = hold_a_refusal(cx);
        if gesture == "click" {
            app.click_file("big.log", cx);
        } else {
            app.type_key("down", None, cx);
            app.type_key("down", None, cx);
            app.type_key("enter", None, cx);
        }
        app.end_refused_read(&folder, &holds, cx);
        app.type_key("z", Some("z"), cx);
        assert_eq!(app.editor_text(cx).as_deref(), Some("a\n"), "{gesture}: no key reaches a text");
        app.assert_tabs_as_before(cx);
    }
}

// Breaks (bug): after a refused `Reveal` or a second request the keys are in another file than before.
#[gpui_kit::test]
fn a_refused_file_gives_the_focus_back_to_the_text_it_was_in(cx: &mut TestAppContext) {
    let (_guard, folder, app) = two_tabs_and_a_refused_file(cx);
    app.click_text(cx);
    app.type_key("ctrl-home", None, cx);
    let holds = hold_a_refusal(cx);
    app.keep_file(&folder.join("big.log"), cx);
    app.end_refused_read(&folder, &holds, cx);
    app.type_key("z", Some("z"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("za\n"));
    app.assert_tabs_as_before(cx);
}

// Breaks (bug): a refused file brings back the tab shown before it over the one the user went to meanwhile, whose keys
// then go nowhere.
#[gpui_kit::test]
fn a_refused_file_leaves_the_user_in_the_tab_they_went_to(cx: &mut TestAppContext) {
    let (_guard, folder, app) = two_tabs_and_a_refused_file(cx);
    let (identity, open) = hold_a_refusal(cx);
    app.keep_file(&folder.join("big.log"), cx);
    app.start_refused_read(&folder, &identity, cx);
    app.select_tab("b.txt", cx);
    app.click_text(cx);
    app.type_key("ctrl-home", None, cx);
    app.end_started_read(&open, cx);
    app.type_key("z", Some("z"), cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("b.txt"));
    assert_eq!(app.editor_text(cx).as_deref(), Some("zb\n"));
}

// Breaks: a file refused after its read leaves the hidden Editor panel it was opened in shown; or one the user
// went on using is hidden under them.
#[gpui_kit::test]
fn a_refused_file_hides_the_panel_again_that_its_loading_tab_showed(cx: &mut TestAppContext) {
    for the_user_went_to_another_tab in [false, true] {
        let (_guard, folder, app) = two_tabs_and_a_refused_file(cx);
        app.click_text(cx);
        app.click("kind-editor", cx);
        app.frame(cx);
        assert!(!app.panel_with("a.txt", cx).shown, "precondition: the panel is hidden");
        let (identity, open) = hold_a_refusal(cx);
        app.keep_file(&folder.join("big.log"), cx);
        app.start_refused_read(&folder, &identity, cx);
        if the_user_went_to_another_tab {
            app.select_tab("b.txt", cx);
        }
        app.end_started_read(&open, cx);
        let panel = app.panel_with("a.txt", cx);
        assert_eq!(panel.shown, the_user_went_to_another_tab);
        let active = if the_user_went_to_another_tab { "b.txt" } else { "a.txt" };
        assert_eq!((panel.tabs, panel.active), (vec!["a.txt".to_string(), "b.txt".to_string()], active.to_string()));
    }
}

// Breaks (bug): a panel the user has shown, or used, since a loading file showed it hides under them as the file is
// refused.
#[gpui_kit::test]
fn a_panel_the_user_showed_or_used_stays_when_its_file_is_refused(cx: &mut TestAppContext) {
    for by in ["the icon", "the tabs", "the tree"] {
        let (_guard, folder, app) = two_tabs_and_a_refused_file(cx);
        app.click_text(cx);
        app.click("kind-editor", cx);
        app.frame(cx);
        assert!(!app.panel_with("a.txt", cx).shown, "precondition: the panel is hidden");
        let (identity, open) = hold_a_refusal(cx);
        app.keep_file(&folder.join("big.log"), cx);
        app.start_refused_read(&folder, &identity, cx);
        if by == "the icon" {
            // The first click may only move the focus into the panel.
            while app.panel_with("a.txt", cx).shown {
                app.click("kind-editor", cx);
                app.frame(cx);
            }
            app.click("kind-editor", cx);
            app.frame(cx);
            assert!(app.panel_with("a.txt", cx).shown, "precondition: shown by the user");
        } else if by == "the tabs" {
            app.select_tab("b.txt", cx);
            app.select_tab("big.log", cx);
        } else {
            for (looked, name) in ["b.txt", "big.log"].into_iter().enumerate() {
                app.keep_file(&folder.join(name), cx);
                app.wait_until("the look at the file", cx, |_, _| identity.arrived() == looked + 2);
                app.release(&identity, cx);
                assert_eq!(app.active_tab(cx).as_deref(), Some(name), "precondition: its tab is shown");
            }
        }
        app.end_started_read(&open, cx);
        assert!(app.panel_with("a.txt", cx).shown, "shown by {by}");
    }
}

// Breaks: two files opened into the hidden Editor panel and both refused, or one replaced and the other refused,
// leave it shown; or one refused after the other has its text takes that away with the panel.
#[gpui_kit::test]
fn a_panel_shown_for_two_loading_files_hides_only_when_neither_stays(cx: &mut TestAppContext) {
    use Opening::{Keep, Preview};
    for (how, refused_in_turn, shown) in [
        (Keep, [("big.log", true), ("too.log", true)], false),
        (Keep, [("too.log", true), ("big.log", true)], false),
        (Keep, [("big.log", false), ("too.log", true)], true),
        (Preview, [("big.log", false), ("too.log", true)], false),
    ] {
        let (_guard, folder, app) = two_tabs_and_a_refused_file(cx);
        std::fs::write(folder.join("too.log"), lines_of(MIB)).unwrap();
        app.click_text(cx);
        app.click("kind-editor", cx);
        app.frame(cx);
        assert!(!app.panel_with("a.txt", cx).shown, "precondition: the panel is hidden");
        let identity = cx.update(|cx| Hold::new(Step::Identity, cx));
        let mut opens = Vec::new();
        for (looked, name) in ["big.log", "too.log"].into_iter().enumerate() {
            let open = hold_opens(cx);
            app.open_file(folder.join(name).to_str().unwrap(), how, cx);
            app.wait_until("the look at the file", cx, |_, _| identity.arrived() == looked + 1);
            if refused_in_turn.contains(&(name, true)) {
                std::fs::remove_file(folder.join(name)).unwrap();
            }
            app.release(&identity, cx);
            opens.push((name, open));
        }
        for (name, refused) in refused_in_turn {
            let (_, open) = opens.iter().find(|(held, _)| *held == name).unwrap();
            app.release(open, cx);
            if refused {
                app.wait_until("the tab gone", cx, |app, cx| !app.tabs(cx).contains(&name.to_string()));
            }
        }
        app.frame(cx);
        let panel = app.panel_with("a.txt", cx);
        assert_eq!(panel.shown, shown, "{how:?} {refused_in_turn:?}");
        if !shown {
            assert_eq!((panel.tabs, panel.active.as_str()), (vec!["a.txt".into(), "b.txt".into()], "a.txt"));
        }
    }
}

// Breaks: the editor made while its tab is drawn takes the focus, and the parts drawn before still show the old one.
#[gpui_kit::test]
fn an_editor_that_takes_the_focus_as_it_is_loaded_leaves_no_part_behind(cx: &mut TestAppContext) {
    let (_guard, folder) = big_files(&["big.txt"]);
    let app = opened(cx, &folder);
    let hold = hold_opens(cx);
    app.keep_file(&folder.join("big.txt"), cx);
    assert!(app.loading(cx));
    hold.release_one();
    app.wait_undrawn("the text", cx, |a, cx| a.editor_text(cx).is_some());
    assert!(app.drawn_with_focus(cx));
}

// Breaks (bug): a binary gets a loading tab, which replaces the preview the user reads and then goes.
#[gpui_kit::test]
fn a_binary_file_of_1_mib_gets_no_tab_and_leaves_the_preview(cx: &mut TestAppContext) {
    for gesture in [Opening::Preview, Opening::Keep] {
        // A folder per row: the layout kept for a folder would bring the tabs of the row before back.
        let (_guard, folder) = dir();
        std::fs::write(folder.join("a.txt"), "a\n").unwrap();
        std::fs::write(folder.join("big.bin"), vec![0; MIB]).unwrap();
        let app = opened(cx, &folder);
        app.click_file("a.txt", cx);
        app.wait_for_editor_text("a\n", cx);
        let panels = app.panels(cx);
        let hold = hold_opens(cx);
        app.open_file(folder.join("big.bin").to_str().unwrap(), gesture, cx);
        app.wait_until("the read", cx, |_, _| hold.arrived() == 1);
        assert_eq!(app.panels(cx), panels, "{gesture:?}: nothing changes while it is read");
        app.release(&hold, cx);
        app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
        assert!(app.notices(cx)[0].starts_with("Cannot open "), "{:?}", app.notices(cx));
        assert_eq!((app.panels(cx), app.preview_labels(cx)), (panels, vec!["a.txt".to_string()]), "{gesture:?}");
        drop(hold);
    }
}

// Breaks (bug): a restored project waits for a large file with no tab, or loses its tab.
#[gpui_kit::test]
fn a_restored_large_file_has_its_tab_while_it_is_read(cx: &mut TestAppContext) {
    scratch();
    let (_guard, folder) = big_files(&["big.txt"]);
    let first = crate::frame::open_keeping(cx, ALL, Some(&folder));
    first.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    first.keep_file(&folder.join("big.txt"), cx);
    first.wait_for_editor_text(&lines_of(MIB), cx);
    first.frame(cx);

    let hold = hold_opens(cx);
    let second = crate::frame::open_keeping(cx, ALL, Some(&folder));
    second.wait_until("the kept tab", cx, |a, cx| {
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        a.all_tabs(cx).contains(&"big.txt".to_string())
    });
    assert_eq!(hold.arrived(), 1, "the file is still being read");
    second.release(&hold, cx);
    second.pass_time(1, cx);
    assert_eq!(second.all_tabs(cx), ["big.txt", "sh 1"]);
    second.select_tab("big.txt", cx);
    second.wait_for_editor_text(&lines_of(MIB), cx);
}
