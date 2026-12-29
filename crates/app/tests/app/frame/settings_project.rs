//! Global and Project on the page of keyboard shortcuts: the switch, and what each side shows and changes.

use std::fs;

use ::frame::test_support::settings_side;
use gpui_kit::{Hsla, MouseButton, TestAppContext, VisualTestContext, point, px, rgb};
use workbench::shortcuts::System;
use workbench::signed::Answer;

use super::process_init::{init_on_once, window_only};
use super::settings_change::{HEAD, Kept, enter};
use super::shortcuts::{TEXTS, WITH_PROBE, press};
use super::*;

const PROBE: &str = "settings-row-probe-window";
pub(super) const GLOBAL_SIDE: &str = "settings-side-global";
pub(super) const PROJECT_SIDE: &str = "settings-side-project";
pub(super) const EVERY: &str = "Used in every project, unless the project has a key of its own.";
const ONLY: &str = "Only in project, before the global keys. Kept in its .side/keys for everyone who uses the \
                    project on Linux.";
const ONLY_NARROW: &str = "Only in project, on Linux. Shared in its .side/keys.";

/// A window on the folder `project`, Settings open; its `.side/keys` holds `project` and is known, where it is not
/// empty.
pub(super) struct Sides {
    pub(super) kept: Kept,
    pub(super) folder: PathBuf,
    /// The app's own folder under HOME, where the answers about `.side` are kept.
    pub(super) state: PathBuf,
}

impl Sides {
    pub(super) fn open(
        cx: &mut TestAppContext,
        parts: &'static [contract::Component],
        global: &str,
        project: &str,
    ) -> Self {
        let keys = [("keys", project, Answer::Accept)];
        Self::open_with(cx, parts, global, if project.is_empty() { &[] } else { &keys })
    }

    /// `files`: the files of `.side` at the opening, each with what the user answered about it.
    pub(super) fn open_with(
        cx: &mut TestAppContext,
        parts: &'static [contract::Component],
        global: &str,
        files: &[(&str, &str, Answer)],
    ) -> Self {
        let (mut folder, mut app_home) = (PathBuf::new(), PathBuf::new());
        let kept = Kept::open_in(cx, parts, global, "project", |state, at| {
            folder = at.to_path_buf();
            app_home = state.join(".simple-ide");
            for (name, lines, answer) in files {
                fs::create_dir_all(at.join(".side")).unwrap();
                fs::write(at.join(".side").join(name), format!("{HEAD}{lines}")).unwrap();
                // Each answer covers only what arrived since the one before.
                answer_side(&app_home, at, *answer);
            }
        });
        let sides = Sides { kept, folder, state: app_home };
        sides.kept.page.app.wait_until("the Project side", cx, |app, cx| side(app, cx)[1] == "Project: project");
        sides
    }

    /// The lines of `.side/keys`; `None`: there is no file.
    pub(super) fn project_lines(&self, cx: &mut TestAppContext) -> Option<Vec<String>> {
        cx.run_until_parked();
        let text = fs::read_to_string(self.folder.join(".side/keys")).ok()?;
        Some(text.strip_prefix(HEAD).unwrap_or(&text).lines().map(str::to_owned).collect())
    }

    pub(super) fn side(&self, cx: &mut TestAppContext) -> Vec<String> {
        side(&self.kept.page.app, cx)
    }

    pub(super) fn choose(&self, id: &'static str, cx: &mut TestAppContext) {
        self.kept.page.app.clicked(id, cx);
    }

    pub(super) fn give(&self, row: &'static str, key: &str, cx: &mut TestAppContext) {
        let page = &self.kept.page;
        page.click_cell(row, cx);
        page.press(key, cx);
        enter(page, cx);
    }
}

fn side(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    cx.update_window(app.window.into(), |_, window, cx| settings_side(window, cx)).unwrap()
}

