//! The frame draws the tab from the item's `tab(cx)`. The test kinds are
//! `look_kind`'s; what was drawn is read through `drawn_strip`: the values the strip handed to paint.

use contract::TabMark;
use contract::points::Running;
use ::frame::test_support::{DrawnSlot, DrawnTab};
use gpui_kit::{point, px, size};

use super::*;

const BOTH: &[contract::Component] = &[LKIND, MKIND];

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn right(rect: ::frame::test_support::DrawnRect) -> f32 {
    rect.x + rect.w
}

fn window_with(cx: &mut TestAppContext, list: &'static [contract::Component]) -> (tempfile::TempDir, Fixture) {
    let (guard, folder) = dir();
    (guard, open_list(cx, list, Some(&folder)))
}

fn described(label: &str, description: &str) -> contract::TabLook {
    contract::TabLook { description: Some(description.into()), ..look(label) }
}

fn tab_of(app: &Fixture, item: &LookState, cx: &mut TestAppContext) -> DrawnTab {
    app.drawn_tab(item, cx)
}

// Breaks (bug): element ids made from the title ("tab-mod.rs" twice: hover, click and close of one act on the
// other), or an id that follows the label (a rename moves the id).
#[gpui_kit::test]
fn two_tabs_with_the_same_label_are_told_apart_by_their_item_and_a_rename_moves_no_id(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, LKIND_ALONE);
    let first = app.add_look("lkind", described("mod.rs", "src/tree"), cx);
    let second = app.add_look("lkind", described("mod.rs", "tests"), cx);
    assert_ne!(first.number.get(), second.number.get());
    assert!(app.shows(Fixture::tab_el(&first), cx) && app.shows(Fixture::tab_el(&second), cx));
    // Hovering the first shows its x; the second is active and shows its own.
    app.hover(Fixture::tab_el(&first), cx);
    app.frame(cx);
    assert!(app.shows(Fixture::close_el(&first), cx));
    // A click selects the one clicked.
    app.click(Fixture::tab_el(&first), cx);
    assert!(matches!(app.drawn_tab(&first, cx).slot, DrawnSlot::Close(_)), "the first is active now");
    assert_eq!(app.drawn_tab(&second, cx).slot, DrawnSlot::Empty, "the second is not");
    let panel = app.panel_numbers(cx)[0];
    // Renaming the second changes no id.
    second.change(true, cx, |model| model.look.label = "lib.rs".into());
    app.frame(cx);
    assert!(app.shows(Fixture::tab_el(&second), cx), "the id follows the item, not the label");
    // Closing the first by its x closes the first only.
    app.click(Fixture::close_el(&first), cx);
    app.frame(cx);
    let items = cx.update(|cx| app.app.read(cx).item_numbers(panel, cx));
    assert_eq!(items, [second.number.get()]);
}

// Breaks (bug): a copy of the title taken at add: the strip, the tab queries, the restart question's
// `{label}` keep the old label.
#[gpui_kit::test]
fn a_label_that_changes_after_add_is_read_live_by_the_strip_the_queries_and_the_restart_question(
    cx: &mut TestAppContext,
) {
    let (_guard, app) = window_with(cx, BOTH);
    let item = app.add_look("lkind", look("old.rs"), cx);
    let again = app.add_look("mkind", look("job"), cx);
    item.change(true, cx, |model| model.look.label = "new.rs".into());
    app.frame(cx);
    assert_eq!(app.drawn_tab(&item, cx).label.text, "new.rs");
    app.click(Fixture::tab_el(&item), cx);
    assert_eq!(app.tabs(cx), ["new.rs"]);
    assert_eq!(app.active_tab(cx).as_deref(), Some("new.rs"));
    // The question of the other kind's action names the label of that moment.
    again.change(true, cx, |model| {
        model.look.label = "second job".into();
        model.running = Some(Running::Idle);
    });
    app.click(Fixture::tab_el(&again), cx);
    app.click("again-mkind", cx);
    let question = cx.update(|cx| app.app.read(cx).restart_confirm(cx)).expect("the action asks first");
    assert_eq!(question[1], "second job is started again.");
}

