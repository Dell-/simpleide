//! Going back on each side of the page of keyboard shortcuts, and what ends with the project's side.

use std::fs;

use ::frame::test_support::Origin;
use gpui_kit::TestAppContext;
use workbench::signed::Answer;

use super::project_keys::{activate, lines, write_keys};
use super::settings_change::HEAD;
use super::settings_project::{EVERY, GLOBAL_SIDE, PROJECT_SIDE, Sides};
use super::shortcuts::TEXTS;
use super::*;

const PROJECT_ROW: &str = "settings-row-open-project";
const FOLDER_ROW: &str = "settings-row-open-folder";
const CLOSE_ROW: &str = "settings-row-close-tab";
const BOXES: &str = "Keys in a box can be changed.";
const UNDONE_HERE: &str = "The last change in project is undone.";

impl Sides {
    fn arrow(&self, row: &'static str, cx: &mut TestAppContext) -> String {
        let window = self.kept.page.app.window.into();
        cx.update_window(window, |_, window, _| {
            window.within(row).find("settings-reset").label().unwrap_or_default().to_owned()
        })
        .unwrap()
    }

    /// `.side/keys` with its lines in a fixed order.
    fn sorted_lines(&self, cx: &mut TestAppContext) -> Vec<String> {
        let mut lines = self.project_lines(cx).expect("a file");
        lines.sort();
        lines
    }

    fn line(&self, name: &str, cx: &mut TestAppContext) -> String {
        self.kept.page.app.line(name, cx)
    }

    fn said(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.kept.page.said(cx)
    }

    fn undo(&self, cx: &mut TestAppContext) {
        self.kept.page.app.clicked("settings-undo", cx);
    }

    fn offers_undo(&self, cx: &mut TestAppContext) -> bool {
        self.kept.page.controls(cx).contains(&"Undo".to_owned())
    }

    /// The project's folder is renamed outside and the window is told.
    fn lose_folder(&self, cx: &mut TestAppContext) -> PathBuf {
        let moved = self.folder.with_file_name("moved");
        fs::rename(&self.folder, &moved).unwrap();
        let app = &self.kept.page.app;
        let ports = app.ports(cx);
        cx.update(|cx| ports.folder_gone.report(cx));
        app.settle_layout(cx);
        moved
    }
}

const WITHOUT_PROJECT: [&str; 3] = ["Global | on", "Project | Project: no project is open", EVERY];

// Break (bug): a reset on Project goes to the default, or to no key, or writes the user's file; a move made there is
// not told as the project's, and its Undo writes the other side.
#[gpui_kit::test]
fn a_reset_on_project_gives_the_global_keys_back(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "linux.close-tab = f7\n", "linux.close-tab = f6\n");
    let page = &sides.kept.page;
    sides.choose(PROJECT_SIDE, cx);
    assert_eq!(sides.arrow(CLOSE_ROW, cx), "Reset to Global: F7");
    page.click_in(CLOSE_ROW, "settings-reset", cx);
    assert_eq!(sides.said(cx), ["“Close the tab” is F7 again in project."]);
    assert_eq!(sides.project_lines(cx), Some(Vec::new()));
    assert_eq!(sides.kept.file_lines(cx), ["linux.close-tab = f7"]);

    page.click_cell(PROJECT_ROW, cx);
    page.press("ctrl-o", cx);
    assert_eq!(
        page.row(cx)[2],
        "Ctrl+O is the key of “Open Folder…”, which works in the same place. If you move it here, in project, “Open \
         Folder…” has no key."
    );
    page.app.press_enter(cx);
    page.app.frame(cx);
    assert_eq!(sides.said(cx), ["Ctrl+O moved from “Open Folder…” to “Open Project…” in project."]);
    let moved = ["linux.open-folder = ", "linux.open-project = ctrl-o"];
    assert_eq!(sides.sorted_lines(cx), moved);
    let folder = "Open Folder… | No key | Default: Ctrl+O | Ctrl+O is “Open Project…” in project";
    assert_eq!(sides.line("Open Folder…", cx), folder);

    page.click_in(FOLDER_ROW, "settings-reset", cx);
    assert_eq!(sides.said(cx), ["“Open Folder…” is Ctrl+O again. “Open Project…” has no key now in project."]);
    assert_eq!(sides.sorted_lines(cx), ["linux.open-project = "]);
    sides.undo(cx);
    assert_eq!(sides.said(cx), [UNDONE_HERE]);
    assert_eq!(sides.sorted_lines(cx), moved);
    assert_eq!(sides.kept.file_lines(cx), ["linux.close-tab = f7"]);
}

