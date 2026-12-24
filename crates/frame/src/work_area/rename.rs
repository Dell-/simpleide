//! A tab named by the user: a field in place of the label. Enter or a click elsewhere takes the name, Escape
//! does not.

use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::*;
use layout::ItemId;

use super::WorkArea;

const LONGEST_NAME: usize = 60;
const FIELD: f32 = 110.;

pub(super) struct Renaming {
    item: ItemId,
    /// The label at the start; the item may change its own meanwhile.
    before: String,
    input: Entity<InputState>,
    _events: Subscription,
}

impl WorkArea {
    pub(super) fn can_rename(&self, item: ItemId) -> bool {
        self.tabs.get(&item).is_some_and(|tab| tab.item.can_rename())
    }

    pub(super) fn renames(&self, item: ItemId) -> bool {
        self.renaming.as_ref().is_some_and(|renaming| renaming.item == item)
    }

    pub(super) fn start_rename(&mut self, item: ItemId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_rename(item) {
            return;
        }
        self.end_rename(true, cx);
        self.forget_press();
        self.select(item, cx);
        // The field takes the focus instead.
        self.refocus = false;
        let name = self.tabs[&item].item.title();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name.clone()));
        let events = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let entered = matches!(event, InputEvent::PressEnter { .. });
                this.end_rename(true, cx);
                // After a click elsewhere the focus is already where the user wants it.
                this.refocus |= entered;
            }
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.renaming = Some(Renaming { item, before: name, input, _events: events });
        cx.notify();
    }

    fn end_rename(&mut self, take: bool, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.take() else { return };
        if let Some(tab) = self.tabs.get_mut(&renaming.item).filter(|_| take) {
            let typed: String = renaming.input.read(cx).value().chars().filter(|c| !c.is_control()).collect();
            let name: String = typed.trim().chars().take(LONGEST_NAME).collect();
            // The label as it was: the item's own name stays its own.
            if name != renaming.before {
                tab.item.rename(name.trim_end());
            }
        }
        cx.notify();
    }

    pub(super) fn rename_field(&self, item: ItemId, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let renaming = self.renaming.as_ref().filter(|renaming| renaming.item == item)?;
        Some(
            div()
                .id("tab-rename")
                .test_support()
                .w(px(FIELD))
                .flex_none()
                .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                    this.end_rename(false, cx);
                    this.refocus = true;
                    cx.stop_propagation();
                }))
                .child(Input::new(&renaming.input).appearance(false).h(px(22.)).px(px(0.)).text_size(px(13.))),
        )
    }
}
