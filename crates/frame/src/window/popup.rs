//! The Open Project popup of a working window: the search field, an Open Folder… item and the recent
//! list under the title bar's button. Non-modal: the terminals under it keep drawing; a click
//! outside closes it and reaches nothing beneath.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::popup;
use workbench::project_notices::cannot_start_instance;

use super::AppWindow;
use crate::project_list::{Chosen, Dismissed, FIELD_HEIGHT, ProjectList};

/// The box's width; its left edge is the button's, moved left when needed to stay 8 px inside the window.
pub(crate) const POPUP_WIDTH: f32 = 480.;
const WINDOW_MARGIN: f32 = 8.;
/// 4 px below the title bar, as the other popups of the title bar.
const TOP: f32 = 34.;
/// The room kept below the box.
const BOTTOM: f32 = 46.;
const FIELD_BLOCK: f32 = FIELD_HEIGHT + 8. + 4.;
const ITEM_HEIGHT: f32 = 34.;
/// The separator and the room above it.
const SEPARATOR: f32 = 1. + 3.;
/// The box's own border, top and bottom.
const BORDER: f32 = 2.;
/// The muted line under the field while this window's folder is gone: 19 high, 6 below.
const NOTE: f32 = 19. + 6.;
const OPENS_HERE: &str = "A project opens in this window.";

/// What the popup holds while it is open; a new one is made at each showing, so the field is empty and every row is
/// back.
pub(super) struct ProjectPopup {
    list: Entity<ProjectList>,
    item: FocusHandle,
    container: FocusHandle,
    /// Where the focus was before the popup opened: a click outside gives it back there.
    before: Option<FocusHandle>,
    _subscriptions: [Subscription; 3],
}

/// The room above the list: everything of the box but the rows.
fn fixed_height(note: bool) -> f32 {
    BORDER + FIELD_BLOCK + ITEM_HEIGHT + SEPARATOR + if note { NOTE } else { 0. }
}

/// The box's height cap: at most 480.
fn max_height(size: Size<Pixels>) -> f32 {
    480_f32.min(f32::from(size.height) - TOP - BOTTOM)
}

/// The height of the list's box for `wanted` rows' height in a window of `size`.
pub(crate) fn popup_list_height(size: Size<Pixels>, wanted: f32, note: bool) -> f32 {
    wanted.min(max_height(size) - fixed_height(note))
}

impl AppWindow {
    pub(super) fn open_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.is_some() {
            return;
        }
        let own = self.folder.path().map(std::path::Path::to_path_buf);
        let list = cx.new(|cx| {
            ProjectList::new(self.recent.clone(), self.checker.clone(), self.home.clone(), own, self.time.clone(), window, cx)
        });
        let chosen = cx.subscribe_in(&list, window, |this, _, Chosen(path), window, cx| {
            this.popup_chosen(path, window, cx)
        });
        let dismissed = cx.subscribe_in(&list, window, |this, _, _: &Dismissed, window, cx| this.close_popup(window, cx));
        let changed = cx.observe(&list, |_, _, cx| cx.notify());
        let before = window.focused(cx);
        window.focus(&list.read(cx).focus_handle(cx), cx);
        self.popup = Some(ProjectPopup {
            list,
            item: cx.focus_handle().tab_stop(true),
            container: cx.focus_handle(),
            before,
            _subscriptions: [chosen, dismissed, changed],
        });
        // The list is read again at each showing; the rows already there are checked at once, the rest when it arrives.
        let read = self.recent.update(cx, |recent, cx| recent.refresh(cx));
        cx.spawn(async move |this, cx| {
            read.await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        self.check_list(cx);
        cx.notify();
    }

    /// Closes the popup; the focus goes back to the button that opens it.
    pub(super) fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.take().is_none() {
            return;
        }
        window.focus(&self.open_focus.project, cx);
        cx.notify();
    }

