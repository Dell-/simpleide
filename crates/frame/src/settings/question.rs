//! A page's question, in a `Dialog` of its own over Settings: the acts first, Cancel focused in the corner; Escape and
//! a click beside it are Cancel.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogEntrance, DialogFooter, DialogId};
use gpui_kit::component::{Disableable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::controls::drop_held_press;

pub(super) const CANCEL: &str = "Cancel";

/// Held by the question's `Dialog` alone, so it is gone once that closes.
pub(super) struct Question {
    accept: FocusHandle,
    second: FocusHandle,
    cancel: FocusHandle,
}

impl Question {
    /// The label of the button that has the focus; `accept` and `second` are those of the acts.
    #[cfg(feature = "test-support")]
    pub(super) fn focus_name(&self, accept: String, second: Option<String>, window: &Window) -> Option<String> {
        if self.cancel.is_focused(window) {
            return Some(CANCEL.to_owned());
        }
        if self.second.is_focused(window) {
            return second;
        }
        self.accept.is_focused(window).then_some(accept)
    }
}

pub(super) struct Words {
    pub(super) title: String,
    pub(super) body: Div,
    pub(super) accept: String,
    /// Why the act cannot be taken: its button is disabled and says this.
    pub(super) refused: Option<&'static str>,
    pub(super) second: Option<Second>,
}

pub(super) type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// Another act, between the first and Cancel.
pub(super) struct Second {
    pub(super) id: &'static str,
    pub(super) label: String,
    pub(super) run: Act,
}

/// Opens the question; `words` are read at each frame, and `None` leaves it empty. `ids` are those of the two buttons,
/// the act's first.
pub(super) fn open(
    ids: [&'static str; 2],
    words: impl Fn(&mut Window, &mut App) -> Option<Words> + 'static,
    yes: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> (WeakEntity<Question>, DialogId) {
    let question = cx.new(|cx| {
        let [accept, second, cancel] = std::array::from_fn(|_| cx.focus_handle().tab_stop(true));
        Question { accept, second, cancel }
    });
    let held = question.downgrade();
    // The frame already drawn still dims Settings.
    window.observe_release(&question, cx, |_, window, _| window.refresh()).detach();
    let first = Cell::new(true);
    let yes = Rc::new(move |window: &mut Window, cx: &mut App| {
        window.close_dialog(cx);
        yes(window, cx);
    });
    let dialog = window.open_dialog(cx, move |dialog, window, cx| {
        let (accept, second, cancel) = {
            let question = question.read(cx);
            (question.accept.clone(), question.second.clone(), question.cancel.clone())
        };
        if first.replace(false) {
            cancel.focus(window, cx);
        }
        let Some(words) = words(window, cx) else { return dialog };
        let refused = words.refused;
        let other = words.second.as_ref().map(|other| {
            let run = other.run.clone();
            let act: Act = Rc::new(move |window, cx| {
                window.close_dialog(cx);
                run(window, cx);
            });
            act
        });
        let enter = {
            let (accept, second, yes, other) = (accept.clone(), second.clone(), yes.clone(), other.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                match &other {
                    Some(other) if second.is_focused(window) => other(window, cx),
                    _ if refused.is_none() && accept.is_focused(window) => yes(window, cx),
                    _ => window.close_dialog(cx),
                }
                false
            }
        };
        let button = |id: &'static str, label: String, focus: &FocusHandle| {
            Button::new(id).label(label).track_focus(focus).h(px(28.))
        };
        let yes = yes.clone();
        let accept_button = button(ids[0], words.accept, &accept)
            .primary()
            .disabled(refused.is_some())
            .when_some(refused, |button, why| button.tooltip(why))
            .on_click(move |_, window, cx| yes(window, cx));
        let second_button = words.second.zip(other).map(|(words, other)| {
            button(words.id, words.label, &second).on_click(move |_, window, cx| other(window, cx))
        });
        let cancel_button =
            button(ids[1], CANCEL.to_owned(), &cancel).on_click(|_, window, cx| window.close_dialog(cx));
        let buttons = DialogFooter::new().child(accept_button).children(second_button).child(cancel_button);
        let width = px(460.).min(window.viewport_size().width - px(32.));
        dialog
            .title(words.title)
            .w(width)
            // 130 under the window's top: the kit moves a second dialog 16 down.
            .margin_top(px(114.))
            .entrance(DialogEntrance::None)
            .close_button(false)
            .on_ok(enter)
            .child(words.body)
            .footer(div().capture_key_down(drop_held_press).child(buttons))
    });
    (held, dialog)
}
