//! What the window carries out for a key: the acts of the macOS window keys, the tab's close, and the anchor that
//! keeps a focus in the window.

use contract::shortcuts::WindowAct;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use layout::KindId;
use workbench::shortcuts::System;

use super::AppWindow;
use super::close_guard::Leave;
use crate::shortcuts::Shortcuts;
use crate::shortcuts::actions::{
    Carry, CloseTab, FullScreen, Hide, HideOthers, Minimize, NextTab, OpenFolder, OpenProject, PreviousTab, Quit,
    SplitRight,
};

/// App-wide, not on the window's root element: with nothing focused no element gets an action.
pub(super) fn watch(this: WeakEntity<AppWindow>, window: &mut Window, cx: &mut Context<AppWindow>) {
    keep_a_focus(window, cx);
    let cx: &mut App = cx;
    let handle = window.window_handle();
    // The window is busy with the key: the act runs on the next turn.
    fn on<A: Action + Clone>(
        handle: AnyWindowHandle,
        cx: &mut App,
        act: impl Fn(&A, &mut Window, &mut App) + Clone + 'static,
    ) {
        cx.on_action(move |action: &A, cx| {
            let (action, act) = (action.clone(), act.clone());
            cx.defer(move |cx| _ = handle.update(cx, |_, window, cx| act(&action, window, cx)));
        });
    }
    on::<Quit>(handle, cx, {
        let this = this.clone();
        move |_, window, cx| _ = this.update(cx, |this, cx| this.request_close(Leave::Window, window, cx))
    });
    // Every key that acts on what the window shows comes this way.
    fn on_shown<A: Action + Clone>(
        handle: AnyWindowHandle,
        cx: &mut App,
        this: &WeakEntity<AppWindow>,
        act: fn(&mut AppWindow, &A, &mut Window, &mut Context<AppWindow>),
    ) {
        let this = this.clone();
        on::<A>(handle, cx, move |action, window, cx| {
            // An open dialog is about something else than what is behind it.
            if !window.has_active_dialog(cx) {
                let _ = this.update(cx, |this, cx| act(this, action, window, cx));
            }
        });
    }
    on_shown::<CloseTab>(handle, cx, &this, |this, _, window, cx| {
        // A second press on the tab's own question cancels it, which `close_active` does.
        if this.work.read(cx).asks_about_active() || this.clear_way(None, window, cx) {
            this.close_active(window, cx);
        }
    });
    on_shown::<NextTab>(handle, cx, &this, |this, _, window, cx| this.step_tab(true, window, cx));
    on_shown::<PreviousTab>(handle, cx, &this, |this, _, window, cx| this.step_tab(false, window, cx));
    on_shown::<SplitRight>(handle, cx, &this, |this, _, window, cx| {
        if this.clear_way(None, window, cx) {
            this.work.update(cx, |work, cx| work.split_right(cx));
        }
    });
    on_shown::<OpenProject>(handle, cx, &this, |this, _, window, cx| this.open_project(window, cx));
    on_shown::<OpenFolder>(handle, cx, &this, |this, _, window, cx| {
        if this.clear_way(None, window, cx) {
            this.open_dialog(window, cx);
        }
    });
    on_shown::<Carry>(handle, cx, &this, |this, &Carry(act), window, cx| this.carry_out(act, window, cx));
    on::<Minimize>(handle, cx, |_, window, _| window.minimize_window());
    on::<FullScreen>(handle, cx, |_, window, _| window.toggle_fullscreen());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
}

/// With nothing focused no key context is on the path, so no key of the window would act: the anchor takes the
/// focus then. A dialog gives itself the focus back.
fn keep_a_focus(window: &mut Window, cx: &mut Context<AppWindow>) {
    cx.on_focus_lost(window, |_, window, cx| {
        // Another listener may have focused something drawn meanwhile.
        let drawn = window.context_stack().iter().any(|context| context.contains("Window"));
        if !drawn && !window.has_active_dialog(cx) {
            window.focus(&Shortcuts::anchor(cx), cx);
        }
    })
    .detach();
}

impl AppWindow {
    /// The one rule of a window act by key: what is open over the window goes first, as Escape closes it. False
    /// when something has to stay, and then the act does not run. `pressed` is the kind whose icon the key presses.
    fn clear_way(&mut self, pressed: Option<KindId>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !theme::menu::close_all(window, cx) {
            return false;
        }
        self.close_popup(window, cx);
        self.work.update(cx, |work, cx| work.clear_way(pressed, window, cx))
    }

    /// The tab in use, as its x does. Without a tab macOS closes the window, as its apps do.
    fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_tabs = self.work.update(cx, |work, cx| work.ask_close_active(window, cx));
        if !has_tabs && Shortcuts::of(cx).read(cx).system() == System::Macos {
            self.request_close(Leave::Window, window, cx);
        }
    }

    fn step_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.clear_way(None, window, cx) {
            self.work.update(cx, |work, cx| work.select_neighbour(forward, cx));
        }
    }

    /// As the title bar's button, which is not drawn without a folder.
    fn open_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // An open popup stays as it is: clearing the way would close it and open a new one.
        if self.folder.path().is_some() && self.popup.is_none() && self.clear_way(None, window, cx) {
            self.open_popup(window, cx);
        }
    }

    /// What a part's row asks of the window, as the button it stands for does it.
    fn carry_out(&mut self, act: WindowAct, window: &mut Window, cx: &mut Context<Self>) {
        // Without a folder none of the buttons is drawn.
        if self.folder.path().is_none() {
            return;
        }
        let kinds = self.kinds.clone();
        let kind = |key| kinds.by_key(key).map(|kind| kind.id);
        let pressed = match act {
            WindowAct::ClickKind(key) => kind(key),
            _ => None,
        };
        if !self.clear_way(pressed, window, cx) {
            return;
        }
        match act {
            WindowAct::NewItem(key) => {
                if let Some(kind) = kind(key)
                    && let Some(target) = self.work.update(cx, |work, _| work.new_tab_target(kind))
                {
                    self.new_item(kind, target, cx);
                }
            }
            WindowAct::ClickKind(key) => {
                if let Some(kind) = kind(key) {
                    self.work.update(cx, |work, cx| work.press_kind(kind, window, cx));
                }
            }
            WindowAct::FocusSideView => {
                if let Some(focus) = &self.side_focus {
                    window.focus(focus, cx);
                }
            }
        }
    }
}