// Breaks (bug): the question of an action that would end nothing, or a kind whose action stops asking unseen.
#[gpui_kit::test]
fn a_panel_action_asks_only_about_an_item_with_a_busy_probe(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, BOTH);
    let with = app.add_look("mkind", look("job"), cx);
    with.change(true, cx, |model| model.running = Some(Running::Idle));
    app.click("again-mkind", cx);
    assert!(cx.update(|cx| app.app.read(cx).restart_confirm(cx)).is_some());
    assert_eq!(with.acts.get(), 0);
    app.click("restart-confirm-cancel", cx);
    let without = app.add_look("mkind", look("idle job"), cx);
    app.click("again-mkind", cx);
    assert_eq!(cx.update(|cx| app.app.read(cx).restart_confirm(cx)), None);
    assert_eq!((with.acts.get(), without.acts.get()), (0, 1));
}

// Breaks (bug): the close question's row names the label taken when the tab was added.
#[gpui_kit::test]
fn the_close_question_names_the_label_of_the_moment_it_is_asked(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, LKIND_ALONE);
    let item = app.add_look("lkind", look("old.rs"), cx);
    item.change(true, cx, |model| {
        model.look.label = "renamed.rs".into();
        model.running = Some(Running::Front(Some("sleep".into())));
    });
    app.frame(cx);
    app.click(Fixture::close_el(&item), cx);
    let lines = app.wait_tab_question(cx);
    assert!(lines[1].contains("renamed.rs") && !lines[1].contains("old.rs"), "{lines:?}");
}

// Breaks (bug): a frame that keeps a copy of what the item answers, or a read outside the
// window's draw: a mark that waits for a click on another tab (a save that ends in a background tab). The second half
// is the rule's other side: an item that does not notify is not redrawn (its duty; the test says so).
#[gpui_kit::test]
fn an_item_changed_in_the_background_with_its_notify_is_drawn_anew_and_without_it_is_not(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, LKIND_ALONE);
    let background = app.add_look("lkind", look("a.rs"), cx);
    let _active = app.add_look("lkind", look("b.rs"), cx);
    assert_eq!(app.drawn_tab(&background, cx).slot, DrawnSlot::Empty, "the setup: a clean tab that is not active");
    // No `frame` call from here on: only what the window draws by itself is read.
    background.change(true, cx, |model| {
        model.look.label = "a2.rs".into();
        model.look.description = Some("src".into());
        model.look.mark = Some(TabMark::Unsaved);
    });
    let drawn = app.drawn_tab(&background, cx);
    assert_eq!(drawn.label.text, "a2.rs");
    assert_eq!(drawn.description.as_ref().map(|d| d.text.as_str()), Some("src"));
    assert!(matches!(drawn.slot, DrawnSlot::Dot(_)), "{:?}", drawn.slot);
    // The item forgot its notify: the strip keeps what it drew.
    background.change(false, cx, |model| model.look.label = "a3.rs".into());
    assert_eq!(app.drawn_tab(&background, cx).label.text, "a2.rs");
}

// The same rule for an item in a panel that does not have the keys.
#[gpui_kit::test]
fn an_item_changed_in_a_panel_that_is_not_focused_is_drawn_anew_too(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, BOTH);
    let far = app.add_look("lkind", look("far.rs"), cx);
    let _near = app.add_look("mkind", look("near"), cx);
    far.change(true, cx, |model| model.look.mark = Some(TabMark::Unsaved));
    assert!(matches!(app.drawn_tab(&far, cx).slot, DrawnSlot::Dot(_)));
}