// Break (bug): Undo writes the side that is shown, not the side of the change, or switching ends it.
#[gpui_kit::test]
fn undo_takes_back_the_change_on_its_own_side(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "linux.close-tab = f7\n", "");
    sides.choose(PROJECT_SIDE, cx);
    sides.give(PROJECT_ROW, "f9", cx);
    assert_eq!(sides.said(cx), ["“Open Project…” is now F9 in project."]);

    sides.choose(GLOBAL_SIDE, cx);
    sides.undo(cx);

    assert_eq!(sides.said(cx), [UNDONE_HERE]);
    assert_eq!(sides.project_lines(cx), Some(Vec::new()));
    assert_eq!(sides.kept.file_lines(cx), ["linux.close-tab = f7"]);
}

// Break (bug): in the moment between the folder and the side the page counts Global's changes on an empty project, so
// Show Changed goes off by itself.
#[gpui_kit::test]
fn show_changed_stays_on_when_the_folder_goes(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "linux.open-project = f9\n", "linux.close-tab = f6\n");
    sides.choose(PROJECT_SIDE, cx);
    sides.kept.page.app.clicked("settings-show-changed", cx);
    assert_eq!(sides.kept.page.controls(cx)[0], "Show Changed (1) | on");
    sides.lose_folder(cx);
    assert_eq!(sides.kept.page.controls(cx)[0], "Show Changed (1) | on");
}

// Break (bug): a colleague's lines or the user's file go with the project's reset, or the question speaks of the
// other side.
#[gpui_kit::test]
fn reset_all_and_show_changed_speak_of_the_shown_side(cx: &mut TestAppContext) {
    const PROJECT: &str = "linux.close-tab = f6\nmacos.close-tab = f9\nlinux.split-right = \n";
    let sides = Sides::open(cx, TEXTS, "linux.open-project = f9\n", PROJECT);
    let page = &sides.kept.page;
    assert_eq!(page.controls(cx), ["Show Changed (1)", "Reset All to Defaults…"]);
    page.reset_all(cx);
    assert_eq!(
        page.question(cx),
        [
            "Reset all global shortcuts to the defaults?",
            "Open Project… | F9 → Ctrl+R",
            "The 2 shortcuts of the project project stay.",
            "Reset 1 Shortcut",
            "Cancel",
        ]
    );
    page.press("escape", cx);

    sides.choose(PROJECT_SIDE, cx);
    assert_eq!(page.controls(cx), ["Show Changed (2)", "Reset All to Global…"]);
    page.reset_all(cx);
    assert_eq!(
        page.question(cx),
        [
            "Reset all shortcuts of project to the global keys?",
            "Close the tab | F6 → Ctrl+W, Ctrl+F4",
            "Split right | no key → Ctrl+\\",
            "The global keys stay as they are.",
            "Reset 2 Shortcuts",
            "Cancel",
        ]
    );
    page.app.clicked("settings-reset-yes", cx);
    assert_eq!(sides.said(cx), ["2 shortcuts are reset in project."]);
    assert_eq!(sides.project_lines(cx), Some(vec!["macos.close-tab = f9".to_owned()]));
    assert_eq!(sides.kept.file_lines(cx), ["linux.open-project = f9"]);
    assert_eq!(
        page.controls(cx),
        [
            "Show Changed (0) | Show Changed: nothing is changed",
            "Reset All to Global… | Reset All to Global: nothing \
          is changed",
            "Undo"
        ]
    );
}

// Break (bug): a key pressed on one side is saved into the other after the switch.
#[gpui_kit::test]
fn switching_sides_closes_the_open_row_unchanged(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    let page = &sides.kept.page;
    for (from, to) in [(GLOBAL_SIDE, PROJECT_SIDE), (PROJECT_SIDE, GLOBAL_SIDE)] {
        sides.choose(from, cx);
        page.click_cell(PROJECT_ROW, cx);
        page.press("f9", cx);
        sides.choose(to, cx);
        assert_eq!(page.row(cx), Vec::<String>::new(), "{from}");
        assert_eq!(sides.kept.file_lines(cx), Vec::<String>::new(), "{from}");
        assert_eq!(sides.project_lines(cx), None, "{from}");
    }
}

