//! The Settings window: the kit's dialog with our own inside, the left list and the open page.

mod caps;
mod components;
mod controls;
mod head;
mod host;
mod left;
mod question;
mod recorder;
mod shortcuts;

use std::collections::HashMap;

use contract::settings::{BottomLine, SettingsLevel};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::actions::Cancel;
use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogEntrance;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Icon, IconName, Selectable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::window::{SETTINGS, outlined_button};
pub(crate) use host::Over;
use host::Settings;

/// The narrowest window whose page has room for Reset All among the controls, the long grey lines and macOS's signs.
const FULL_FROM: Pixels = px(992.);

/// The highest window in which a list of changes and the usual grey line give way.
const LOW_BELOW: Pixels = px(500.);

/// Each window's Settings. The dialog alone holds it, so it is gone once the dialog closes.
#[derive(Default)]
struct Opened(HashMap<WindowId, WeakEntity<Settings>>);

impl Global for Opened {}

fn opened(window: &Window, cx: &App) -> Option<Entity<Settings>> {
    cx.try_global::<Opened>()?.0.get(&window.window_handle().window_id())?.upgrade()
}

fn is_narrow_size(size: Size<Pixels>) -> bool {
    size.width < px(800.)
}

fn is_compact_size(size: Size<Pixels>) -> bool {
    size.width < FULL_FROM
}

fn is_narrow(window: &Window) -> bool {
    is_narrow_size(window.viewport_size())
}

fn is_compact(window: &Window) -> bool {
    is_compact_size(window.viewport_size())
}

/// The room at both sides of a page.
fn page_pad(window: &Window) -> Pixels {
    px(if is_narrow(window) { 14. } else { 20. })
}

/// `rows`, which `scroll` moves, with the slider beside them.
fn scrolled(scroll: &ScrollHandle, rows: impl IntoElement) -> Div {
    let slider =
        Scrollbar::vertical(scroll).mode(ScrollbarMode::Always).viewport_from_layout().styles(theme::slider_styles);
    div()
        .relative()
        .size_full()
        .child(rows)
        .child(div().absolute().top_0().bottom_0().right_0().w(px(theme::SLIDER_WIDTH)).child(slider))
}

/// Selected too, else the kit's hover fill takes the place of ours.
fn chosen(button: Button, is_chosen: bool) -> Button {
    button
        .selected(is_chosen)
        .when(is_chosen, |button| button.bg(rgb(theme::LIST_ACTIVE)).border_color(rgb(theme::ACCENT)))
}

/// Page Up and Page Down over the rows that `scroll` moves, where `child` is a row's place among its children: the
/// farthest of `onward`, the rows going away from `row`, that shares a view's height with it; the next one where none
/// does.
fn a_page_from(
    scroll: &ScrollHandle,
    child: impl Fn(usize) -> usize,
    row: usize,
    onward: impl Iterator<Item = usize> + Clone,
) -> usize {
    let height = scroll.bounds().size.height;
    let Some(from) = scroll.bounds_for_item(child(row)) else { return row };
    let fits = |other: &usize| {
        scroll
            .bounds_for_item(child(*other))
            .is_some_and(|to| to.bottom() - from.top() <= height && from.bottom() - to.top() <= height)
    };
    onward.clone().take_while(fits).last().or_else(|| onward.clone().next()).unwrap_or(row)
}

fn changed_bar() -> impl IntoElement {
    div()
        .id("settings-changed")
        .absolute()
        .left(px(-10.))
        .top(px(4.))
        .bottom(px(4.))
        .w(px(3.))
        .bg(rgb(theme::ACCENT))
        .test_support()
}

fn is_low(window: &Window) -> bool {
    window.viewport_size().height < LOW_BELOW
}

pub(crate) fn is_open(window: &Window, cx: &App) -> bool {
    opened(window, cx).is_some()
}

pub(crate) fn shows_components(window: &Window, cx: &App) -> bool {
    opened(window, cx).is_some_and(|settings| settings.read(cx).chosen_page().id == components::ID)
}

