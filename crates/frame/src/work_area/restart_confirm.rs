//! The question a panel action asks (Restart Terminal): a popover under the button, Cancel focused. Nothing else in
//! the work area takes a click while it is open: a click outside only closes it.

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use layout::geometry::Placement;
use contract::PanelAction;
use layout::{ItemId, PanelId};

use super::{WorkArea, WorkAreaEvent};
use theme::popup;

pub(super) const QUESTION_PADDING: f32 = 12.;
pub(super) const QUESTION_FONT_SIZE: f32 = 13.;
const WIDTH: f32 = 300.;
/// Room kept below the popover's top edge: where it moves up to stay inside the window.
const HEIGHT: f32 = 140.;
/// The strip's bottom edge to the popover: 4 px under the 28 px button, which is centred in the 35 px strip.
const BELOW_BUTTON: f32 = 35.5;
/// The strip's right padding: the button's right edge.
const BUTTON_INSET: f32 = 8.;

pub(super) struct Confirm {
    panel: PanelId,
    item: ItemId,
    action: &'static str,
    title: &'static str,
    /// The kind's text with `{label}` replaced by the tab's title.
    detail: String,
    accept: &'static str,
    container: FocusHandle,
    restart: FocusHandle,
    cancel: FocusHandle,
    /// Losing the window's focus cancels.
    _deactivated: Subscription,
}

impl WorkArea {
    #[cfg(feature = "test-support")]
    pub fn restart_confirm(&self) -> Option<Vec<String>> {
        let confirm = self.confirm.as_ref()?;
        Some(vec![confirm.title.to_string(), confirm.detail.clone()])
    }

    #[cfg(feature = "test-support")]
    pub fn restart_confirm_focus(&self, window: &Window) -> Option<String> {
        let confirm = self.confirm.as_ref()?;
        match (confirm.restart.is_focused(window), confirm.cancel.is_focused(window)) {
            (true, _) => Some(confirm.accept.to_string()),
            (_, true) => Some("Cancel".to_string()),
            _ => None,
        }
    }

    /// The panel's action button stays drawn pressed while its question is open.
    pub(super) fn asks(&self, panel: PanelId, action: &'static str) -> bool {
        self.confirm.as_ref().is_some_and(|confirm| confirm.panel == panel && confirm.action == action)
    }

    /// The button's click: a question first when the action has one, else the action at once. Another click while it
    /// is open never gets here (the popover's backdrop takes it).
    pub(super) fn use_action(
        &mut self,
        panel: PanelId,
        action: &'static PanelAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.layout.panel(panel).map(|panel| panel.active_item()) else { return };
        let held = &self.tabs[&item].item;
        if !held.action_state(action.id, cx).enabled {
            return;
        }
        let Some(question) = action.confirm.filter(|_| held.busy_probe(cx).is_some()) else {
            cx.emit(WorkAreaEvent::Act(item, action.id));
            return;
        };
        let cancel = cx.focus_handle();
        window.focus(&cancel, cx);
        self.refocus = false;
        let deactivated = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_confirm(cx);
            }
        });
        self.confirm = Some(Confirm {
            panel,
            item,
            action: action.id,
            title: question.title,
            detail: question.detail.replace("{label}", &self.tabs[&item].item.tab(cx).label),
            accept: question.accept,
            container: cx.focus_handle(),
            restart: cx.focus_handle(),
            cancel,
            _deactivated: deactivated,
        });
        cx.notify();
    }

    pub(super) fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        if self.confirm.take().is_some() {
            self.refocus = true;
            cx.notify();
        }
    }

    fn accept_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(confirm) = self.confirm.take() else { return };
        self.refocus = true;
        cx.emit(WorkAreaEvent::Act(confirm.item, confirm.action));
        cx.notify();
    }

    /// The question ends with its terminal, its tab or its panel.
    pub(super) fn drop_stale_confirm(&mut self, placement: &Placement) {
        let Some(confirm) = &self.confirm else { return };
        let shown = placement.panels.iter().any(|(panel, _)| *panel == confirm.panel);
        if !shown || !self.tabs.contains_key(&confirm.item) {
            self.confirm = None;
            self.refocus = true;
        }
    }

    pub(super) fn confirm_view(&self, placement: &Placement, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let confirm = self.confirm.as_ref()?;
        let (_, rect) = placement.panels.iter().find(|(panel, _)| *panel == confirm.panel)?;
        let left = (rect.x + rect.w - BUTTON_INSET - WIDTH).max(0.);
        let top = (rect.y + BELOW_BUTTON).min(f32::from(self.field.size.height) - HEIGHT).max(0.);
        let ids = Ids { popover: "restart-confirm", accept: "restart-confirm-restart", cancel: "restart-confirm-cancel" };
        let buttons = question_buttons(
            ids,
            confirm.accept.into(),
            "Cancel".into(),
            &confirm.restart,
            &confirm.cancel,
            WorkArea::accept_confirm,
            WorkArea::cancel_confirm,
            cx,
        );
        let content = v_flex()
            .gap(px(8.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(confirm.title))
            .child(div().text_color(rgb(theme::FG_MUTED)).child(confirm.detail.clone()))
            .child(buttons);
        Some(question_frame(ids, left, top, WIDTH, &confirm.container, WorkArea::cancel_confirm, content, cx))
    }
}

