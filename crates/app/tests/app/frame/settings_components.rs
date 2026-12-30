//! The page Components of Settings: a row per part of the build, what its line says, and the search.

use ::frame::test_support::{component_lines, open_settings, settings_focus, settings_side};
use component_set::Choices;
use contract::Component;
use gpui_kit::{AppContext as _, TestAppContext, px, size};
use workbench::shortcuts::System;

use super::part_rows::{HOST, ICONS, TERMINAL, TREE};
use super::part_rows::{adds, part};
use super::process_init::{init_on_once_with, window_only};
use super::support::Fixture;

pub(super) const NAV: &str = "settings-nav-page-components";

pub(super) static PARTS: &[Component] = &[TREE, HOST, ICONS, TERMINAL];

const ALWAYS_ON: &str = "The window itself and Settings are always on.";

const GREY_LINE: &str = "A switch is saved at once and acts after a restart. The window itself and Settings are always on.";

/// A window on the start screen with Settings at the page Components, started with `off` switched off.
pub(super) fn page(cx: &mut TestAppContext, parts: &'static [Component], off: &[&str]) -> (tempfile::TempDir, Fixture) {
    let home = init_on_once_with(cx, parts, &Choices::off(off), System::HERE);
    let app = window_only(cx, None);
    cx.update_window(app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
    app.frame(cx);
    app.click(NAV, cx);
    app.frame(cx);
    (home, app)
}

pub(super) fn lines(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    let lines = cx.update_window(app.window.into(), |_, window, cx| component_lines(window, cx)).unwrap();
    lines.expect("Settings is open")
}

/// What the window draws above the page, after the two buttons of the sides.
fn above(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    let side = cx.update_window(app.window.into(), |_, window, cx| settings_side(window, cx)).unwrap();
    side.into_iter().skip(2).collect()
}

// Break (bug): a part of the build has no row, the rows are not in name order, a line says something else than the
// first that applies, or the page gives no way to a part when everything is off.
#[gpui_kit::test]
fn a_row_per_part_in_name_order_with_its_line(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, PARTS, &[]);
    assert_eq!(
        lines(&app, cx),
        [
            "Background terminals | Needs Terminal",
            "File tree | Cannot run: no watcher",
            "Icons | Tree icons",
            "Terminal | Background terminals needs it",
        ]
    );
    assert_eq!(above(&app, cx), [GREY_LINE]);
}

#[gpui_kit::test]
fn with_every_part_off_the_page_still_lists_them(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, PARTS, &["icons", "terminal", "terminal-host", "tree"]);
    assert_eq!(
        lines(&app, cx),
        ["Background terminals | Off", "File tree | Off", "Icons | Off", "Terminal | Off"]
    );
}

// Break (bug): a part that is off because of another reads as switched off by the user.
#[gpui_kit::test]
fn a_part_off_with_another_names_it(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, PARTS, &["terminal"]);
    assert_eq!(lines(&app, cx)[0], "Background terminals | Off because Terminal is off");
}

// Break (bug): the search misses a name or what a part adds, keeps other rows, or says nothing when none is left.
#[gpui_kit::test]
fn the_search_keeps_the_rows_that_hold_the_text(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, PARTS, &[]);
    // The search field has the focus at the opening, the page was chosen by a click.
    app.click("settings-search", cx);
    cx.simulate_input(app.window.into(), "tree ic");
    app.frame(cx);
    assert_eq!(lines(&app, cx), ["Icons | Tree icons"]);
    cx.simulate_input(app.window.into(), "zz");
    app.frame(cx);
    assert_eq!(lines(&app, cx), ["No setting matches the search."]);
}

// Break (bug): a low window loses the sentence about what is always on.
#[gpui_kit::test]
fn a_low_window_says_under_the_rows_what_is_always_on(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, PARTS, &[]);
    cx.simulate_window_resize(app.window.into(), size(px(640.), px(400.)));
    app.frame(cx);
    assert_eq!(lines(&app, cx).last().map(String::as_str), Some(ALWAYS_ON));
    assert_eq!(above(&app, cx), Vec::<String>::new());
}

const NOT_HERE: Component = Component {
    can_run: Some(|_| {
        Err(contract::CannotRun { reason: "no helper".into(), fix: "Wait.".into(), not_on_this_system: true, said_at_start: true })
    }),
    contributes: &[adds("frame", "A shell")],
    ..part("away", "Away")
};
static WITH_NOT_HERE: &[Component] = &[NOT_HERE];

const QUIET: Component = Component {
    can_run: Some(|_| {
        Err(contract::CannotRun {
            reason: "a choice".into(),
            fix: "Wait.".into(),
            not_on_this_system: false,
            said_at_start: false,
        })
    }),
    ..NOT_HERE
};
static WITH_QUIET: &[Component] = &[QUIET];