pub(crate) fn open(over: Over, window: &mut Window, cx: &mut App) {
    if is_open(window, cx) {
        return;
    }
    let settings = cx.new(|cx| Settings::new(over, window, cx));
    cx.default_global::<Opened>().0.insert(window.window_handle().window_id(), settings.downgrade());
    // The frame already drawn still holds it after the closing, and nothing else draws the gear again.
    window.observe_release(&settings, cx, |_, window, _| window.refresh()).detach();
    let close = cx.focus_handle().tab_stop(true);
    let shown = settings.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let view = window.viewport_size();
        let top = view.height / 10.;
        let height = px(640.).min(view.height - top - px(16.));
        dialog
            .w(px(960.).min(view.width - px(32.)))
            .h(height)
            .p_0()
            .rounded(px(6.))
            .entrance(DialogEntrance::None)
            .close_button(false)
            // The kit's own answer to an Enter that nothing takes is to close.
            .on_ok(|_, _, _| false)
            // The surface's border takes a pixel at the top and the bottom.
            .child(inside(&shown, &close, window, cx).h(height - px(2.)))
    });
    settings.update(cx, |settings, cx| settings.focus_search(window, cx));
}

/// `open` at a component's page and its side.
pub(crate) fn open_at(over: Over, page: &str, level: SettingsLevel, window: &mut Window, cx: &mut App) {
    if is_open(window, cx) || !over.kinds.iter().any(|kind| kind.id == page) {
        return;
    }
    open(over, window, cx);
    if let Some(settings) = opened(window, cx) {
        settings.update(cx, |settings, cx| settings.go_to(page, level, window, cx));
    }
}

fn close_button(focus: &FocusHandle, window: &Window, cx: &App) -> Div {
    let button = Button::new("settings-close")
        .ghost()
        .icon(IconName::Close)
        .tooltip("Close")
        // Behind the page's stops, whose index is 0.
        .tab_index(1)
        .on_click(|_, window, cx| window.close_dialog(cx))
        .w(px(28.))
        .h(px(28.));
    outlined_button("settings-close", focus, button, theme::OUTLINE_INSIDE, window, cx)
}

fn header(close: &FocusHandle, window: &Window, cx: &App) -> impl IntoElement {
    h_flex()
        .id("settings-header")
        .test_support()
        .h(px(40.))
        .flex_none()
        .items_start()
        .justify_between()
        .pl(px(14.))
        .pr(px(6.))
        .border_b_1()
        .border_color(rgb(theme::BORDER))
        .child(div().h_full().flex().items_center().font_weight(FontWeight::SEMIBOLD).child(SETTINGS))
        .child(close_button(close, window, cx).mt(px(6.)))
}

fn undo_button(settings: &Entity<Settings>, window: &Window, cx: &App) -> Div {
    let this = settings.read(cx);
    let page = this.chosen_page().page.clone();
    let button = Button::new("settings-undo")
        .link()
        .label("Undo")
        .h(px(28.))
        // Room for the focus line beside the word.
        .px(px(4.))
        .on_click(move |_, window, cx| page.undo(window, cx));
    outlined_button("settings-undo", &this.undo_focus, button, theme::OUTLINE_INSIDE, window, cx)
}

fn said(settings: &Settings, window: &Window, cx: &App) -> BottomLine {
    let own = settings.chosen_page().page.bottom_line(&settings.state(window, cx), cx);
    match &settings.failure {
        Some(failure) if failure.stands_beside(&own) => {
            // Nothing failed of the page's own last act when only a look did.
            let undo = failure.was_a_look && matches!(own, BottomLine::Said { undo: true, .. });
            BottomLine::Said { text: failure.text.clone(), failed: true, undo }
        }
        _ => own,
    }
}

/// The label of the restart button in the bottom line of the page Components, and whether it takes a press.
fn restart_offer(settings: &Settings, cx: &App) -> Option<(&'static str, bool)> {
    if settings.chosen_page().id != components::ID {
        return None;
    }
    let restarting = settings.components.offer(cx)?;
    Some(if restarting { ("Restarting…", false) } else { ("Restart Now", true) })
}