// Breaks (bug): a mark at another place (the dot outside the close slot, the lock not 6 px after the text), the dot
// kept under the pointer, italics tied to the item's mark instead of the panel's preview flag, no strike for Deleted.
#[gpui_kit::test]
fn the_marks_are_drawn_in_their_places(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, LKIND_ALONE);
    let quiet = app.add_look("lkind", look("quiet.rs"), cx);
    let unsaved = app.add_look("lkind", contract::TabLook { mark: Some(TabMark::Unsaved), ..look("edited.rs") }, cx);
    let locked = app.add_look("lkind", described_mark("locked.rs", TabMark::ReadOnly, Some("tests")), cx);
    let gone = app.add_look("lkind", contract::TabLook { mark: Some(TabMark::Deleted), ..look("gone.rs") }, cx);
    app.click(Fixture::tab_el(&quiet), cx);
    app.frame(cx);
    // The edited tab, not active and not under the pointer: a dot of 8 px in the 20 x 20 close slot.
    let tab = tab_of(&app, &unsaved, cx);
    assert!(near(tab.slot_rect.w, 20.) && near(tab.slot_rect.h, 20.));
    assert!(near(right(tab.slot_rect), right(tab.rect) - 8.), "the slot ends 8 px from the tab's right edge");
    let DrawnSlot::Dot(dot) = tab.slot else { panic!("an edited tab draws the dot: {:?}", tab.slot) };
    assert!(near(dot.w, 8.) && near(dot.h, 8.));
    assert!(near(dot.x, tab.slot_rect.x + 6.) && near(dot.y, tab.slot_rect.y + 6.), "centred in the slot");
    // Under the pointer it turns into the x.
    app.hover(Fixture::tab_el(&unsaved), cx);
    app.frame(cx);
    assert!(matches!(tab_of(&app, &unsaved, cx).slot, DrawnSlot::Close(_)));
    // The active clean tab shows the x; a clean tab that is not active and not hovered shows nothing.
    assert!(matches!(tab_of(&app, &quiet, cx).slot, DrawnSlot::Close(_)));
    assert_eq!(tab_of(&app, &gone, cx).slot, DrawnSlot::Empty);
    // The lock: 12 px, 6 px after the description (after the label when there is none).
    let tab = tab_of(&app, &locked, cx);
    let lock = tab.lock.expect("a read-only item draws the lock");
    assert!(near(lock.w, 12.) && near(lock.h, 12.));
    let text = tab.description.as_ref().expect("the description").rect;
    assert!(near(lock.x, right(text) + 6.));
    // Deleted: the label struck through; no other tab is.
    assert!(tab_of(&app, &gone, cx).strike);
    assert!(!tab_of(&app, &quiet, cx).strike && !tab_of(&app, &unsaved, cx).strike);
    // Italics come from the panel's preview flag alone.
    assert!(!tab_of(&app, &quiet, cx).italic && !tab_of(&app, &gone, cx).italic);
    assert!(cx.update(|cx| app.app.update(cx, |window, cx| window.make_preview(quiet.number.get(), cx))));
    app.frame(cx);
    assert!(tab_of(&app, &quiet, cx).italic, "the preview tab");
    assert!(!tab_of(&app, &unsaved, cx).italic && !tab_of(&app, &locked, cx).italic && !tab_of(&app, &gone, cx).italic);
}

fn described_mark(label: &str, mark: TabMark, description: Option<&str>) -> contract::TabLook {
    contract::TabLook { description: description.map(Into::into), mark: Some(mark), ..look(label) }
}

// Breaks (bug): the label cut before the description, widths outside 80..200, a lock-less gap of other than 6 px
// between label and description.
#[gpui_kit::test]
fn tab_widths_are_80_to_200_and_the_description_is_cut_before_the_label(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, LKIND_ALONE);
    let short = app.add_look("lkind", look("a"), cx);
    let both = app.add_look("lkind", described("mod.rs", "src"), cx);
    let long_label = app.add_look("lkind", look("a_rather_long_file_name_for_this_test_case.rs"), cx);
    let long_description =
        app.add_look("lkind", described("mod.rs", "some/really/deep/folder/path/that/is/very/long"), cx);
    let both_long = app.add_look(
        "lkind",
        described("a_rather_long_file_name_for_this_test_case.rs", "src/tree/deeper/still"),
        cx,
    );
    let tab = tab_of(&app, &short, cx);
    assert!(near(tab.rect.w, 80.), "the minimum: {}", tab.rect.w);
    let tab = tab_of(&app, &both, cx);
    assert!(tab.rect.w > 80. && tab.rect.w < 200., "{}", tab.rect.w);
    assert!(!tab.label.cut && !tab.description.as_ref().unwrap().cut);
    assert!(near(tab.description.as_ref().unwrap().rect.x, right(tab.label.rect) + 6.), "6 px after the label");
    let tab = tab_of(&app, &long_label, cx);
    assert!(near(tab.rect.w, 200.), "the maximum: {}", tab.rect.w);
    assert!(tab.label.cut, "a label alone is cut at 200");
    let tab = tab_of(&app, &long_description, cx);
    assert!(near(tab.rect.w, 200.));
    assert!(!tab.label.cut, "the label stays whole while the description can give way");
    assert!(tab.description.as_ref().unwrap().cut, "the description is cut first");
    let tab = tab_of(&app, &both_long, cx);
    assert!(tab.label.cut, "then the label");
    assert!(tab.description.as_ref().is_none_or(|d| d.cut), "and the description with it");
}

