//! The empty state: the line, one button per kind that has one, doing what the kind's icon does, then
//! the way back. With no kind at all there is no button and no way back: nothing in the build can open an item.

use gpui_kit::assets::IconName as Lucide;
use layout::{KindId, KindState};
use workbench::kind_text;
use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{GONE_REASON, NO_ROOM, NewAt, WorkArea, WorkAreaEvent};
use crate::kinds::Kind;

const HINT: &str = "Or use the icons in the strip below.";
const NOTHING_CAN_OPEN: &str = "Nothing can open here: every part that opens in this area is off.";

struct EmptyButton {
    kind: Kind,
    label: String,
    /// For a hidden kind, how many it has.
    running: Option<String>,
}

impl WorkArea {
    /// The buttons in strip order: a hidden kind is shown, an absent one makes an item. A hint kind makes none.
    fn empty_buttons(&self) -> Vec<EmptyButton> {
        let button = |kind: Kind| {
            if self.layout.kind_state(kind.id) != KindState::Absent {
                let count = self.count(kind.id);
                let running =
                    if kind.is_hint() { kind_text::hidden_empty_count(count) } else { format!("{count} running") };
                Some(EmptyButton { kind, label: format!("Show {}", kind.name), running: Some(running) })
            } else {
                (!kind.is_hint()).then(|| EmptyButton { kind, label: format!("New {}", kind.name), running: None })
            }
        };
        self.kinds.all().iter().copied().filter_map(button).collect()
    }

    fn is_hidden_kind(&self, kind: KindId) -> bool {
        self.layout.kind_state(kind) != KindState::Absent
    }

    /// A new item needs the folder, hidden panels room for all of them.
    fn button_enabled(&self, kind: KindId) -> bool {
        if self.is_hidden_kind(kind) { self.fits_show_all(kind) } else { !self.gone }
    }

    fn enabled_button(&self) -> Option<KindId> {
        self.empty_buttons().iter().map(|button| button.kind.id).find(|kind| self.button_enabled(*kind))
    }

    #[cfg(feature = "test-support")]
    pub fn empty_state_enabled(&self) -> bool {
        self.enabled_button().is_some()
    }

    /// Where the focus rests with nothing shown: the first enabled button, else a kind's icon.
    pub(super) fn empty_target(&self) -> FocusHandle {
        if let Some(kind) = self.enabled_button() {
            return self.empty_focus[kind.0 as usize].clone();
        }
        let first = self.empty_buttons().first().map(|button| button.kind).or(self.kinds.all().first().copied());
        first.map_or_else(|| self.empty_focus[0].clone(), |kind| self.icon_focus[kind.id.0 as usize].clone())
    }

    pub(super) fn disabled_button_has_focus(&self, window: &Window) -> bool {
        self.empty_buttons().iter().any(|button| {
            let focused = self.empty_focus[button.kind.id.0 as usize].is_focused(window);
            focused && !self.button_enabled(button.kind.id)
        })
    }

    /// The button does what its kind's icon does and shows every hidden panel at once.
    fn click_empty(&mut self, kind: KindId, cx: &mut Context<Self>) {
        if !self.button_enabled(kind) {
            return;
        }
        if self.is_hidden_kind(kind) {
            self.layout.show_all(kind);
            self.refocus = true;
            cx.notify();
        } else {
            cx.emit(WorkAreaEvent::New(kind, NewAt::Open));
        }
    }

    fn headline(&self) -> &'static str {
        if self.kinds.all().is_empty() {
            return NOTHING_CAN_OPEN;
        }
        if self.has_panel() { "All panels are hidden." } else { "Nothing is open." }
    }

    /// The last line: the way to the kinds' items, which for an absent hint kind is the tree's.
    fn last_line(&self) -> Option<&'static str> {
        let kinds = self.kinds.all();
        if kinds.iter().any(|kind| kind.is_hint() && !self.is_hidden_kind(kind.id)) {
            return Some(kind_text::absent_empty_line(self.side.registered));
        }
        (!kinds.is_empty()).then_some(HINT)
    }

    #[cfg(feature = "test-support")]
    /// Every line the empty state shows, top to bottom (a button's label counts as a line).
    pub fn empty_lines(&self) -> Vec<String> {
        let mut lines = vec![self.headline().to_string()];
        let buttons = self.empty_buttons().into_iter();
        lines.extend(buttons.flat_map(|button| [Some(button.label), button.running]).flatten());
        lines.extend(self.last_line().map(str::to_string));
        lines
    }

    /// A button carries its words as a label: a tooltip only where it adds the reason it is disabled.
    fn button_tooltip(&self, kind: Kind) -> Option<String> {
        if self.button_enabled(kind.id) {
            return None;
        }
        let (action, reason) = if self.is_hidden_kind(kind.id) { ("Show", NO_ROOM) } else { ("New", GONE_REASON) };
        Some(format!("{action} {}: {reason}", kind.name))
    }

    #[cfg(feature = "test-support")]
    pub fn empty_tooltip(&self) -> Option<String> {
        self.empty_buttons().iter().find_map(|button| self.button_tooltip(button.kind))
    }

    pub(super) fn empty_view(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = |text: String| div().text_size(px(13.)).text_color(rgb(theme::FG_MUTED)).child(text);
        let buttons = self.empty_buttons().into_iter().map(|EmptyButton { kind, label, running }| {
            let hidden = self.is_hidden_kind(kind.id);
            let id = format!("{}-{}-empty", if hidden { "show" } else { "new" }, kind.key);
            let focus = &self.empty_focus[kind.id.0 as usize];
            let button = Button::new(id)
                .secondary()
                .focus_ring(false)
                .icon(if hidden { kind.icon } else { Lucide::Plus })
                .label(label)
                .when_some(self.button_tooltip(kind), |button, tooltip| button.tooltip(tooltip))
                .disabled(!self.button_enabled(kind.id))
                .track_focus(focus)
                .h(px(28.))
                .on_click(cx.listener(move |this, _, _, cx| this.click_empty(kind.id, cx)));
            h_flex()
                .gap(px(10.))
                .items_center()
                .child(div().relative().child(button).when(focus.is_focused(window), |button| {
                    button.child(theme::focus_outline("focus-empty-button"))
                }))
                .children(running.map(muted))
        });
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .when(self.kinds.all().is_empty(), |view| view.track_focus(&self.empty_focus[0]))
            .child(muted(self.headline().to_string()).id("empty-headline").test_support().mx(px(20.)).text_center())
            .children(buttons.collect::<Vec<_>>())
            .children(self.last_line().map(|line| muted(line.to_string())))
    }
}
