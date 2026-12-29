//! The Settings window itself: the gear, its size, its parts and how it opens and closes.

use ::frame::test_support::{AppAssets, OpenProjectButton, open_settings, settings_lines};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{AssetSource as _, Pixels, Point, VisualTestContext, point, rgba};
use workbench::shortcuts::System;

use super::process_init::{init_on_once, window_only};
use super::projects_list_support::edges;
use super::*;

static TERMINAL: &[contract::Component] = &[terminal_component::COMPONENT];

impl Fixture {
    fn settings(&self, cx: &mut TestAppContext) -> Option<Vec<String>> {
        cx.update_window(self.window.into(), |_, window, cx| settings_lines(window, cx)).unwrap()
    }

    fn gear(&self, cx: &mut TestAppContext) -> OpenProjectButton {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).settings_gear(window, cx)).unwrap()
    }

    /// The fill of a pressed button is painted over the gear in the frame the window drew by itself.
    fn gear_painted_pressed(&self, cx: &mut TestAppContext) -> bool {
        let gear = self.bounds_of("settings-gear", cx);
        cx.update_window(self.window.into(), |_, window, _| {
            let gear = gear.scale(window.scale_factor());
            let pressed = rgba(theme::TOOLBAR_ACTIVE).into();
            window.painted_quads().iter().any(|quad| quad.bounds == gear && quad.background == pressed)
        })
        .unwrap()
    }

    fn click_at(&self, position: Point<Pixels>, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.window.into(), cx).simulate_click(position, Default::default());
        self.frame(cx);
    }

    fn escape(&self, cx: &mut TestAppContext) {
        self.keys("escape", cx);
        self.frame(cx);
    }

    /// Opened from the gear with the keyboard: nothing has the focus, so the first Tab reaches it.
    fn open_by_keyboard(&self, cx: &mut TestAppContext) {
        self.blur(cx);
        self.keys("tab", cx);
        self.press_enter(cx);
        self.frame(cx);
        assert!(self.settings(cx).is_some(), "Enter on the gear opens Settings");
    }

    fn open_by_click(&self, cx: &mut TestAppContext) {
        self.click("settings-gear", cx);
        self.frame(cx);
        assert!(self.settings(cx).is_some(), "a click on the gear opens Settings");
    }
}