#[gpui_kit::test]
fn overflow_keeps_tabs_readable_and_lists_the_ones_outside_the_strip(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, LKIND_ALONE);
    let first = app.add_look("lkind", look("configuration_for_the_project.rs"), cx);
    let width = app.bounds_of(Fixture::tab_el(&first), cx).size.width;
    assert!(!app.shows("tab-overflow", cx));
    let mut last = first.clone();
    for n in 2..=10 {
        last = app.add_look("lkind", look(&format!("configuration_for_module_{n}.rs")), cx);
    }
    app.frame(cx);
    assert_eq!(app.bounds_of(Fixture::tab_el(&first), cx).size.width, width);
    let strip = app.bounds_of("tabs", cx);
    let panel = app.panel_numbers(cx)[0];
    assert_eq!(strip.left() - app.bounds_of(("panel", panel), cx).left(), px(6.), "the scroll clip stays inside the corner");
    let scrollbar = app.bounds_of("tab-overflow-scrollbar", cx);
    assert_eq!(scrollbar.left() - strip.left(), px(10.), "the scrollbar clears the rounded corner");
    assert_eq!(tab_edge_fades(&app, cx), [true, false], "the last tab is visible");
    // Past the ten tabs.
    for _ in 0..30 {
        if !app.shows("focus-tab-overflow", cx) {
            app.keys("tab", cx);
            app.frame(cx);
        }
    }
    assert!(app.shows("focus-tab-overflow", cx), "the button shows its focus");
    app.keys("tab", cx);
    app.frame(cx);
    assert!(app.shows("focus-save-lkind", cx) && !app.shows("focus-tab-overflow", cx), "one outline at a time");
    app.click("tab-overflow", cx);
    let entry = |item: &LookState| ("tab-overflow-item", item.number.get());
    assert!(app.shows(entry(&first), cx));
    assert!(!app.shows(entry(&last), cx), "the active tab is already visible");
    app.click(entry(&first), cx);
    app.frame(cx);
    let strip = app.bounds_of("tabs", cx);
    let selected = app.bounds_of(Fixture::tab_el(&first), cx);
    assert!(selected.left() >= strip.left() && selected.right() <= strip.right());
    assert_eq!(app.active_tab(cx).as_deref(), Some("configuration_for_the_project.rs"));
    assert_eq!(tab_edge_fades(&app, cx), [false, true], "the first tab is visible");
    app.resize(2800., 800., cx);
    app.frame(cx);
    assert!(!app.shows("tab-overflow", cx));
    assert_eq!(tab_edge_fades(&app, cx), [false, false], "all tabs fit");
}

fn tab_edge_fades(app: &Fixture, cx: &mut TestAppContext) -> [bool; 2] {
    let strip = app.bounds_of("tabs", cx);
    cx.update_window(app.window.into(), |_, window, _| {
        let scale = window.scale_factor();
        let strip = strip.scale(scale);
        let inset = px(3.5).scale(scale);
        let quads = window.painted_quads();
        [strip.left(), strip.right()].map(|edge| {
            quads.iter().any(|quad| {
                quad.background.as_solid().is_none()
                    && quad.bounds.top() == strip.top() + inset
                    && quad.bounds.bottom() == strip.bottom() - inset
                    && (quad.bounds.left() == edge || quad.bounds.right() == edge)
            })
        })
    })
    .unwrap()
}