impl Fixture {
    fn toggle(&self, id: &str, cx: &mut TestAppContext) {
        self.click(gpui_kit::SharedString::from(format!("components-row-{id}")), cx);
        self.frame(cx);
    }

    fn hit(&self, keys: &str, cx: &mut TestAppContext) {
        cx.simulate_keystrokes(self.window.into(), keys);
        self.frame(cx);
    }

    fn focused(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update_window(self.window.into(), |_, window, cx| settings_focus(window, cx)).unwrap()
    }
}

// Break (bug): an open row lacks what the part adds, needs or is needed by, two rows stay open, or a click on the open
// row does not close it.
#[gpui_kit::test]
fn a_click_opens_one_row_with_its_details(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, PARTS, &[]);
    app.toggle("terminal", cx);
    assert_eq!(
        lines(&app, cx)[3..],
        ["Terminal | On", "  Adds", "  A terminal tab", "  Needed by", "  Background terminals"]
    );
    app.toggle("terminal-host", cx);
    assert_eq!(
        lines(&app, cx),
        [
            "Background terminals | On",
            "  Adds",
            "  A host beside the window",
            "  Needs",
            "  Terminal",
            "File tree | Cannot run: no watcher",
            "Icons | Tree icons",
            "Terminal | Background terminals needs it",
        ]
    );
    app.toggle("terminal-host", cx);
    assert_eq!(lines(&app, cx).len(), 4);
}

// Break (bug): an addition to a part that is off reads as working, or a part that cannot run does not say why and what
// to do.
#[gpui_kit::test]
fn the_details_say_what_is_idle_and_why_a_part_cannot_run(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, PARTS, &[]);
    app.toggle("icons", cx);
    assert_eq!(lines(&app, cx)[2..5], ["Icons | On", "  Adds", "  Tree icons (idle: File tree is off)"]);
    app.toggle("tree", cx);
    assert_eq!(lines(&app, cx)[1..4], ["File tree | Cannot run: no watcher", "  no watcher", "  Install one."]);
}

#[gpui_kit::test]
fn a_part_this_system_does_not_have_says_so(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, WITH_NOT_HERE, &[]);
    assert_eq!(lines(&app, cx), ["Away | Cannot run on this system"]);
    app.toggle("away", cx);
    assert_eq!(
        lines(&app, cx),
        ["Away | Cannot run on this system", "  no helper", "  Wait.", "  Adds", "  A shell"]
    );
}

// Break (bug): a notice at every start about something that nobody can or wants to repair.
#[gpui_kit::test]
fn a_reason_not_said_at_the_start_is_in_settings_alone(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, WITH_QUIET, &[]);
    assert_eq!(app.shown_notices(cx).len(), 0);
    assert_eq!(lines(&app, cx), ["Away | Cannot run: a choice"]);
}

// Break (bug): the rows are not one Tab stop, a key leaves the keyboard's row where it was, Enter does not open and
// close it, or Escape closes Settings while a row is open.
#[gpui_kit::test]
fn the_keys_walk_the_rows_and_open_them(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, PARTS, &[]);
    app.click("settings-search", cx);
    app.hit("tab tab", cx);
    assert_eq!(app.focused(cx).as_deref(), Some("Background terminals"));
    for (key, at) in [("down", "File tree"), ("end", "Terminal"), ("down", "Terminal"), ("up", "Icons")] {
        app.hit(key, cx);
        assert_eq!(app.focused(cx).as_deref(), Some(at), "after {key}");
    }
    app.hit("home", cx);
    app.hit("enter", cx);
    assert_eq!(lines(&app, cx)[0], "Background terminals | On");
    app.hit("escape", cx);
    assert_eq!(lines(&app, cx)[0], "Background terminals | Needs Terminal");
    app.hit("enter", cx);
    app.hit("enter", cx);
    assert_eq!(lines(&app, cx)[0], "Background terminals | Needs Terminal");
    // A view holds all four rows, so a page reaches either end.
    for (key, at) in [("pagedown", "Terminal"), ("pageup", "Background terminals")] {
        app.hit(key, cx);
        assert_eq!(app.focused(cx).as_deref(), Some(at), "after {key}");
    }
    app.toggle("icons", cx);
    app.hit("down", cx);
    assert_eq!(app.focused(cx).as_deref(), Some("Terminal"));
}

// Break (bug): a row that the search hides stays open and comes back open.
#[gpui_kit::test]
fn a_search_that_hides_the_open_row_closes_it(cx: &mut TestAppContext) {
    let (_home, app) = page(cx, PARTS, &[]);
    app.toggle("terminal", cx);
    app.click("settings-search", cx);
    cx.simulate_input(app.window.into(), "tree ic");
    app.frame(cx);
    app.hit("escape", cx);
    assert_eq!(lines(&app, cx)[3], "Terminal | Background terminals needs it");
}
