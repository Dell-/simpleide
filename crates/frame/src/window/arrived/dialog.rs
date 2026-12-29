//! The look of the question about settings that arrived.

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogEntrance, DialogFooter, DialogId};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{IconName, h_flex, v_flex};
use workbench::arrived_text::ArrivedQuestion;

use super::*;

const WIDTH: f32 = 440.;
/// The buttons take no press for this long, so that a double click or what is typed for a terminal does not answer.
const ARMING: Duration = Duration::from_millis(500);
const CLOSE_TOOLTIP: &str = "Close Window Without an Answer";

/// The `Dialog`'s content; its title and buttons are built from it too.
pub(super) struct Body {
    pub(super) words: ArrivedQuestion,
    /// The buttons act and Tab reaches them.
    pub(super) armed: bool,
    pub(super) arming: Option<Task<()>>,
    pub(super) restore: FocusHandle,
    pub(super) accept: FocusHandle,
    pub(super) defaults: FocusHandle,
    /// The x, which only the question of an opening has.
    pub(super) close: Option<FocusHandle>,
}

impl Render for Body {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The time starts at the first draw: a window that is hidden draws nothing.
        self.arming.get_or_insert_with(|| {
            cx.spawn(async move |body, cx| {
                cx.background_executor().timer(ARMING).await;
                let _ = body.update(cx, |body, cx| {
                    body.armed = true;
                    cx.notify();
                });
            })
        });
        let words = &self.words;
        let mono = theme::mono_font(window);
        let line = || div().h(px(19.)).whitespace_nowrap();
        let paths = words.rows.iter().enumerate().map(|(number, (_, path))| {
            let whole = SharedString::from(path);
            line()
                .id(("arrived-path", number))
                .w_full()
                .overflow_hidden()
                .text_ellipsis_middle()
                .font(mono.clone())
                .text_color(rgb(theme::FG_MUTED))
                .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
                .child(path.clone())
        });
        let rows = h_flex()
            .items_start()
            .gap(px(16.))
            .child(v_flex().flex_none().children(words.rows.iter().map(|(what, _)| line().child(*what))))
            .child(v_flex().flex_1().min_w_0().children(paths));
        v_flex()
            .gap(px(8.))
            .text_size(px(13.))
            .line_height(px(19.))
            .child(words.body)
            .child(v_flex().child(rows).children(words.more.clone()))
            .children(words.paragraphs.iter().map(|text| div().text_color(rgb(theme::FG_MUTED)).child(text.clone())))
    }
}

/// A press that begins while the buttons take none is stopped: let go later, it would answer.
fn pressable(armed: bool, button: Button) -> Div {
    div().when(!armed, |it| it.capture_any_mouse_down(|_, _, cx| cx.stop_propagation())).child(button)
}

pub(super) fn show(body: Entity<Body>, this: WeakEntity<AppWindow>, window: &mut Window, cx: &mut App) -> DialogId {
    window.open_dialog(cx, move |dialog, _, cx| {
        let content = body.read(cx);
        let armed = content.armed;
        let answer = |choice: Choice| {
            let this = this.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.answer_arrived(choice, window, cx));
            }
        };
        let button = |id: &'static str, label: &'static str, focus: &FocusHandle| {
            Button::new(id).label(label).track_focus(focus).tab_stop(armed).h(px(28.)).min_w(px(72.))
        };
        let footed = |id, label, focus, choice| pressable(armed, button(id, label, focus).on_click(answer(choice)));
        let restore =
            content.words.restore.map(|label| footed("arrived-restore", label, &content.restore, Choice::Restore));
        let accept = footed("arrived-use", content.words.accept, &content.accept, Choice::Use);
        let defaults = footed("arrived-stay", content.words.defaults, &content.defaults, Choice::Stay);
        let close = content.close.as_ref().map(|focus| {
            let this = this.clone();
            let x = Button::new("arrived-close")
                .ghost()
                .icon(IconName::Close)
                .tooltip(CLOSE_TOOLTIP)
                .track_focus(focus)
                .tab_stop(armed)
                // It is drawn before the buttons and Tab reaches it after them.
                .tab_index(1)
                .w(px(28.))
                .h(px(28.))
                .mr(px(-8.))
                .flex_none()
                .on_click(move |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.close_unanswered(window, cx));
                });
            pressable(armed, x).flex_none()
        });
        // The x stands 8 px from the edges, inside what the kit clips: the padding above is split with the title's.
        let title = h_flex()
            .items_start()
            .child(
                div().flex_1().min_w_0().pt(px(6.)).mb(px(-2.)).line_height(px(20.)).child(content.words.title.clone()),
            )
            .children(close);
        dialog
            .title(title)
            .w(px(WIDTH))
            .pt(px(10.))
            .entrance(DialogEntrance::None)
            .close_button(false)
            .overlay_closable(false)
            .keyboard(false)
            // Enter with no button focused chooses nothing.
            .on_ok(|_, _, _| false)
            .on_cancel(|_, _, _| false)
            .child(body.clone())
            .footer(DialogFooter::new().mt(px(6.)).children(restore).child(accept).child(defaults))
    })
}