// Break (bug): an Enter nothing takes closes Settings, a closed Settings still answers its queries, or the dialog
// takes the kit's size.
#[gpui_kit::test]
fn settings_opens_at_its_size_and_escape_closes_it(cx: &mut TestAppContext) {
    let app = open(cx, None);
    assert_eq!(app.settings(cx), None);
    cx.update_window(app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
    app.frame(cx);
    assert!(app.settings(cx).is_some());
    let surface =
        cx.update_window(app.window.into(), |_, window, _| window.within("dialog").find("surface").bounds()).unwrap();
    assert_eq!(surface, gpui_kit::Bounds::new(gpui_kit::point(px(160.), px(80.)), size(px(960.), px(640.))));
    // What the kit makes of an Enter that nothing takes.
    let confirm = Box::new(gpui_kit::base::actions::Confirm { secondary: false });
    cx.update_window(app.window.into(), |_, window, cx| window.dispatch_action(confirm, cx)).unwrap();
    app.frame(cx);
    assert!(app.settings(cx).is_some(), "Enter leaves it open");
    app.keys("escape", cx);
    app.frame(cx);
    assert_eq!(app.settings(cx), None);
}

// Break (bug): the gear is absent, stands elsewhere, goes with Open Project… (no folder, no tree) or is not the
// first Tab stop.
#[gpui_kit::test]
fn the_gear_stands_left_of_open_project_in_every_window(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let off = Choices::off(&["file-tree"]);
    for app in [open(cx, Some(&folder)), open_chosen(cx, simple_ide::COMPONENTS, &off, Some(&folder))] {
        assert_edges("gear", app.edges_of("settings-gear", cx), (12., 3.5, 40., 25.5));
        assert_edges("Open Project", app.edges_of("open-project", cx), (44., 3.5, 72., 25.5));
        assert_eq!(app.gear(cx).tooltip, "Settings");
        app.blur(cx);
        app.keys("tab", cx);
        app.frame(cx);
        assert!(app.gear(cx).focused, "the first Tab stop");
    }
    let start = open(cx, None);
    assert_edges("gear", start.edges_of("settings-gear", cx), (12., 3.5, 40., 25.5));
    assert!(!start.shows("open-project", cx));
}

// Break (bug): a second dialog on a second ask; a close way that does not close; a gear that does not look pressed
// while Settings is open, or keeps the look after it.
#[gpui_kit::test]
fn the_gear_opens_one_window_and_each_way_of_closing_closes_it(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    assert!(!app.gear_painted_pressed(cx));

    app.open_by_click(cx);
    assert!(app.gear(cx).pressed && app.gear_painted_pressed(cx));
    cx.update_window(app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
    app.frame(cx);
    app.keys("escape", cx);
    assert_eq!(app.settings(cx), None, "one Escape closes: there is one window");
    assert!(!app.gear(cx).pressed);
    assert!(!app.gear_painted_pressed(cx), "the gear is drawn released with no further input");

    app.open_by_keyboard(cx);
    app.escape(cx);
    assert_eq!(app.settings(cx), None);

    app.open_by_click(cx);
    app.click("settings-close", cx);
    app.frame(cx);
    assert_eq!(app.settings(cx), None, "the x");
}

// Break (bug): a click on the dimmed window leaves Settings open, or falls through to what is under it.
#[gpui_kit::test]
fn a_click_on_the_dimmed_window_closes_settings_and_does_nothing_else(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.click("new-terminal", cx);
    app.frame(cx);
    let first_tab = app.bounds_of(app.numbered("tab", "sh 1", cx), cx).center();
    assert!(first_tab.y > px(34.) && first_tab.y < px(80.), "the setup: between the title bar and the window");
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"));

    app.open_by_click(cx);
    app.click_at(first_tab, cx);
    assert_eq!(app.settings(cx), None);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"), "the tab under the dim is not chosen");
    app.click_at(first_tab, cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 1"), "the setup: the same click chooses it without Settings");
}

// Break (bug): closing loses the focus, or gives it to the gear after a click that came from a terminal.
#[gpui_kit::test]
fn closing_gives_the_focus_back_to_where_it_was(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let dimmed = point(px(40.), px(400.));

    app.open_by_keyboard(cx);
    app.escape(cx);
    assert!(app.gear(cx).focused, "by keyboard, then Escape");
    app.press_enter(cx);
    app.frame(cx);
    app.click("settings-close", cx);
    app.frame(cx);
    assert!(app.gear(cx).focused, "by keyboard, then the x");

    app.select_tab("sh 1", cx);
    app.frame(cx);
    assert!(app.terminal_focused(cx), "the setup: the terminal has the focus");
    app.open_by_click(cx);
    app.escape(cx);
    assert!(app.terminal_focused(cx), "by a click, then Escape");
    app.open_by_click(cx);
    app.click("settings-close", cx);
    app.frame(cx);
    assert!(app.terminal_focused(cx), "by a click, then the x");
    app.open_by_click(cx);
    app.click_at(dimmed, cx);
    assert!(app.terminal_focused(cx), "by a click, then a click on the dim");
}

// Break (bug): a key of the app acts behind Settings.
#[gpui_kit::test]
fn the_keys_of_close_the_tab_leave_the_tabs_behind_settings(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TERMINAL, System::Macos);
    let app = window_only(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.frame(cx);
    app.open_by_click(cx);
    app.keys("cmd-w", cx);
    app.frame(cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
    assert!(app.tab_lines(cx).is_none() && app.settings(cx).is_some());
    app.escape(cx);
    app.keys("cmd-w", cx);
    app.wait_until("the setup: without Settings the keys close the tab", cx, |this, cx| this.tabs(cx) == ["sh 1"]);
}

// Break (bug): a part of the window of another size or place, a window that runs off the smallest size, or one that
// keeps the old sizes after a resize.
#[gpui_kit::test]
fn the_window_and_its_parts_have_their_sizes_and_follow_a_resize(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.open_by_click(cx);
    let wide =
        [(160., 80., 1120., 720.), (161., 81., 1119., 121.), (161., 121., 381., 685.), (161., 685., 1119., 719.)];
    let narrow = [(16., 40., 624., 384.), (17., 41., 623., 81.), (17., 81., 197., 353.), (17., 353., 623., 383.)];
    for ((width, height), [surface, header, left, footer]) in [((1280., 800.), wide), ((640., 400.), narrow)] {
        VisualTestContext::from_window(app.window.into(), cx).simulate_resize(size(px(width), px(height)));
        app.frame(cx);
        assert!(app.settings(cx).is_some(), "a resize keeps it open");
        let drawn = cx
            .update_window(app.window.into(), |_, window, _| window.within("dialog").find("surface").bounds())
            .unwrap();
        assert_edges("window", edges(drawn), surface);
        assert_edges("header", app.edges_of("settings-header", cx), header);
        assert_edges("left list", app.edges_of("settings-left", cx), left);
        assert_edges("bottom line", app.edges_of("settings-footer", cx), footer);
        // 28 x 28, 6 px from the top and the edge inside the border.
        let (_, top, right, _) = surface;
        assert_edges("x", app.edges_of("settings-close", cx), (right - 35., top + 7., right - 7., top + 35.));
    }
}

// Break (bug): a control nobody agreed to (a second button, the kit's own close or clear), or an entry of the left list
// that a screen reader does not see.
#[gpui_kit::test]
fn the_controls_are_the_x_the_search_field_and_the_left_entries(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.open_by_click(cx);
    VisualTestContext::from_window(app.window.into(), cx).simulate_accessibility_activation();
    app.frame(cx);
    let tree = cx.update_window(app.window.into(), |_, window, _| window.debug_a11y_tree_json()).unwrap().unwrap();
    let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
    let nodes = tree["nodes"].as_object().unwrap();
    let dialog = nodes.values().find(|node| node["aria"]["role"] == "Dialog").expect("the dialog's node");
    let mut controls = Vec::new();
    let mut entries = Vec::new();
    for child in dialog["children"].as_array().unwrap() {
        let node = &nodes[child.as_str().unwrap()];
        let role = node["aria"]["role"].as_str().unwrap();
        match role {
            "Label" => {}
            "ListItem" => entries.push(node["element_id"].as_str().unwrap()),
            _ => controls.push((role, node["aria"]["label"].as_str().unwrap_or_default())),
        }
    }
    // This window has no record of known settings, so Project is off and unnamed.
    let buttons = ["Global", "Project", "Show Changed (0)", "Reset All to Defaults…"].map(|label| ("Button", label));
    let expected: Vec<_> = [("Button", "Close"), ("TextInput", "Search…")].into_iter().chain(buttons).collect();
    assert_eq!(controls, expected);
    assert!(entries.iter().all(|id| id.starts_with("Name(\"settings-nav-")), "{entries:?}");
    assert_eq!(entries.first(), Some(&"Name(\"settings-nav-page-shortcuts\")"));
    assert!(entries.len() > 1, "the groups: {entries:?}");
}

// Break (bug): an icon that the app does not carry leaves an empty place, with no error.
#[test]
fn the_icons_of_settings_are_carried_by_the_app() {
    for icon in [
        Lucide::Settings,
        Lucide::ChevronDown,
        Lucide::Keyboard,
        Lucide::Search,
        Lucide::Pencil,
        Lucide::Plus,
        Lucide::TriangleAlert,
        Lucide::Undo2,
    ] {
        assert!(AppAssets.load(&icon.path()).unwrap().is_some(), "{icon:?}");
    }
}