    /// A click outside closes it and the focus goes back where it was: the button's hidden focus would turn the next
    /// space typed for the shell into a press.
    fn popup_clicked_outside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.popup.as_ref().and_then(|popup| popup.before.clone());
        self.close_popup(window, cx);
        if let Some(before) = before {
            window.focus(&before, cx);
        }
    }

    /// A row was chosen: this window's own project opens nothing; a window whose folder is gone opens it here after
    /// the check of `recent::checks`; a working window starts a new instance.
    fn popup_chosen(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popup(window, cx);
        if self.folder.path() == Some(path) {
            return;
        }
        if self.folder.is_gone() {
            self.checker.update(cx, |checker, cx| checker.choose(path.to_path_buf(), cx));
            return;
        }
        if let Err(e) = (self.start_instance)(path) {
            self.notices.push(cannot_start_instance(path, &e.kind().to_string(), self.home.as_deref()));
        }
    }

    fn popup_open_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popup(window, cx);
        self.open_dialog(window, cx);
    }

    /// The popup's rectangle in window coordinates, under the button; its height is the field, the item and the list's box.
    fn popup_bounds(&self, window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
        let popup = self.popup.as_ref()?;
        let size = window.viewport_size();
        let note = self.folder.is_gone();
        let left = f32::from(self.project_at.get().left()).min(f32::from(size.width) - POPUP_WIDTH - WINDOW_MARGIN);
        let height = fixed_height(note) + popup_list_height(size, popup.list.read(cx).wanted_height(), note);
        Some(Bounds::new(point(px(left), px(TOP)), gpui_kit::size(px(POPUP_WIDTH), px(height))))
    }

    /// The popup in a backdrop that takes the clicks the window would act on.
    pub(super) fn popup_view(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let popup = self.popup.as_ref()?;
        let bounds = self.popup_bounds(window, cx)?;
        let list_height = f32::from(bounds.size.height) - fixed_height(self.folder.is_gone());
        let item_focused = theme::focus_visible(&popup.item, window, cx);
        // The rows' 4 px inset and radius: the fill and the outline are the inner element.
        let open_folder = div().flex_none().px(px(4.)).child(
            h_flex()
                .id("open-folder")
                .test_support()
                .relative()
                .h(px(ITEM_HEIGHT))
                .rounded(px(3.))
                .px(px(8.))
                .gap(px(8.))
                .items_center()
                .text_size(px(13.))
                .track_focus(&popup.item)
                .hover(|item| item.bg(rgb(theme::LIST_HOVER)))
                .child(Icon::new(Lucide::FolderOpen).w(px(16.)).h(px(16.)))
                .child("Open Folder…")
                .when(item_focused, |item| item.child(theme::focus_outline("focus-popup-open-folder")))
                .on_click(cx.listener(|this, _, window, cx| this.popup_open_folder(window, cx))),
        );
        let body = popup::frame(v_flex())
            .track_focus(&popup.container)
            .tab_stop(false)
            .size_full()
            .text_color(rgb(theme::FG))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let item_focused = this.popup.as_ref().is_some_and(|popup| popup.item.is_focused(window));
                match event.keystroke.key.as_str() {
                    // The key is spent here: the field's own Escape would clear its text and take the focus.
                    "escape" => this.close_popup(window, cx),
                    "enter" | "space" if item_focused => this.popup_open_folder(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.popup_clicked_outside(window, cx)))
            .child(h_flex().flex_none().px(px(8.)).pt(px(8.)).pb(px(4.)).child(ProjectList::field(&popup.list, window, cx)))
            .children(self.folder.is_gone().then(|| {
                div()
                    .id("popup-note")
                    .test_support()
                    .flex_none()
                    .px(px(12.))
                    .pb(px(6.))
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(rgb(theme::FG_MUTED))
                    .child(OPENS_HERE)
            }))
            .child(open_folder)
            .child(div().flex_none().mt(px(SEPARATOR - 1.)).h(px(1.)).bg(rgb(theme::WIDGET_BORDER)))
            .child(ProjectList::rows(&popup.list, list_height, window, cx))
            .focus_trap("project-popup-trap", &popup.container);
        let placed = div()
            .id("project-popup")
            .test_support()
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.origin.y)
            .w(bounds.size.width)
            .h(bounds.size.height)
            .child(body);
        Some(deferred(div().absolute().size_full().occlude().child(placed)))
    }
}

#[cfg(feature = "test-support")]
impl AppWindow {
    pub(super) fn shown_popup(&self, window: &Window, cx: &App) -> Option<super::ShownPopup> {
        let popup = self.popup.as_ref()?;
        let list = popup.list.read(cx);
        Some(super::ShownPopup {
            rows: list.shown(),
            highlighted: list.highlighted(),
            search: list.search_text(cx),
            note: self.folder.is_gone().then(|| OPENS_HERE.to_string()),
            field_focused: list.focus_handle(cx).is_focused(window),
            item_focused: popup.item.is_focused(window),
            remove_focused: list.remove_focus(window, cx).is_some(),
        })
    }

    pub(super) fn popup_rectangle(&self, window: &Window, cx: &App) -> Bounds<Pixels> {
        self.popup_bounds(window, cx).unwrap_or_default()
    }
}