// Break (bug): a change lands in a shared project by accident: Project can be chosen without one, or the page does not
// open on Global.
#[gpui_kit::test]
fn the_page_opens_on_global_and_names_the_open_project(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    let page = &sides.kept.page;
    let global = ["Global | on", "Project: project", EVERY];
    assert_eq!(sides.side(cx), global);
    sides.choose(PROJECT_SIDE, cx);
    assert_eq!(sides.side(cx), ["Global", "Project: project | on", ONLY]);
    page.app.resize(991., 800., cx);
    assert_eq!(sides.side(cx)[2], ONLY_NARROW);
    page.app.resize(992., 800., cx);
    assert_eq!(sides.side(cx)[2], ONLY);
    page.app.resize(1280., 800., cx);

    page.app.clicked("settings-close", cx);
    page.settings(cx);
    assert_eq!(sides.side(cx), global);
}

#[gpui_kit::test]
fn without_a_folder_project_is_off_with_its_reason(cx: &mut TestAppContext) {
    let _home = init_on_once(cx, TEXTS, System::Linux);
    let app = window_only(cx, None);
    cx.update_window(app.window.into(), |_, window, cx| ::frame::test_support::open_settings(window, cx)).unwrap();
    app.frame(cx);
    let off = ["Global | on", "Project | Project: no project is open", EVERY];
    assert_eq!(side(&app, cx), off);
    app.clicked(PROJECT_SIDE, cx);
    assert_eq!(side(&app, cx), off);
}

// Break (bug): a save writes the file of the other side, or the project's key does not act.
#[gpui_kit::test]
fn a_save_writes_the_file_of_the_shown_side(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, WITH_PROBE, "", "");
    let page = &sides.kept.page;
    page.app.typed("a row", cx);

    sides.choose(PROJECT_SIDE, cx);
    sides.give(PROBE, "f9", cx);
    assert_eq!(sides.project_lines(cx), Some(vec!["linux.probe-window = f9, f8".to_owned()]));
    assert_eq!(sides.kept.file_lines(cx), Vec::<String>::new(), "the user's file is left");
    assert!(page.app.line("A row", cx).starts_with("A row | F9, F8 |"), "the project side shows its key");

    sides.choose(GLOBAL_SIDE, cx);
    assert!(page.app.line("A row", cx).starts_with("A row | F7, F8 |"), "Global shows its own");
    sides.give(PROBE, "f6", cx);
    assert_eq!(sides.kept.file_lines(cx), ["linux.probe-window = f6, f8"]);
    assert_eq!(sides.project_lines(cx), Some(vec!["linux.probe-window = f9, f8".to_owned()]));

    page.press("escape escape", cx);
    assert!(!page.is_open(cx));
    assert_eq!(press(&page.app, "f9", cx), ["window"], "the project's key acts");
}

// Break (bug): a covered global row is shown as its own, a change of the other side is marked as one of this side, or
// a key that the project gives to another row goes untold.
#[gpui_kit::test]
fn each_side_marks_its_own_changes_and_says_what_the_other_has(cx: &mut TestAppContext) {
    const GLOBAL: &str = "linux.open-project = f9\nlinux.close-tab = f7\n";
    const PROJECT: &str = "linux.open-folder = f8\nlinux.close-tab = f6\nlinux.next-tab = ctrl-pageup\n\
                           linux.split-right = \n";
    let sides = Sides::open(cx, TEXTS, GLOBAL, PROJECT);
    let app = &sides.kept.page.app;
    // The row's line, and whether it has the bar and the reset arrow.
    let row = |name: &str, id: &'static str, cx: &mut TestAppContext| {
        let marks = ["settings-changed", "settings-reset"].map(|mark| app.placed(&[id.into(), mark.into()], cx));
        (app.line(name, cx), marks.map(|mark| mark.is_some()))
    };
    let rows = [
        ("Open Project…", "settings-row-open-project"),
        ("Open Folder…", "settings-row-open-folder"),
        ("Close the tab", "settings-row-close-tab"),
        ("Next tab", "settings-row-next-tab"),
        ("Previous tab", "settings-row-previous-tab"),
        ("Split right", "settings-row-split-right"),
    ];
    let shown = |cx: &mut TestAppContext| rows.map(|(name, id)| row(name, id, cx));
    let said = |lines: [(&str, bool); 6]| lines.map(|(line, marked)| (line.to_owned(), [marked; 2]));

    assert_eq!(
        shown(cx),
        said([
            ("Open Project… | F9 | Default: Ctrl+R", true),
            ("Open Folder… | Ctrl+O | project uses F8", false),
            ("Close the tab | F7 | Default: Ctrl+W, Ctrl+F4 | project uses F6", true),
            ("Next tab | Ctrl+Page Down | project uses Ctrl+Page Up", false),
            ("Previous tab | Ctrl+Page Up | Ctrl+Page Up is “Next tab” in project", false),
            ("Split right | Ctrl+\\ | project uses no key", false),
        ])
    );
    sides.choose(PROJECT_SIDE, cx);
    assert_eq!(
        shown(cx),
        said([
            ("Open Project… | F9 | Changed in Global", false),
            ("Open Folder… | F8 | Default: Ctrl+O", true),
            ("Close the tab | F6 | Global: F7", true),
            ("Next tab | Ctrl+Page Up | Default: Ctrl+Page Down", true),
            ("Previous tab | No key | Default: Ctrl+Page Up | Ctrl+Page Up is “Next tab” in project", true),
            ("Split right | No key | Default: Ctrl+\\", true),
        ])
    );
}

