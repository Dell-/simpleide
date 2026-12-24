//! The mouse of the terminal view: reports to a program that asked for it (xterm), else the
//! selection and the scrolling of our own. Shift always keeps the mouse for us.

use gpui_kit::*;
use terminal::{Key, Modifiers, MouseAction, MouseEvent, PointerButton, Scroll};

use super::{LINE_HEIGHT, Pressed, TerminalView};

/// GPUI counts a wheel notch as 3 lines; xterm and VTE send one report per notch.
const LINES_PER_NOTCH: f32 = 3.;

impl TerminalView {
    /// A report from a view scrolled back jumps to the bottom, which needs a repaint.
    fn send_mouse(
        &mut self,
        button: PointerButton,
        action: MouseAction,
        mods: gpui_kit::Modifiers,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let (row, col) = self.grid.get().cell_at(at);
        // Shift never reaches the program: the press it answers was sent without it.
        let mods = Modifiers { shift: false, ctrl: mods.control, alt: mods.alt };
        let scrolled_back = self.session.scrolled_back();
        self.session.report_mouse(&MouseEvent { button, action, mods, row, col });
        if scrolled_back {
            self.scroll_carry = 0.;
            cx.notify();
        }
    }

    /// The program has the mouse and Shift does not keep it for our selection.
    fn program_has_mouse(&self, mods: gpui_kit::Modifiers) -> bool {
        !mods.shift && self.session.mouse_tracking().is_some()
    }

    pub(super) fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let for_menu = event.button == MouseButton::Right && !self.program_has_mouse(event.modifiers);
        // The press that closes the menu does nothing else.
        if self.menu.is_some() && !for_menu {
            return;
        }
        window.focus(&self.focus, cx);
        cx.emit(Pressed);
        if for_menu {
            // Else the press would take the focus from the menu for the terminal it is on.
            window.prevent_default();
            self.open_menu(event.position, window, cx);
            return;
        }
        // The release may go to another window: neither a drag nor a reported press outlives the activation.
        self._deactivation = Some(cx.observe_window_activation(window, |this, window, _| {
            if !window.is_window_active() {
                this.held = None;
                this.drag_from = None;
                this.reported_press = None;
            }
        }));
        if !self.hold(event, cx) {
            self.press(event, cx);
        }
    }

    /// A press that opens no file: the program's, else the start of a selection.
    pub(super) fn press(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if self.program_has_mouse(event.modifiers) {
            self.reported_press = Some(event.button);
            self.send_mouse(
                pointer_button(Some(event.button)),
                MouseAction::Press,
                event.modifiers,
                event.position,
                cx,
            );
            // The repaint registers the window-level motion listener of the held press.
            cx.notify();
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        self.drag_from = Some(self.grid.get().cell_at(event.position));
        // A click without a drag clears the selection.
        if self.session.select_clear() {
            cx.notify();
        }
    }

    pub(super) fn on_mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.open_held(event, cx) {
            return;
        }
        if event.button == MouseButton::Left {
            self.drag_from = None;
        }
        if self.reported_press == Some(event.button) {
            self.reported_press = None;
            self.send_mouse(
                pointer_button(Some(event.button)),
                MouseAction::Release,
                event.modifiers,
                event.position,
                cx,
            );
            // The repaint drops the window-level motion listener of the held press.
            cx.notify();
        }
    }

    pub(super) fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        // A release the window never saw leaves no press to hold.
        if event.pressed_button != Some(MouseButton::Left) {
            self.held = None;
        }
        if self.still_held(event.position, cx) {
            return;
        }
        let cell = self.grid.get().cell_at(event.position);
        if event.pressed_button.is_none() {
            self.point_at(cell, cx);
        }
        if self.program_has_mouse(event.modifiers) {
            // A program hears of motion only when the cell changes.
            if self.last_motion != Some(cell) {
                self.last_motion = Some(cell);
                let button = pointer_button(event.pressed_button);
                self.send_mouse(button, MouseAction::Motion, event.modifiers, event.position, cx);
            }
            return;
        }
        self.last_motion = None;
        // A release the window never saw (another program had the pointer) must not leave the drag alive.
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag_from = None;
        }
        let Some((row, col)) = self.drag_from else { return };
        let (to_row, to_col) = cell;
        self.session.select_start(row, col);
        self.session.select_to(to_row, to_col);
        cx.notify();
    }

    pub(super) fn on_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        // GPUI's `Lines` already count a wheel notch as 3 lines.
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / LINE_HEIGHT,
        };
        let reported = self.program_has_mouse(event.modifiers);
        // A touchpad sends many events under one line: the rest is kept, but not across a turn of direction.
        if lines * self.scroll_carry < 0. {
            self.scroll_carry = 0.;
        }
        self.scroll_carry += lines;
        let step = if reported { LINES_PER_NOTCH } else { 1. };
        let whole = (self.scroll_carry / step).trunc();
        self.scroll_carry -= whole * step;
        if whole == 0. {
            return;
        }
        let whole = whole as i32;
        let up = whole > 0;
        if reported {
            let button = if up { PointerButton::WheelUp } else { PointerButton::WheelDown };
            for _ in 0..whole.abs() {
                self.send_mouse(button, MouseAction::Press, event.modifiers, event.position, cx);
            }
            return;
        }
        // Shift always scrolls our scrollback (xterm); otherwise the alternate screen has no scrollback.
        if !event.modifiers.shift && self.session.alternate_scroll() {
            // The wheel moves the program's own cursor (alternate scroll).
            let key = if up { Key::Up } else { Key::Down };
            for _ in 0..whole.abs() {
                self.session.send_key(&key, Modifiers::default());
            }
            return;
        }
        self.session.scroll(Scroll::Lines(whole));
        cx.notify();
    }
}

fn pointer_button(button: Option<MouseButton>) -> PointerButton {
    match button {
        Some(MouseButton::Left) => PointerButton::Left,
        Some(MouseButton::Middle) => PointerButton::Middle,
        Some(MouseButton::Right) => PointerButton::Right,
        _ => PointerButton::None,
    }
}
