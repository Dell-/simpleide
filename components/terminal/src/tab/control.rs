//! Who types in a terminal that an agent opened. The user has it from the moment it gets the focus; the agent has it
//! back only after the user's press on the badge in its corner.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, h_flex};
use gpui_kit::*;

use super::{State, TerminalTab};

/// The badge can come under the pointer, by the click that took the terminal or in place of the badge of a tab that is gone:
/// a double click must not press it.
const SOONEST: Duration = Duration::from_millis(500);
/// An agent that waits asks again sooner than this.
const ASKED: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Control {
    /// The user has it.
    taken: bool,
    /// They gave it back, and no agent was told yet.
    returned: bool,
    /// An agent waits for it; ends the word of it.
    asked: Option<Task<()>>,
}

impl TerminalTab {
    /// An agent opened it.
    pub(crate) fn is_for_agents(&mut self) {
        self.control = Some(Control::default());
    }

    pub(crate) fn user_has_it(&self) -> bool {
        !self.has_no_shell() && self.control.as_ref().is_some_and(|control| control.taken)
    }

    pub(crate) fn is_asked_for(&self) -> bool {
        !self.has_no_shell() && self.control.as_ref().is_some_and(|control| control.asked.is_some())
    }

    /// The user gave it back since the last input of an agent.
    pub(crate) fn take_return(&mut self) -> bool {
        self.control.as_mut().is_some_and(|control| std::mem::take(&mut control.returned))
    }

    /// Whoever asks for it waits and asks again; the badge says so meanwhile.
    pub(crate) fn ask_for_it(&mut self, cx: &mut Context<Self>) {
        let Some(control) = &mut self.control else { return };
        if control.asked.is_none() {
            cx.notify();
        }
        control.asked = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ASKED).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(control) = &mut this.control {
                    control.asked = None;
                    cx.notify();
                }
            });
        }));
    }

    /// The user has the focus there.
    pub(crate) fn take(&mut self, cx: &mut Context<Self>) {
        if self.has_no_shell() {
            return;
        }
        let Some(control) = self.control.as_mut().filter(|control| !control.taken) else { return };
        control.taken = true;
        // A line that is not typed yet would come into the user's; whoever asked is told that it was not typed.
        match &mut self.state {
            State::Starting(starting) => starting.held.give_up_command(),
            State::Shell { view, .. } => view.update(cx, |view, _| view.give_up_command()),
            State::NoShell(_) => {}
        }
        cx.notify();
    }

    /// The focus leaves the shell: the next key of the user would take the terminal again, or go into the agent's line.
    fn give_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(control) = &mut self.control else { return };
        *control = Control { returned: true, ..Control::default() };
        window.focus(&self.beside, cx);
        cx.notify();
    }

    /// Around the terminal while an agent waits for it: seen when a program draws under the badge. The pointer goes through.
    pub(super) fn frame(&self) -> Option<Div> {
        let shown = self.user_has_it() && self.is_asked_for();
        // Over the panel's padding (8 and 4 px), so that it cuts no letter.
        let frame = || div().absolute().left(px(-8.)).top(px(-4.)).right_0().bottom_0();
        shown.then(|| frame().border_2().border_color(rgb(theme::WARNING)))
    }

    pub(super) fn badge(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let control = self.control.as_ref().filter(|_| self.user_has_it())?;
        let asked = control.asked.is_some();
        // Kept for as long as the badge is drawn, so it starts again each time the badge comes.
        let open = window.use_keyed_state(("terminal-return-open", cx.entity_id()), cx, |_, cx| {
            cx.spawn(async move |open, cx| {
                cx.background_executor().timer(SOONEST).await;
                let _ = open.update(cx, |open, cx| {
                    *open = true;
                    cx.notify();
                });
            })
            .detach();
            false
        });
        let words = if asked { "An agent asks for this terminal" } else { "You have this terminal" };
        let (fill, ink) = if asked { (theme::BADGE_BG, theme::BADGE_FG) } else { (theme::ACCENT, theme::FG_STRONG) };
        let mark = div().font_weight(FontWeight::BOLD).child("!");
        let robot = Icon::new(IconName::Bot).size(px(16.)).text_color(rgb(ink));
        let open = *open.read(cx);
        let look = ButtonCustomVariant::new(cx)
            .foreground(rgb(theme::FG_STRONG).into())
            .hover(rgb(theme::INPUT_BORDER).into())
            .active(rgb(theme::BG_CHROME).into());
        // The kit draws a custom button's own colour nearly transparent, so the fill is set here.
        let button = Button::new("terminal-return")
            .custom(look)
            .bg(rgb(theme::BG_MAIN))
            .text_color(rgb(if open { theme::FG_STRONG } else { theme::FG_MUTED }))
            .h(px(24.))
            .label("Return to Agent")
            .disabled(!open)
            .on_click(cx.listener(|this, _, window, cx| this.give_back(window, cx)));
        Some(
            h_flex()
                .id("terminal-badge")
                .test_support()
                .occlude()
                .absolute()
                .top(px(8.))
                .right(px(16.))
                .gap(px(8.))
                .pl(px(10.))
                .pr(px(4.))
                .py(px(4.))
                .bg(rgb(fill))
                .border_1()
                .border_color(rgb(theme::BG_MAIN))
                .rounded(px(4.))
                .shadow_lg()
                .text_size(px(13.))
                .text_color(rgb(ink))
                // A press beside the button is not one on the shell.
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(h_flex().gap(px(2.)).child(robot).child(mark))
                .child(
                    div()
                        .id(if asked { "terminal-asked" } else { "terminal-yours" })
                        .test_support()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(words),
                )
                .child(button),
        )
    }
}