// A case is a test of its own: two windows in one app would share the keys in force.
fn the_folder_goes_under_an_open_row(cx: &mut TestAppContext, pressed: Option<&str>) {
    let sides = Sides::open(cx, TEXTS, "", "linux.close-tab = f6\n");
    let page = &sides.kept.page;
    sides.choose(PROJECT_SIDE, cx);
    page.click_cell(PROJECT_ROW, cx);
    if let Some(key) = pressed {
        page.press(key, cx);
    }

    let moved = sides.lose_folder(cx);

    assert_eq!(sides.side(cx), WITHOUT_PROJECT);
    assert_eq!(page.row(cx), Vec::<String>::new());
    assert_eq!(sides.kept.file_lines(cx), Vec::<String>::new());
    assert_eq!(lines(&moved), ["linux.close-tab = f6"]);
}

// Break (bug): a key meant for the project lands in the user's file or in another project, or is told as saved. The
// next one too.
#[gpui_kit::test]
fn when_the_folder_goes_with_a_key_pressed_the_page_returns_to_global(cx: &mut TestAppContext) {
    the_folder_goes_under_an_open_row(cx, Some("f9"));
}

#[gpui_kit::test]
fn when_the_folder_goes_with_a_key_awaited_the_page_returns_to_global(cx: &mut TestAppContext) {
    the_folder_goes_under_an_open_row(cx, None);
}

// Break (bug): the next folder's file gets what was pressed for the last one.
#[gpui_kit::test]
fn another_folder_is_shown_on_global(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    let page = &sides.kept.page;
    let other = sides.folder.with_file_name("other");
    fs::create_dir_all(&other).unwrap();
    sides.choose(PROJECT_SIDE, cx);
    page.click_cell(PROJECT_ROW, cx);
    page.press("f9", cx);

    cx.update(|cx| page.app.app.update(cx, |app, cx| app.open_checked(other.clone(), Origin::ByUser, cx)));
    page.app.settle_layout(cx);

    assert_eq!(sides.side(cx), ["Global | on", "Project: other", EVERY]);
    assert_eq!(page.row(cx), Vec::<String>::new());
    assert!(!other.join(".side/keys").exists());
}

// Break (bug): Undo of a project's change outlives the project.
#[gpui_kit::test]
fn undo_of_a_project_change_goes_with_the_folder(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    sides.choose(PROJECT_SIDE, cx);
    sides.give(PROJECT_ROW, "f9", cx);
    assert!(sides.offers_undo(cx));
    sides.choose(GLOBAL_SIDE, cx);

    let moved = sides.lose_folder(cx);

    assert!(!sides.offers_undo(cx));
    assert_eq!(sides.said(cx), ["Keys in a box can be changed."]);
    assert_eq!(lines(&moved), ["linux.open-project = f9"]);
    assert_eq!(sides.kept.file_lines(cx), Vec::<String>::new());
}

// Break (bug): the question stays and its answer acts on Global.
#[gpui_kit::test]
fn the_question_of_reset_all_closes_with_its_folder(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "linux.open-project = f9\n", "linux.close-tab = f6\n");
    let page = &sides.kept.page;
    sides.choose(PROJECT_SIDE, cx);
    page.reset_all(cx);

    let moved = sides.lose_folder(cx);

    assert_eq!(page.question(cx), Vec::<String>::new());
    assert_eq!(sides.side(cx), WITHOUT_PROJECT);
    assert_eq!(sides.kept.file_lines(cx), ["linux.open-project = f9"]);
    assert_eq!(lines(&moved), ["linux.close-tab = f6"]);
}

/// When the arrived file is found, as seen from the change of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Made {
    /// The change still waits for the answer.
    Waiting,
    Saved,
}

// A case is a test of its own: two windows in one app would share the keys in force.
fn an_answer_ends_the_undo_of_a_project_change(cx: &mut TestAppContext, answer: &'static str, made: Made) {
    let sides = Sides::open(cx, TEXTS, "", "linux.open-folder = f9\n");
    let app = &sides.kept.page.app;
    sides.choose(PROJECT_SIDE, cx);
    if made == Made::Waiting {
        write_keys(&sides.folder, "linux.open-folder = f10\n");
    }
    sides.give(PROJECT_ROW, "f12", cx);
    if made == Made::Saved {
        write_keys(&sides.folder, "linux.open-folder = f10\n");
        activate(app, cx);
    }
    assert!(sides.offers_undo(cx), "before the answer");

    app.press_button(answer, cx);

    assert!(!sides.offers_undo(cx));
    assert_eq!(sides.said(cx), [BOXES]);
    assert_eq!(lines(&sides.folder), ["linux.open-folder = f10"]);
}

