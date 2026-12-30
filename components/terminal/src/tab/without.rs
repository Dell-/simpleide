//! What a tab says where it has no screen: its two lines and, where there is something to do about it, its buttons.

use std::time::Duration;

use contract::CloseItem;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::Disableable as _;
use gpui_kit::*;

use super::{State, TabEvent, TerminalTab};

/// A button that was just shown takes no press: it may have been meant for what stood there before.
const SOONEST_PRESS: Duration = Duration::from_secs(1);

#[derive(Clone, Copy)]
pub(super) enum Without {
    NotStarted,
    HostLost,
    Taken,
    /// With the session and the shell's pid it waits for.
    InOldWindow(u32, u32),
    NotKept,
    /// Only what a given-up tab shows: its wait goes on.
    NotBack,
}

impl TerminalTab {
    pub(super) fn lines(&self, why: Without) -> [String; 2] {
        let names = self.label.borrow();
        let label = names.shown();
        let (first, second) = match why {
            Without::NotStarted => (
                format!("{label} did not start."),
                "Restart Terminal tries again and says why if it fails; Close Terminal closes this tab.",
            ),
            Without::HostLost => (
                format!("{label} ended because the terminal host stopped."),
                "Its programs have ended. Restart Terminal starts a new shell in this tab; Close Terminal closes it.",
            ),
            Without::Taken => (
                format!("{label} was taken over by another program."),
                "Its programs keep running there. Restart Terminal starts a new shell in this tab; Close Terminal \
                 closes it.",
            ),
            Without::NotKept => (
                if self.writer_gone.get() {
                    format!("Cannot bring back {label}: its shell has ended.")
                } else {
                    format!("Cannot bring back {label}: its shell ended during the restart.")
                },
                "Its programs have ended. Restart Terminal starts a new shell in this tab; Close Terminal closes it.",
            ),
            Without::InOldWindow(..) if self.writer_gone.get() => (
                format!("{label} is not back yet."),
                "Try Again brings it back.",
            ),
            Without::InOldWindow(..) => {
                (format!("{label} is still in the old window."), "Its programs keep running there.")
            }
            Without::NotBack => (
                format!("{label} is not back yet."),
                "simple-ide keeps trying and does not end its programs; Close Terminal ends them.",
            ),
        };
        [first, second.into()]
    }

    pub(super) fn waiting_lines(&self) -> Option<[String; 2]> {
        let State::Starting(starting) = &self.state else { return None };
        if starting.restores.is_none() || !starting.says || starting.given_up {
            return None;
        }
        let (back, all) = starting.back;
        let count = if all > 1 { format!(" {back} of {all} terminals are back.") } else { String::new() };
        let first = format!("Bringing back {}\u{2026}", self.label.borrow().shown());
        Some([first, format!("Its programs keep running.{count}")])
    }

    pub(super) fn waiting_words(&self) -> Option<Div> {
        let [first, second] = self.waiting_lines()?;
        let words = div().mt(px(14.)).text_size(px(13.)).text_center();
        Some(
            words
                .child(line("terminal-waiting-state", theme::FG, first))
                .child(line("terminal-waiting-count", theme::FG_MUTED, second)),
        )
    }

    pub(super) fn without_shell(&self, why: Without, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let [first, second] = self.lines(why);
        div()
            .id("terminal-not-started")
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(theme::BG_MAIN))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_size(px(13.))
            .text_center()
            .child(line("terminal-not-started-state", theme::FG, first))
            .child(line("terminal-not-started-ways", theme::FG_MUTED, second))
            .children(self.buttons(why, window, cx))
            .into_any_element()
    }

    /// The one that repairs, then Close Terminal where the tab's close is one of the ways out.
    fn buttons(&self, why: Without, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let (id, label) = match why {
            Without::HostLost | Without::NotKept => ("terminal-restart", "Restart Terminal"),
            Without::NotBack | Without::InOldWindow(..) => ("terminal-try-again", "Try Again"),
            Without::NotStarted | Without::Taken => return None,
        };
        // Kept while the button is drawn, so the time starts again each time it is shown.
        let open = window.use_keyed_state((id, cx.entity_id()), cx, |_, cx| {
            cx.spawn(async move |open, cx| {
                cx.background_executor().timer(SOONEST_PRESS).await;
                let _ = open.update(cx, |open, cx| {
                    *open = true;
                    cx.notify();
                });
            })
            .detach();
            false
        });
        let open = *open.read(cx);
        let button = |id: &'static str, label: &'static str| {
            Button::new(id).label(label).h(px(28.)).disabled(!open)
        };
        let repair = button(id, label).primary().on_click(cx.listener(move |this, _, window, cx| {
            // The button goes with the press: the focus must not go with it.
            window.focus(&this.focus, cx);
            match why {
                Without::NotBack => {
                    this.try_again(cx);
                    cx.emit(TabEvent::TriedAgain);
                }
                Without::InOldWindow(..) => cx.emit(TabEvent::TakeAsked),
                _ => cx.emit(TabEvent::Restart),
            }
        }));
        let close = (!matches!(why, Without::InOldWindow(..))).then(|| {
            button("terminal-close", "Close Terminal")
                .secondary()
                .on_click(cx.listener(|this, _, window, cx| this.focus.dispatch_action(&CloseItem, window, cx)))
        });
        Some(div().flex().mt(px(14.)).gap(px(12.)).child(repair).children(close))
    }
}

fn line(id: &'static str, color: u32, text: String) -> impl IntoElement {
    div().id(id).test_support().mx(px(20.)).text_color(rgb(color)).child(text)
}
