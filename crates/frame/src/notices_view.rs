//! Toasts at the bottom right: 420 px wide, stack gap 8, closed by their x or by one of their
//! buttons.

use std::ops::Range;
use std::rc::Rc;

use contract::{NoticeAction, NoticeKey, Tone};
use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::*;
use workbench::Notice;

/// Closes the toast with that id.
pub type Dismiss = Rc<dyn Fn(u64, &mut App)>;

/// The tone and buttons of the notice `id`, posted under `key`.
pub(crate) struct NoticeMarks {
    pub(crate) key: NoticeKey,
    pub(crate) id: u64,
    pub(crate) tone: Tone,
    pub(crate) actions: Vec<NoticeAction>,
}

/// The marks of the notice `id`: the latest, when the same text was posted again. The frame's own notices have none.
pub(crate) fn marks_of(marks: &[NoticeMarks], id: u64) -> Option<&NoticeMarks> {
    marks.iter().rev().find(|mark| mark.id == id)
}

/// The icon of a toast and its colour: what `toasts` draws and what the test query reports.
pub(crate) fn icon_of(marks: Option<&NoticeMarks>) -> (IconName, u32) {
    match marks.map(|mark| mark.tone) {
        Some(Tone::Warning) => (IconName::TriangleAlert, theme::WARNING),
        Some(Tone::Info) => (IconName::Info, theme::ACCENT),
        Some(Tone::Error) | None => (IconName::CircleX, theme::ERROR_ICON),
    }
}

/// A line with its path range in the mono font.
fn with_path(text: &str, range: Option<Range<usize>>, color: u32, window: &Window) -> StyledText {
    let run = |len, font| TextRun { font, color: rgb(color).into(), ..window.text_style().to_run(len) };
    let Some(range) = range else { return StyledText::new(text.to_owned()) };
    let font = window.text_style().font();
    let runs = vec![
        run(range.start, font.clone()),
        run(range.len(), theme::mono_font(window)),
        run(text.len() - range.end, font),
    ];
    StyledText::new(text.to_owned()).with_runs(runs)
}

/// The two lines of a toast with the range of each set in the mono font: what `toasts` draws and what the test query
/// reports.
pub(crate) fn lines(n: &Notice) -> [(&str, Option<Range<usize>>); 2] {
    [(&n.title, n.path.clone()), (&n.detail, n.detail_path.clone())]
}

/// The buttons under a toast's text; a click closes the toast, then acts.
fn action_row(id: u64, actions: &[NoticeAction], dismiss: &Dismiss) -> impl IntoElement {
    h_flex().justify_end().gap(px(8.)).pt_1().children(actions.iter().map(|action| {
        let (dismiss, run) = (dismiss.clone(), action.run.clone());
        let button = Button::new(SharedString::from(format!("toast-action-{id}-{}", action.label)))
            .label(action.label.clone())
            // Toasts are never focused.
            .tab_stop(false)
            .focus_ring(false)
            .on_click(move |_, _, cx| {
                dismiss(id, cx);
                run.run(cx);
            });
        if action.primary { button.primary() } else { button.secondary() }
    }))
}

pub(crate) fn toasts(
    notices: &[Notice],
    marks: &[NoticeMarks],
    dismiss: Dismiss,
    has_kind_strip: bool,
    questions: Vec<AnyElement>,
    window: &Window,
) -> impl IntoElement {
    let bottom = 16. + if has_kind_strip { crate::kind_strip::STRIP_HEIGHT } else { 0. };
    let stack = v_flex().absolute().right(px(16.)).bottom(px(bottom)).w(px(420.)).gap(px(8.)).children(questions);
    stack.children(notices.iter().map(|n| {
        let id = n.id;
        let dismiss = dismiss.clone();
        let marks = marks_of(marks, id);
        let (icon, tint) = icon_of(marks);
        let border = if marks.is_some_and(|mark| mark.tone == Tone::Info) { theme::ACCENT } else { theme::BORDER };
        let actions = marks.filter(|mark| !mark.actions.is_empty()).map(|mark| action_row(id, &mark.actions, &dismiss));
        let [(title, title_path), (detail, detail_path)] = lines(n);
        h_flex()
            // A click on a toast must not reach the panel under it, which would take the focus.
            .occlude()
            .items_start()
            .gap(px(8.))
            .pl(px(12.))
            .pr(px(6.))
            .py(px(10.))
            .rounded(px(4.))
            .bg(rgb(theme::TOAST_BG))
            .border_1()
            .border_color(rgb(border))
            .child(
                div()
                    .id(("toast-icon", id as usize))
                    .test_support()
                    .flex_none()
                    .mt(px(2.))
                    .child(Icon::new(icon).size_4().text_color(rgb(tint))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(div().text_size(px(13.)).text_color(rgb(theme::FG)).child(with_path(
                        title,
                        title_path,
                        theme::FG,
                        window,
                    )))
                    .child(div().text_size(px(12.)).text_color(rgb(theme::FG_MUTED)).child(with_path(
                        detail,
                        detail_path,
                        theme::FG_MUTED,
                        window,
                    )))
                    .children(actions),
            )
            .child(
                Button::new(("toast-close", id as usize))
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip("Close")
                    // Toasts are never focused.
                    .tab_stop(false)
                    .focus_ring(false)
                    .w(px(28.))
                    .h(px(28.))
                    .flex_none()
                    .rounded(px(5.))
                    .on_click(move |_, _, cx| dismiss(id, cx)),
            )
    }))
}
