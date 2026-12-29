//! A panel action's own icon, its place and its `action_state`, on a sample kind.

use ::frame::test_support::DrawnAction;
use gpui_kit::assets::IconName;

use super::*;

const NO_CHANGES: &str = "Save: no unsaved changes";
const READ_ONLY: &str = "Save: the file is read-only";

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn save_window(cx: &mut TestAppContext, window_size: Option<(f32, f32)>) -> (tempfile::TempDir, Fixture, Rc<LookState>) {
    let (guard, folder) = dir();
    let app = match window_size {
        None => open_list(cx, LKIND_ALONE, Some(&folder)),
        Some((w, h)) => open_chosen_sized(cx, size(px(w), px(h)), LKIND_ALONE, &Choices::all_on(), Some(&folder)),
    };
    let item = app.add_look("lkind", look("a.rs"), cx);
    (guard, app, item)
}

fn button(app: &Fixture, cx: &mut TestAppContext) -> (DrawnAction, ::frame::test_support::DrawnRect) {
    let strip = app.first_strip(cx);
    (strip.actions.into_iter().next().expect("the kind has an action"), strip.panel_rect)
}

// The strip is 35 high with a 1 px bottom border: the 28 px button is 3.5 px from the panel top in every
// state (Restart Terminal drawn at 3.0 is the bug this catches).
fn assert_place(action: &DrawnAction, panel: ::frame::test_support::DrawnRect, state: &str) {
    assert!(near(action.rect.w, 28.) && near(action.rect.h, 28.), "{state}: {:?}", action.rect);
    assert!(near(action.rect.x + action.rect.w, panel.x + panel.w - 8.), "{state}: right edge {:?}", action.rect);
    assert!(near(action.rect.y, panel.y + 3.5), "{state}: top {:?}", action.rect);
}

// Breaks (bug): a panel action at another place than Restart Terminal's, at either window size, in any of
// its states; the kind's icon not drawn (Terminal's RotateCw for every action).
#[gpui_kit::test]
fn the_button_draws_the_actions_own_icon_in_the_place_of_restart_terminal_in_every_state(cx: &mut TestAppContext) {
    for window_size in [None, Some((640., 400.))] {
        let (_guard, app, item) = save_window(cx, window_size);
        let (action, panel) = button(&app, cx);
        assert_eq!(action.icon, IconName::Save);
        assert_eq!(action.id, "save");
        assert_place(&action, panel, "enabled");
        item.change(true, cx, |model| {
            model.action = contract::ActionState { enabled: false, reason: Some(NO_CHANGES) };
        });
        let (action, panel) = button(&app, cx);
        assert_place(&action, panel, "disabled");
        item.change(true, cx, |model| model.look.mark = Some(contract::TabMark::Unsaved));
        let (action, panel) = button(&app, cx);
        assert_place(&action, panel, "after a change");
        assert_eq!(action.icon, IconName::Save);
    }
}

// Breaks (bug): `action_state` ignored (a disabled Save that writes), the reason not shown, the state kept after the
// item changes, or a change that is drawn only when something else notifies.
#[gpui_kit::test]
fn a_disabled_action_looks_disabled_shows_its_reason_and_does_nothing(cx: &mut TestAppContext) {
    let (_guard, app, item) = save_window(cx, None);
    let (action, _) = button(&app, cx);
    assert!(!action.disabled);
    item.change(true, cx, |model| {
        model.action = contract::ActionState { enabled: false, reason: Some(NO_CHANGES) };
    });
    // No frame call: the window drew the change itself.
    let (action, _) = button(&app, cx);
    assert!(action.disabled, "it looks disabled");
    assert_eq!(action.tooltip, NO_CHANGES);
    // Another reason, another tooltip.
    item.change(true, cx, |model| {
        model.action = contract::ActionState { enabled: false, reason: Some(READ_ONLY) };
    });
    assert_eq!(button(&app, cx).0.tooltip, READ_ONLY);
    // A click, and Enter or Space on the button when Tab can reach it, reach no item.
    app.click("save-lkind", cx);
    for _ in 0..6 {
        if app.shows("focus-save-lkind", cx) {
            break;
        }
        app.keys("tab", cx);
        app.frame(cx);
    }
    // Elsewhere Enter would press another button.
    if app.shows("focus-save-lkind", cx) {
        app.press_enter(cx);
        app.press_key("space", cx);
        app.frame(cx);
    }
    assert_eq!((item.acts.get(), item.saves.get()), (0, 0), "a disabled button calls nothing");
    assert_eq!(app.tab_lines(cx), None, "and asks nothing");
    // The item forgets its notify: the button keeps the look it was drawn with.
    item.change(false, cx, |model| model.action = contract::ActionState { enabled: true, reason: None });
    assert!(button(&app, cx).0.disabled);
    // Enabled again, with the notify: drawn enabled, and a click acts once on the active item.
    item.change(true, cx, |model| model.action = contract::ActionState { enabled: true, reason: None });
    assert!(!button(&app, cx).0.disabled);
    app.click("save-lkind", cx);
    assert_eq!(item.acts.get(), 1);
    assert_eq!(item.last_action.borrow().as_deref(), Some("save"));
}