fn restart_button(settings: &Entity<Settings>, offer: (&'static str, bool), window: &Window, cx: &App) -> Div {
    let this = settings.read(cx);
    let (label, takes_a_press) = offer;
    let page = this.components.clone();
    let button = Button::new("settings-restart")
        .primary()
        .label(label)
        .disabled(!takes_a_press)
        .h(px(28.))
        .on_click(move |_, window, cx| page.restart(window, cx));
    outlined_button("settings-restart", &this.restart_focus, button, theme::OUTLINE_INSIDE, window, cx)
}

fn bottom_line(settings: &Entity<Settings>, window: &Window, cx: &App) -> impl IntoElement {
    let offer = restart_offer(settings.read(cx), cx);
    let height = match offer {
        Some(_) => 40.,
        None if is_narrow(window) => 30.,
        None => 34.,
    };
    let line = h_flex()
        .id("settings-footer")
        .test_support()
        .h(px(height))
        .flex_none()
        .px(px(14.))
        .gap(px(12.))
        .whitespace_nowrap()
        .overflow_hidden()
        .text_color(rgb(theme::FG_MUTED))
        .border_t_1()
        .border_color(rgb(theme::BORDER));
    let button = offer.map(|offer| restart_button(settings, offer, window, cx).flex_none().ml_auto());
    let line = match said(settings.read(cx), window, cx) {
        BottomLine::Said { text, failed, undo } => {
            let undo = undo.then(|| undo_button(settings, window, cx));
            line.child(h_flex().min_w_0().gap(px(8.)).child(said_line(text, failed)).children(undo))
        }
        BottomLine::Hint(texts) => line.children(texts),
    };
    line.children(button)
}

/// A path in a failed write can be longer than the line: the whole is in the tooltip.
fn said_line(text: SharedString, failed: bool) -> impl IntoElement {
    let sign = failed.then(|| {
        let sign = Icon::new(Lucide::TriangleAlert).size(px(14.)).text_color(rgb(theme::WARNING));
        div().id("settings-footer-warning").flex_none().child(sign).test_support()
    });
    let whole = text.clone();
    h_flex()
        .id("settings-said")
        .min_w_0()
        .gap(px(8.))
        .when(failed, |line| line.text_color(rgb(theme::FG)))
        .children(sign)
        .child(div().min_w_0().truncate().child(text))
        .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
}

/// Puts `text` in the bottom line of the window's Settings, as the message of an act that failed. False: Settings is
/// closed.
pub(crate) fn say_failed(window: AnyWindowHandle, text: String, cx: &mut App) -> bool {
    tell(window, text, false, cx)
}

/// `say_failed` for a look at the files that failed.
pub(crate) fn say_not_looked(window: AnyWindowHandle, text: String, cx: &mut App) -> bool {
    tell(window, text, true, cx)
}

fn tell(window: AnyWindowHandle, text: String, was_a_look: bool, cx: &mut App) -> bool {
    let opened = cx.try_global::<Opened>().and_then(|opened| opened.0.get(&window.window_id()));
    let Some(settings) = opened.and_then(WeakEntity::upgrade) else { return false };
    settings.update(cx, |settings, cx| settings.say_failed(text, was_a_look, cx));
    true
}

fn inside(settings: &Entity<Settings>, close: &FocusHandle, window: &mut Window, cx: &mut App) -> Div {
    let escaped = settings.clone();
    let (focus, asked) = {
        let settings = settings.read(cx);
        (settings.focus.clone(), settings.is_under_a_question(cx))
    };
    let dim = asked.then(|| {
        // With the question's own dimming under it, half.
        div().id("settings-dim").absolute().inset_0().bg(rgba(theme::OVERLAY_MORE)).test_support()
    });
    let content = head::content(settings, window, cx);
    v_flex()
        .relative()
        .track_focus(&focus)
        .text_size(px(13.))
        // Escape is the page's first, then clears the search, before it closes the window, wherever the focus is.
        .on_action(move |_: &Cancel, window, cx| {
            if !escaped.update(cx, |settings, cx| settings.escape(window, cx)) {
                cx.propagate();
            }
        })
        .child(header(close, window, cx))
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(left::left_list(settings, is_narrow(window), window, cx))
                .child(div().flex_1().min_w_0().min_h_0().child(content)),
        )
        .child(bottom_line(settings, window, cx))
        .children(dim)
}

#[cfg(feature = "test-support")]
pub(crate) mod test_support {
    use gpui_kit::{App, Window};
    use workbench::shortcuts::System;

    use contract::settings::BottomLine;

    use super::shortcuts::Page;
    use super::{caps, head, opened};
    use crate::window::AppWindow;

    fn opened_page(window: &Window, cx: &App) -> Option<gpui_kit::Entity<Page>> {
        opened(window, cx).map(|settings| settings.read(cx).shortcuts.clone())
    }

    /// `None`: Settings is closed.
    pub fn component_lines(window: &Window, cx: &App) -> Option<Vec<String>> {
        opened(window, cx).map(|settings| settings.read(cx).components.lines(window, cx))
    }

    /// Per shown row of the page Components: its name, its switch, and "changed" where it has the bar.
    pub fn component_switches(window: &Window, cx: &App) -> Vec<String> {
        opened(window, cx).map(|settings| settings.read(cx).components.switches(cx)).unwrap_or_default()
    }

    /// What a click on the gear does.
    pub fn open_settings(window: &mut Window, cx: &mut App) {
        let root = gpui_kit::base::Root::read(window, cx).view().clone();
        let workspace = root.downcast::<AppWindow>().expect("the app's window");
        let over = workspace.update(cx, |workspace, cx| workspace.under_settings(cx));
        super::open(over, window, cx);
    }