// Break (bug): Undo of a project's change writes over what the user accepted or refused, or the bottom line goes on
// saying that a dropped change is in force. The next three too.
#[gpui_kit::test]
fn use_ends_the_undo_of_a_waiting_project_change(cx: &mut TestAppContext) {
    an_answer_ends_the_undo_of_a_project_change(cx, "arrived-use", Made::Waiting);
}

#[gpui_kit::test]
fn use_ends_the_undo_of_a_saved_project_change(cx: &mut TestAppContext) {
    an_answer_ends_the_undo_of_a_project_change(cx, "arrived-use", Made::Saved);
}

#[gpui_kit::test]
fn stay_ends_the_undo_of_a_waiting_project_change(cx: &mut TestAppContext) {
    an_answer_ends_the_undo_of_a_project_change(cx, "arrived-stay", Made::Waiting);
}

#[gpui_kit::test]
fn stay_ends_the_undo_of_a_saved_project_change(cx: &mut TestAppContext) {
    an_answer_ends_the_undo_of_a_project_change(cx, "arrived-stay", Made::Saved);
}

fn an_answer_leaves_the_undo_of_a_global_change(cx: &mut TestAppContext, answer: &'static str) {
    let sides = Sides::open(cx, TEXTS, "", "linux.open-folder = f9\n");
    write_keys(&sides.folder, "linux.open-folder = f10\n");
    // The read after this write finds what arrived.
    sides.give(CLOSE_ROW, "f7", cx);

    sides.kept.page.app.press_button(answer, cx);

    assert!(sides.offers_undo(cx));
    assert_eq!(sides.said(cx), ["“Close the tab” is now F7, Ctrl+F4."]);
}

// Break (bug): the user's own file loses its Undo, or its message, with the project's.
#[gpui_kit::test]
fn use_leaves_the_undo_of_a_global_change(cx: &mut TestAppContext) {
    an_answer_leaves_the_undo_of_a_global_change(cx, "arrived-use");
}

#[gpui_kit::test]
fn stay_leaves_the_undo_of_a_global_change(cx: &mut TestAppContext) {
    an_answer_leaves_the_undo_of_a_global_change(cx, "arrived-stay");
}

// Break (bug): another window refused the file, and the question asked again here leaves an Undo that replaces it
// with one line.
#[gpui_kit::test]
fn a_stay_in_the_question_asked_again_ends_the_undo_of_a_project_change(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    let app = &sides.kept.page.app;
    sides.choose(PROJECT_SIDE, cx);
    sides.give(PROJECT_ROW, "f12", cx);
    write_keys(&sides.folder, "linux.open-folder = f10\n");
    answer_side(&sides.state, &sides.folder, Answer::Defaults);
    assert!(sides.offers_undo(cx), "before the answer");

    cx.update(|cx| app.app.update(cx, |app, cx| app.ask_refused(|_, _| {}, cx)));
    app.settle_layout(cx);
    app.press_button("arrived-stay", cx);

    assert!(!sides.offers_undo(cx));
    assert_eq!(sides.said(cx), [BOXES]);
    assert_eq!(lines(&sides.folder), ["linux.open-folder = f10"]);
}

// Break (bug): another window answered, and an activation here leaves an Undo that writes over what was answered for.
#[gpui_kit::test]
fn an_activation_that_finds_another_windows_answer_ends_the_undo(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "linux.open-folder = f9\n");
    let app = &sides.kept.page.app;
    sides.choose(PROJECT_SIDE, cx);
    for (round, answer) in [(10, Answer::Accept), (11, Answer::Defaults)] {
        sides.give(PROJECT_ROW, "f12", cx);
        activate(app, cx);
        assert!(sides.offers_undo(cx), "{answer:?}: nothing came from outside");

        write_keys(&sides.folder, &format!("linux.open-folder = f{round}\n"));
        answer_side(&sides.state, &sides.folder, answer);
        activate(app, cx);

        assert!(!sides.offers_undo(cx), "{answer:?}");
        assert_eq!(sides.said(cx), [BOXES], "{answer:?}");
    }
}