/// The ids a question's parts carry (the tests find them by these).
#[derive(Clone, Copy)]
pub(super) struct Ids {
    pub popover: &'static str,
    pub accept: &'static str,
    pub cancel: &'static str,
}

/// The two buttons of a question, 8 px apart, 28 high, the accepting one primary.
#[allow(clippy::too_many_arguments)]
pub(super) fn question_buttons(
    ids: Ids,
    accept: SharedString,
    cancel: SharedString,
    accept_focus: &FocusHandle,
    cancel_focus: &FocusHandle,
    on_accept: fn(&mut WorkArea, &mut Context<WorkArea>),
    on_cancel: fn(&mut WorkArea, &mut Context<WorkArea>),
    cx: &mut Context<WorkArea>,
) -> impl IntoElement + use<> {
    h_flex()
        .justify_end()
        .gap(px(8.))
        .child(
            question_button(ids.accept, accept, accept_focus)
                .primary()
                .on_click(cx.listener(move |this, _, _, cx| on_accept(this, cx))),
        )
        .child(
            question_button(ids.cancel, cancel, cancel_focus)
                .secondary()
                .on_click(cx.listener(move |this, _, _, cx| on_cancel(this, cx))),
        )
}

pub(super) fn question_button(id: &'static str, label: SharedString, focus: &FocusHandle) -> Button {
    Button::new(id).label(label).track_focus(focus).h(px(28.)).min_w(px(72.))
}

/// The box of a question at `left`, `top`: the popup frame, Escape and a click outside cancel, the keys stay inside,
/// and a backdrop takes the clicks the work area would act on.
#[allow(clippy::too_many_arguments)]
pub(super) fn question_frame<C: IntoElement>(
    ids: Ids,
    left: f32,
    top: f32,
    width: f32,
    container: &FocusHandle,
    on_cancel: fn(&mut WorkArea, &mut Context<WorkArea>),
    content: C,
    cx: &mut Context<WorkArea>,
) -> impl IntoElement + use<C> {
    let body = popup::frame(v_flex())
        .track_focus(container)
        .tab_stop(false)
        .w_full()
        .p(px(QUESTION_PADDING))
        .gap(px(8.))
        .text_size(px(QUESTION_FONT_SIZE))
        .text_color(rgb(theme::FG))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                on_cancel(this, cx);
            }
        }))
        .on_mouse_down_out(cx.listener(move |this, _, _, cx| on_cancel(this, cx)))
        .child(content)
        .focus_trap(format!("{}-trap", ids.popover), container);
    let popover = div().id(ids.popover).test_support().w(px(width)).child(body);
    // The backdrop takes the clicks the work area would act on.
    div().absolute().size_full().occlude().child(
        div().absolute().left(px(left)).top(px(top)).child(anchored().snap_to_window().child(popover)),
    )
}