/// The fill and the border that show on `id`: the topmost of each that is not clear.
fn painted(app: &Fixture, id: &'static str, cx: &mut TestAppContext) -> (Option<Hsla>, Option<Hsla>) {
    let bounds = app.placed(&[id.into()], cx).expect("drawn");
    cx.update_window(app.window.into(), |_, window, _| {
        let bounds = bounds.scale(window.scale_factor());
        let quads = window.painted_quads();
        let own = || quads.iter().rev().filter(|quad| quad.bounds == bounds);
        let fill = own().filter_map(|quad| quad.background.as_solid()).find(|fill| fill.a > 0.);
        (fill, own().map(|quad| quad.border_color).find(|border| border.a > 0.))
    })
    .unwrap()
}

// Break (bug): right after the click that chooses it, a button does not look chosen.
#[gpui_kit::test]
fn a_chosen_button_keeps_its_look_under_the_pointer(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "linux.open-project = f9\n", "");
    let app = &sides.kept.page.app;
    let chosen = (Some(Hsla::from(rgb(theme::LIST_ACTIVE))), Some(Hsla::from(rgb(theme::ACCENT))));
    for id in [PROJECT_SIDE, GLOBAL_SIDE, "settings-show-changed"] {
        sides.choose(id, cx);
        let at = app.placed(&[id.into()], cx).expect("drawn").center();
        let mut pointer = VisualTestContext::from_window(app.window.into(), cx);
        pointer.simulate_mouse_move(at, None, Default::default());
        app.frame(cx);
        assert_eq!(painted(app, id, cx), chosen, "{id} under the pointer");
        let mut pointer = VisualTestContext::from_window(app.window.into(), cx);
        pointer.simulate_mouse_down(at, MouseButton::Left, Default::default());
        app.frame(cx);
        assert_eq!(painted(app, id, cx), chosen, "{id} while pressed");
        // Let go beside it: a click would toggle Show Changed back.
        let mut pointer = VisualTestContext::from_window(app.window.into(), cx);
        pointer.simulate_mouse_up(point(px(1.), px(1.)), MouseButton::Left, Default::default());
        app.frame(cx);
    }
}

// Break (bug): "Global" is cut to make room for the name of the project.
#[gpui_kit::test]
fn only_the_projects_button_gives_room_to_a_long_folder_name(cx: &mut TestAppContext) {
    let kept = Kept::open_in(cx, TEXTS, "", "a-website-of-a-project-with-a-very-long-name-47", |_, _| {});
    let app = &kept.page.app;
    for width in [1280., 640.] {
        app.resize(width, 400., cx);
        let [global, project, show_changed] =
            [GLOBAL_SIDE, PROJECT_SIDE, "settings-show-changed"].map(|id| app.placed(&[id.into()], cx).expect("drawn"));
        assert!(global.size.width >= px(60.), "{width}: Global is {global:?}");
        assert!(project.right() <= show_changed.left(), "{width}: {project:?} and {show_changed:?}");
    }
}