// Break (bug): the other window refused the file, this one's look finds that, and the Undo still replaces it. The
// change left no project key, so the read after the look finds the keys as they were.
#[gpui_kit::test]
fn a_look_that_finds_the_keys_refused_ends_the_undo(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "linux.open-folder = f9\n");
    let app = &sides.kept.page.app;
    sides.choose(PROJECT_SIDE, cx);
    sides.kept.page.click_in(FOLDER_ROW, "settings-reset", cx);
    assert_eq!(sides.project_lines(cx), Some(Vec::new()), "the reset is saved");
    write_keys(&sides.folder, "linux.open-folder = f10\n");
    answer_side(&sides.state, &sides.folder, Answer::Defaults);
    assert!(sides.offers_undo(cx), "before the look");

    let side_files = app.ports(cx).side_files;
    cx.update(|cx| side_files.arrived(cx));
    app.settle_layout(cx);

    assert!(!sides.offers_undo(cx));
    assert_eq!(sides.said(cx), [BOXES]);
    assert_eq!(lines(&sides.folder), ["linux.open-folder = f10"]);
}

/// A keys file with one line that no key can be read from, so that the project's keys do not act.
const ONE_BAD_LINE: &str = "linux.open-folder = f9\nlinux.next-tab = nonsense\nlinux.close-tab = f7\n";

/// Gives "Open Folder" F12 on Project and takes it back: the message and its Undo must stand until then.
fn change_and_undo(sides: &Sides, cx: &mut TestAppContext) {
    sides.choose(PROJECT_SIDE, cx);
    sides.give(FOLDER_ROW, "f12", cx);
    cx.run_until_parked();

    assert!(sides.offers_undo(cx));
    assert_ne!(sides.said(cx), [BOXES]);
    sides.undo(cx);
}

// Break (bug): the read after this window's own write finds the good lines of the file and takes them for another
// window's answer.
#[gpui_kit::test]
fn the_first_change_over_a_bad_line_keeps_its_undo(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", ONE_BAD_LINE);
    assert_eq!(sides.project_lines(cx).map(|lines| lines.len()), Some(3));

    change_and_undo(&sides, cx);

    let lines = sides.sorted_lines(cx);
    assert!(lines.contains(&"linux.open-folder = f9".to_owned()), "{lines:?}");
    assert!(lines.contains(&"linux.close-tab = f7".to_owned()), "{lines:?}");
}

// Break (bug): the same for a file read through a link, whose other keys the write leaves out.
#[cfg(unix)]
#[gpui_kit::test]
fn the_first_change_over_a_linked_file_keeps_its_undo(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    let target = sides.folder.with_file_name("elsewhere");
    fs::write(&target, format!("{HEAD}linux.open-folder = f9\nlinux.close-tab = f7\n")).unwrap();
    fs::create_dir(sides.folder.join(".side")).unwrap();
    std::os::unix::fs::symlink(&target, sides.folder.join(".side/keys")).unwrap();
    answer_side(&sides.state, &sides.folder, Answer::Accept);
    activate(&sides.kept.page.app, cx);

    change_and_undo(&sides, cx);
}

// Break (bug): another window refused the file, and an activation here leaves an Undo that replaces it. This window's
// change left no project key, which is also what a refused and an unreadable file give.
#[gpui_kit::test]
fn an_activation_that_finds_the_keys_refused_ends_the_undo(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    let app = &sides.kept.page.app;
    assert_eq!(sides.project_lines(cx), None);
    sides.choose(PROJECT_SIDE, cx);
    for pulled in ["linux.open-folder = f10\n", "<<<<<<< HEAD\n"] {
        sides.give(PROJECT_ROW, "f12", cx);
        sides.kept.page.click_in(PROJECT_ROW, "settings-reset", cx);
        assert_eq!(sides.project_lines(cx), Some(Vec::new()), "{pulled}: no project key is left");
        write_keys(&sides.folder, pulled);
        answer_side(&sides.state, &sides.folder, Answer::Defaults);
        assert!(sides.offers_undo(cx), "{pulled}: before the activation");

        activate(app, cx);

        assert!(!sides.offers_undo(cx), "{pulled}");
        assert_eq!(sides.said(cx), [BOXES], "{pulled}");
    }
}