// Breaks (bug): the order of cutting lost for a label of about 130-158 px (flex shares the overflow by shrink x size, so a
// small shrink factor on the label still cuts it while the description is mostly there): the label shows "..." while
// description text is drawn. The label widths are asserted as preconditions.
#[gpui_kit::test]
fn a_label_that_fits_alone_loses_its_description_before_it_gets_an_ellipsis(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, LKIND_ALONE);
    for label in ["config_loader.rs", "config_loader_a.rs"] {
        let alone = app.add_look("lkind", look(label), cx);
        let width = tab_of(&app, &alone, cx).label.rect.w;
        // Alone, the tab hugs the label, so the box is the text's natural width (the check below says it is not cut).
        assert!((120. ..=150.).contains(&width), "the setup: {label} is {width} px, it must be 120-150 px (158 fit a 200 px tab)");
        assert!(!tab_of(&app, &alone, cx).label.cut, "the setup: {label} fits alone");
        let with_text = app.add_look("lkind", described(label, "src/tree/deeper/still/more/folders"), cx);
        let tab = tab_of(&app, &with_text, cx);
        assert!(near(tab.rect.w, 200.), "{label}: the maximum, {}", tab.rect.w);
        assert!(!tab.label.cut, "{label}: the description gives way first, the label has no ellipsis");
        assert!(near(tab.label.rect.w, width), "{label}: the label keeps its whole width, {}", tab.label.rect.w);
    }
}

// Breaks (bug): the tooltip's second line lost, or the close text over the label, or "Close {kind}" over the x of an
// Editor-like tab ("Close"); the frame names no kind, so Terminal's x says "Close" too.
#[gpui_kit::test]
fn the_tooltip_has_two_lines_over_the_label_and_close_over_the_x(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, LKIND_ALONE);
    let with_state = app.add_look(
        "lkind",
        contract::TabLook { tooltip: ("src/mod.rs".into(), Some("Unsaved changes".into())), ..look("mod.rs") },
        cx,
    );
    let plain = app.add_look("lkind", look("lib.rs"), cx);
    let tab = tab_of(&app, &with_state, cx);
    assert_eq!(tab.tooltip, ("src/mod.rs".to_string(), Some("Unsaved changes".to_string())));
    assert_eq!(tab.close_tooltip, "Close");
    let tab = tab_of(&app, &plain, cx);
    assert_eq!(tab.tooltip, ("/proj/lib.rs".to_string(), None));
    assert_eq!(tab.close_tooltip, "Close");
}

// Breaks (bug): a middle click that closes without the question (an unsaved or running item lost), or a right click on
// an Editor-like strip that opens the split menu. A kind with `NewItem::Hint` has no strip menu,
// an `Open` kind keeps it.
#[gpui_kit::test]
fn a_middle_click_closes_through_the_question_and_a_right_click_opens_no_menu_on_a_hint_kind(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, BOTH);
    let busy = app.add_look("lkind", look("busy.rs"), cx);
    let clean = app.add_look("lkind", look("clean.rs"), cx);
    busy.change(true, cx, |model| model.running = Some(Running::Front(Some("sleep".into()))));
    app.frame(cx);
    app.middle_click(Fixture::tab_el(&busy), cx);
    let lines = app.wait_tab_question(cx);
    assert!(lines[1].contains("busy.rs"), "{lines:?}");
    app.click("close-confirm-cancel", cx);
    assert_eq!(app.tabs(cx), ["busy.rs", "clean.rs"], "the tab stays until it is confirmed");
    app.middle_click(Fixture::tab_el(&clean), cx);
    app.wait_until("the clean tab to close", cx, |this, cx| this.tabs(cx) == ["busy.rs"]);
    // The hint kind's strip opens the strip menu too, so Move Right is reachable by mouse.
    let panel = app.panel_numbers(cx)[0];
    app.right_click_in(panel, Fixture::tab_el(&busy), cx);
    assert!(app.split_menu(cx).is_some(), "an Editor-like strip opens the strip menu");
    let other = app.add_look("mkind", look("job"), cx);
    let panel = app.panel_numbers(cx).into_iter().find(|p| *p != panel).unwrap();
    app.right_click_in(panel, Fixture::tab_el(&other), cx);
    assert!(app.split_menu(cx).is_some(), "an Open kind keeps its split menu");
}

