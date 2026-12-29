//! What stands above a page's content: the switch Global / Project with the page's buttons, and the grey line.

use contract::settings::{Levels, PageLine, SettingsLevel};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;

use super::host::Settings;
use super::controls::{Control, unless};
use super::{chosen, is_low, page_pad};
use crate::shortcuts::{ProjectSide, Shortcuts};
use crate::window::outlined_button;

pub(super) const ASK_AGAIN: &str = "Ask Again…";

pub(super) fn control(shortcuts: &Shortcuts, level: SettingsLevel) -> Control {
    if level == SettingsLevel::Global {
        return Control { label: "Global".to_owned(), off: None };
    }
    let off = match shortcuts.project() {
        ProjectSide::Of(_) => return Control { label: format!("Project: {}", shortcuts.project_name()), off: None },
        ProjectSide::NoFolder => "Project: no project is open",
        ProjectSide::NotUsed => "Project: settings kept in projects are not used and not saved",
    };
    Control { label: "Project".to_owned(), off: Some(off) }
}

fn text_of(line: &PageLine) -> &SharedString {
    match line {
        PageLine::Usual(text) | PageLine::NotUsed(text) | PageLine::CannotRead(text) => text,
    }
}

fn line(settings: &Settings, window: &Window, cx: &App) -> PageLine {
    settings.chosen_page().page.line(&settings.state(window, cx), cx)
}

/// The line as it is drawn; none for the usual one in a low window.
pub(super) fn drawn_line(settings: &Settings, window: &Window, cx: &App) -> Option<PageLine> {
    Some(line(settings, window, cx)).filter(|line| !is_low(window) || !matches!(line, PageLine::Usual(_)))
}

/// The line that a low window does not draw, for the tooltip of the chosen side's button.
pub(super) fn unseen_line(
    settings: &Settings,
    level: SettingsLevel,
    window: &Window,
    cx: &App,
) -> Option<SharedString> {
    let line = (is_low(window) && settings.level == level).then(|| line(settings, window, cx))?;
    matches!(line, PageLine::Usual(_)).then(|| text_of(&line).clone())
}

fn side_button(settings: &Entity<Settings>, level: SettingsLevel, window: &Window, cx: &App) -> Div {
    let this = settings.read(cx);
    let (id, focus) = match level {
        SettingsLevel::Project => ("settings-side-project", &this.project_side),
        SettingsLevel::Global => ("settings-side-global", &this.global_side),
    };
    let control = control(Shortcuts::of(cx).read(cx), level);
    let clicked = settings.clone();
    let button = Button::new(id).h(px(28.)).min_w_0().max_w_full().on_click(move |_, window, cx| {
        clicked.update(cx, |settings, cx| settings.choose_level(level, window, cx));
    });
    let button = chosen(button, this.level == level);
    let button = match (unseen_line(this, level, window, cx), level, control.off) {
        (Some(sentence), _, _) => button.tooltip(sentence),
        (None, SettingsLevel::Project, None) => button.tooltip(control.label.clone()),
        (None, _, off) => unless(off, button),
    };
    let button =
        button.accessibility_label(control.label.clone()).child(div().min_w_0().truncate().child(control.label));
    let wrapped = outlined_button(id, focus, button, theme::OUTLINE_OUTSIDE, window, cx);
    if level == SettingsLevel::Project { wrapped.min_w_0() } else { wrapped.flex_none() }
}

fn ask_button(settings: &Entity<Settings>, window: &Window, cx: &App) -> Div {
    let clicked = settings.clone();
    let button = Button::new("settings-ask-again")
        .link()
        .label(ASK_AGAIN)
        .h(px(28.))
        .on_click(move |_, _, cx| clicked.update(cx, |settings, cx| settings.ask_again(cx)));
    let focus = &settings.read(cx).ask_focus;
    outlined_button("settings-ask-again", focus, button, theme::OUTLINE_INSIDE, window, cx).flex_none()
}

fn grey_line(settings: &Entity<Settings>, line: &PageLine, window: &Window, cx: &App) -> impl IntoElement + use<> {
    let sign = matches!(line, PageLine::CannotRead(_)).then(|| {
        let sign = Icon::new(Lucide::TriangleAlert).size(px(14.)).text_color(rgb(theme::WARNING));
        div().id("settings-grey-warning").flex_none().child(sign).test_support()
    });
    let whole = text_of(line).clone();
    let text = div()
        .id("settings-grey-text")
        .flex_1()
        .min_w_0()
        .child(div().truncate().child(whole.clone()))
        .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx));
    h_flex()
        .id("settings-grey")
        .h(px(28.))
        .flex_none()
        .min_w_0()
        .gap(px(8.))
        .px(page_pad(window))
        .text_color(rgb(theme::FG_MUTED))
        .children(sign)
        .child(text)
        .children(settings.read(cx).offers_ask_again(window, cx).then(|| ask_button(settings, window, cx)))
        .test_support()
}

/// The chosen page with what the window draws above it.
pub(super) fn content(settings: &Entity<Settings>, window: &mut Window, cx: &mut App) -> Div {
    let (page, levels, state, line) = {
        let settings = settings.read(cx);
        let chosen = settings.chosen_page();
        (chosen.page.clone(), chosen.levels, settings.state(window, cx), drawn_line(settings, window, cx))
    };
    let own = page.controls(&state, window, cx);
    let heads = page.heads(&state, window, cx);
    let row = || h_flex().h(px(44.)).flex_none().justify_between().gap(px(6.)).px(page_pad(window));
    let controls = match levels {
        Levels::Global => own.map(|own| row().child(div().flex_1().min_w_0().child(own))),
        Levels::GlobalAndProject { .. } => {
            let side = |level| side_button(settings, level, window, cx);
            let switch = h_flex().min_w_0().gap(px(6.));
            let switch = switch.child(side(SettingsLevel::Global)).child(side(SettingsLevel::Project));
            Some(row().child(switch).children(own))
        }
    };
    let line = line.map(|line| grey_line(settings, &line, window, cx));
    v_flex()
        .size_full()
        .line_height(px(19.))
        .children(controls)
        // Drawn above the heads and painted after them: Tab goes to a button in the heads before the line's.
        .child(v_flex().flex_col_reverse().flex_none().children(heads).children(line))
        .child(div().flex_1().min_h_0().child(page.view()))
}

/// The lines of `test_support::settings_side`.
#[cfg(feature = "test-support")]
pub(super) fn side_lines(settings: &Settings, window: &Window, cx: &App) -> Vec<String> {
    let button = |level| {
        let line = super::controls::written(control(Shortcuts::of(cx).read(cx), level), settings.level == level);
        match unseen_line(settings, level, window, cx) {
            Some(sentence) => format!("{line} | {sentence}"),
            None => line,
        }
    };
    let grey = drawn_line(settings, window, cx).map(|line| text_of(&line).to_string());
    let ask = settings.offers_ask_again(window, cx).then(|| ASK_AGAIN.to_owned());
    let buttons = [button(SettingsLevel::Global), button(SettingsLevel::Project)];
    buttons.into_iter().chain(grey).chain(ask).collect()
}