    /// `None`: Settings is closed. Else the column heads, then per group its name, its grey line and one line per row:
    /// the name, its keys, the grey lines.
    pub fn settings_lines(window: &Window, cx: &App) -> Option<Vec<String>> {
        opened_page(window, cx).map(|page| page.read(cx).lines(cx))
    }

    /// `None`: no row is open. Else the open row's name, its boxes and its sentences.
    pub fn open_row_lines(window: &Window, cx: &App) -> Option<Vec<String>> {
        opened_page(window, cx)?.read(cx).open_lines(window, cx)
    }

    /// The reasons of the open row's buttons that are off.
    pub fn open_row_disabled(window: &Window, cx: &App) -> Vec<String> {
        opened_page(window, cx).map(|page| page.read(cx).open_disabled(cx)).unwrap_or_default()
    }

    /// The name of the open row's stop that has the focus.
    pub fn open_row_focus(window: &Window, cx: &App) -> Option<String> {
        opened_page(window, cx)?.read(cx).open_focus(window)
    }

    /// The controls above the rows and Undo, in the drawn order: each one's label, after it " | on" when it is chosen,
    /// or " | " and the reason when it is off. Empty: Settings is closed.
    pub fn settings_controls(window: &Window, cx: &App) -> Vec<String> {
        opened_page(window, cx).map(|page| page.read(cx).controls(cx)).unwrap_or_default()
    }

    /// The switch's two buttons, each as `settings_controls` writes one, then the grey line.
    pub fn settings_side(window: &Window, cx: &App) -> Vec<String> {
        opened(window, cx).map(|settings| head::side_lines(settings.read(cx), window, cx)).unwrap_or_default()
    }

    /// `None`: Reset All is not asking. Else the question's title, its lines and its buttons, in the drawn order.
    pub fn reset_question(window: &Window, cx: &App) -> Option<Vec<String>> {
        opened_page(window, cx)?.read(cx).question_lines(window, cx)
    }

    /// `None`: no switch is asking. Else the question's title, its text and its buttons, in the drawn order.
    pub fn switch_question(window: &Window, cx: &App) -> Option<Vec<String>> {
        opened(window, cx)?.read(cx).components.question_lines(cx)
    }

    /// The name of what has the focus in Settings or in its question.
    pub fn settings_focus(window: &Window, cx: &App) -> Option<String> {
        let settings = opened(window, cx)?;
        let settings = settings.read(cx);
        if let Some(name) = settings.shortcuts.read(cx).focus_name(window, cx) {
            return Some(name);
        }
        if let Some(name) = settings.components.focus_name(window, cx) {
            return Some(name);
        }
        let search = gpui_kit::Focusable::focus_handle(&settings.search, cx);
        let stops = [
            (&search, "Search"),
            (&settings.nav_focus, "Left list"),
            (&settings.global_side, "Global"),
            (&settings.project_side, "Project"),
            (&settings.ask_focus, "Ask Again"),
            (&settings.undo_focus, "Undo"),
            (&settings.restart_focus, "Restart Now"),
        ];
        stops.into_iter().find_map(|(stop, name)| stop.is_focused(window).then(|| name.to_owned()))
    }

    /// The window tells a failed write, as of its keys files.
    pub fn fail(window: gpui_kit::AnyWindowHandle, text: &str, cx: &mut App) -> bool {
        super::say_failed(window, text.to_owned(), cx)
    }

    /// The label of the bottom line's restart button; `None`: there is no offer.
    pub fn restart_button(window: &Window, cx: &App) -> Option<String> {
        let settings = opened(window, cx)?;
        super::restart_offer(settings.read(cx), cx).map(|(label, _)| label.to_owned())
    }

    /// The texts of the bottom line, as they are drawn. Empty: Settings is closed.
    pub fn bottom_line(window: &Window, cx: &App) -> Vec<String> {
        let line = opened(window, cx).map(|settings| super::said(settings.read(cx), window, cx));
        let texts = match line {
            None => Vec::new(),
            Some(BottomLine::Hint(texts)) => texts,
            Some(BottomLine::Said { text, .. }) => vec![text],
        };
        texts.into_iter().map(String::from).collect()
    }

    /// The key as `system` writes it in a cap.
    pub fn key_caps(key: &str, system: System) -> String {
        caps::drawn(key, system)
    }

    /// The same key in words, its accessible name.
    pub fn key_words(key: &str, system: System) -> String {
        caps::words(key, system)
    }
}