// Breaks (bug): Shift+F10 on a focused tab of the hint kind opening nothing (the user moves the Editor's panel to an
// edge from this menu), or opening it with the split rows usable (a hint kind makes no items by
// splitting: its rows are disabled with a reason); a right click on the hint kind's strip while another kind's menu is
// open not moving the menu there, or taking the other kind's rows with it.
// A right click on a hint kind's tab opens the menu too, so Move Right is reachable by mouse.
#[gpui_kit::test]
fn shift_f10_and_a_right_click_over_an_open_menu_open_the_menu_with_disabled_split_rows_on_a_hint_kind(
    cx: &mut TestAppContext,
) {
    let (_guard, app) = window_with(cx, BOTH);
    let hint = app.add_look("lkind", look("a.rs"), cx);
    app.tab_to(cx, |app, cx| app.shows(Fixture::focus_el(&hint), cx));
    app.keys("shift-f10", cx);
    app.frame(cx);
    // A tab's menu begins with five closing items.
    let rows = app.menu(cx).split_off(5);
    assert_eq!(rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["Split Right", "Split Down", "Move Left", "Move Right", "Move Up", "Move Down"]);
    assert!(rows.iter().all(|r| !r.2 && !r.1.is_empty()), "one panel: every row is disabled and says why: {rows:?}");
    app.keys("escape", cx);
    app.frame(cx);
    // The other kind's menu is open (two panels now); a right click on the hint kind's strip moves it there.
    let other = app.add_look("mkind", look("job"), cx);
    let panels = app.panel_numbers(cx);
    let hint_panel = panels.iter().copied().find(|p| app.strip(*p, cx).tabs.iter().any(|t| t.item == hint.number.get())).unwrap();
    let open_panel = panels.into_iter().find(|p| *p != hint_panel).unwrap();
    app.right_click_in(open_panel, Fixture::tab_el(&other), cx);
    let rows = app.menu(cx).split_off(5);
    assert!(rows[0].2 && rows[1].2, "the setup: the Open kind's split rows are usable: {rows:?}");
    app.right_click_in(hint_panel, Fixture::tab_el(&hint), cx);
    let rows = app.menu(cx).split_off(5);
    assert!(!rows[0].2 && !rows[1].2, "the menu is now the hint kind's: its split rows are disabled: {rows:?}");
    assert!(rows[2..].iter().all(|r| r.2), "with two panels the move rows are usable: {rows:?}");
}

// Breaks (bug): a lost Tab stop (a tab that Tab skips, Enter or Space that does not activate, the action button not
// the strip's last stop).
#[gpui_kit::test]
fn each_tab_is_a_tab_stop_and_the_action_button_is_the_last_one(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, LKIND_ALONE);
    let first = app.add_look("lkind", look("a.rs"), cx);
    let second = app.add_look("lkind", look("b.rs"), cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("b.rs"));
    app.tab_to(cx, |app, cx| app.shows(Fixture::focus_el(&first), cx));
    assert!(!app.shows(Fixture::focus_el(&second), cx), "one outline at a time");
    app.press_enter(cx);
    app.frame(cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("a.rs"), "Enter activates the tab");
    // Activating a tab moves the focus into its item, so the walk starts again from the window.
    app.tab_to(cx, |app, cx| app.shows(Fixture::focus_el(&second), cx));
    assert!(!app.shows(Fixture::focus_el(&first), cx), "the tabs come in order, one outline at a time");
    app.press_key("space", cx);
    app.frame(cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("b.rs"), "Space activates the tab");
    app.tab_to(cx, |app, cx| app.shows("focus-save-lkind", cx));
    assert!(!app.shows(Fixture::focus_el(&second), cx), "the action button follows the last tab");
    app.keys("tab", cx);
    app.frame(cx);
    assert!(!app.shows("focus-save-lkind", cx) && !app.shows(Fixture::focus_el(&first), cx));
}

// Breaks (bug): a mark, a width or a place change that leaks into Terminal. The numbers are the drawn
// ones at 1280 x 800 (tab 80 x 35 from the panel's left edge, the x slot 20 x 20 at 7.5 px
// under the tab's top and 28 px from the tab's right edge, Restart Terminal 28 x 28
// at (1244, 33.5)).
#[gpui_kit::test]
fn terminals_tabs_and_restart_button_keep_their_places(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.frame(cx);
    app.hover(app.numbered("tab", "sh 1", cx), cx);
    app.frame(cx);
    let strip = app.first_strip(cx);
    assert_eq!(strip.tabs.len(), 2);
    let rect = |x, y, w, h| ::frame::test_support::DrawnRect { x, y, w, h };
    let (first, second) = (&strip.tabs[0], &strip.tabs[1]);
    assert_eq!(first.rect, rect(286., 30., 80., 35.));
    assert_eq!(second.rect, rect(366., 30., 80., 35.));
    assert_eq!(first.slot_rect, rect(338., 37.5, 20., 20.), "an inactive tab under the pointer");
    assert_eq!(second.slot_rect, rect(418., 37.5, 20., 20.), "the active tab");
    let card = app.bounds_of(("tab-card", theme::ACCENT), cx);
    assert_eq!(card, gpui_kit::Bounds::new(point(px(366.), px(33.5)), size(px(76.), px(28.))));
    for (tab, label) in [(first, "sh 1"), (second, "sh 2")] {
        assert_eq!(tab.label.text, label);
        assert!(tab.description.is_none() && tab.lock.is_none());
        assert!(!tab.italic && !tab.strike);
        assert!(matches!(tab.slot, DrawnSlot::Close(_)), "no dot, no mark: {:?}", tab.slot);
        assert_eq!(tab.close_tooltip, "Close");
    }
    assert_eq!(strip.actions.len(), 1);
    let restart = &strip.actions[0];
    assert_eq!((restart.id, restart.icon), ("restart", gpui_kit::assets::IconName::RotateCw));
    assert_eq!(restart.rect, rect(1240., 33.5, 28., 28.));
    assert!(!restart.disabled);
}

// Breaks: the label takes the tab's whole room and the lock of a read-only tab is pushed under the close slot,
// cut or not drawn at all.
#[gpui_kit::test]
fn the_lock_of_a_read_only_tab_stays_whole_however_little_room_the_tab_has(cx: &mut TestAppContext) {
    let (_guard, app) = window_with(cx, LKIND_ALONE);
    let long = "a_rather_long_file_name_for_this_test_case.png";
    let mut locked = vec![
        app.add_look("lkind", described_mark(long, TabMark::ReadOnly, None), cx),
        app.add_look("lkind", described_mark(long, TabMark::ReadOnly, Some("src/tree/deeper/still")), cx),
    ];
    let whole = |app: &Fixture, item: &LookState, cx: &mut TestAppContext| {
        let tab = app.drawn_tab(item, cx);
        let lock = tab.lock.expect("a read-only item draws the lock");
        assert!(near(lock.w, 12.), "{lock:?}");
        assert!(right(lock) <= tab.slot_rect.x - 4. + 0.01, "before the close slot: {lock:?} in {:?}", tab.rect);
        assert!(tab.label.cut, "the label gives way");
    };
    for item in &locked {
        whole(&app, item, cx);
    }
    let width = app.drawn_tab(&locked[0], cx).rect.w;
    for _ in 0..20 {
        locked.push(app.add_look("lkind", described_mark(long, TabMark::ReadOnly, None), cx));
    }
    assert!(app.shows("tab-overflow", cx));
    assert!(near(app.drawn_tab(&locked[0], cx).rect.w, width), "overflow keeps the original tab width");
    for item in &locked {
        whole(&app, item, cx);
    }
}
