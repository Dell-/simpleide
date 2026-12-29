//! The panel list the kind's icon opens when the kind has two or more panels: one row per panel in
//! reading order, then Hide All or Show All. A row does for its panel what the icon does for a single one.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use layout::{KindId, PanelId};
use layout::geometry::{Placement, Rect};

use super::{ListRow, NO_ROOM, WorkArea};
use crate::kind_strip::{ICON_WIDTH, STRIP_HEIGHT, STRIP_PADDING};
use theme::popup::{self, next_enabled};

const WIDTH: f32 = 300.;
const ROW_HEIGHT: f32 = 28.;

pub(super) struct PanelList {
    kind: KindId,
    focus: FocusHandle,
    /// The row under the pointer: its panel is outlined in the field.
    hover: Option<usize>,
    /// The row Enter uses; it starts at the focused panel's row.
    cursor: Option<usize>,
}

#[derive(Clone, Copy)]
enum RowKind {
    Panel(PanelId),
    All,
}

impl WorkArea {
    pub(super) fn open_list(&mut self, kind: KindId, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.layout.focus().map(|(panel, _)| panel);
        let cursor = self.rows(kind, cx).iter().position(|(kind, _)| matches!(kind, RowKind::Panel(p) if Some(*p) == focused));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.refocus = false;
        self.list_closed_at = None;
        self.list = Some(PanelList { kind, focus, hover: None, cursor });
    }

    /// The kind's icon pressed by a key. A key has no pointer place, by which a click knows that it has just closed
    /// the list, so an open list is closed here.
    pub(crate) fn press_kind(&mut self, kind: KindId, window: &mut Window, cx: &mut Context<Self>) {
        if self.list_of() == Some(kind) {
            return self.close_list(cx);
        }
        self.click_kind(kind, None, window, cx);
    }

    pub(super) fn list_of(&self) -> Option<KindId> {
        self.list.as_ref().map(|list| list.kind)
    }

    pub(super) fn close_list(&mut self, cx: &mut Context<Self>) {
        self.list = None;
        self.refocus = true;
        cx.notify();
    }

    /// The list's rows: a panel per row in reading order (shown, then hidden), then Hide All or Show All.
    fn rows(&self, kind: KindId, cx: &App) -> Vec<(RowKind, ListRow)> {
        let name = self.kinds.get(kind).name;
        let cursor = self.list.as_ref().and_then(|list| list.cursor);
        let panels = self.layout.panels_of(kind);
        let any_shown = panels.iter().any(|panel| !self.layout.is_hidden(*panel));
        let mut rows: Vec<_> = panels
            .iter()
            .enumerate()
            .map(|(k, id)| {
                let hidden = self.layout.is_hidden(*id);
                let enabled = !hidden || self.fits_show(*id);
                let tabs = self.titles(self.layout.panel(*id).expect("a listed panel exists"), cx).join(", ");
                let detail = if enabled { tabs } else { format!("{NO_ROOM} - {tabs}") };
                let text = format!("{name} panel {}", k + 1);
                (RowKind::Panel(*id), ListRow { text, detail, checked: !hidden, selected: cursor == Some(k), enabled })
            })
            .collect();
        let (text, enabled) = match any_shown {
            true => (format!("Hide All {name} Panels"), true),
            false => (format!("Show All {name} Panels"), self.fits_show_all(kind)),
        };
        let all =
            ListRow { text, detail: String::new(), checked: false, selected: cursor == Some(rows.len()), enabled };
        rows.push((RowKind::All, all));
        rows
    }

    #[cfg(feature = "test-support")]
    pub fn panel_list(&self, cx: &App) -> Option<Vec<ListRow>> {
        let kind = self.list.as_ref()?.kind;
        Some(self.rows(kind, cx).into_iter().map(|(_, row)| row).collect())
    }

    /// The shown panel the pointer's row stands for.
    pub fn outlined_panel(&self, cx: &App) -> Option<u32> {
        let list = self.list.as_ref()?;
        match self.rows(list.kind, cx).get(list.hover?)? {
            (RowKind::Panel(panel), _) if !self.layout.is_hidden(*panel) => Some(panel.0),
            _ => None,
        }
    }

    pub(super) fn outlined_rect(&self, placement: &Placement, cx: &App) -> Option<Rect> {
        let outlined = self.outlined_panel(cx)?;
        placement.panels.iter().find(|(panel, _)| panel.0 == outlined).map(|(_, rect)| *rect)
    }

    fn hover_row(&mut self, k: usize, hovered: bool, cx: &mut Context<Self>) {
        let Some(list) = &mut self.list else { return };
        if hovered {
            list.hover = Some(k);
        } else if list.hover == Some(k) {
            list.hover = None;
        }
        cx.notify();
    }

    /// A disabled row does nothing and the list stays open.
    fn use_row(&mut self, k: usize, cx: &mut Context<Self>) {
        let Some(list) = &self.list else { return };
        let list_kind = list.kind;
        let rows = self.rows(list_kind, cx);
        let Some((kind, row)) = rows.get(k) else { return };
        if !row.enabled {
            return;
        }
        match *kind {
            RowKind::Panel(panel) if self.layout.is_hidden(panel) => {
                self.layout.show(panel);
            }
            RowKind::Panel(panel) if self.layout.focus().map(|(focused, _)| focused) == Some(panel) => {
                self.taking.used(panel);
                self.layout.hide(panel);
            }
            RowKind::Panel(panel) => {
                let active = self.layout.panel(panel).expect("a listed panel exists").active_item();
                self.taking.used(panel);
                self.layout.focus_item(panel, active);
            }
            RowKind::All if row.text.starts_with("Hide") => {
                self.layout.panels_of(list_kind).into_iter().for_each(|panel| self.taking.used(panel));
                self.layout.hide_all(list_kind);
            }
            RowKind::All => self.layout.show_all(list_kind),
        }
        self.close_list(cx);
    }

    /// Up and Down skip the disabled rows.
    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(list) = &self.list else { return };
        let enabled: Vec<bool> = self.rows(list.kind, cx).iter().map(|(_, row)| row.enabled).collect();
        let Some(list) = &mut self.list else { return };
        list.cursor = next_enabled(&enabled, list.cursor, down);
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.close_list(cx),
            "down" => self.step(true, cx),
            "up" => self.step(false, cx),
            "enter" => {
                if let Some(cursor) = self.list.as_ref().and_then(|list| list.cursor) {
                    self.use_row(cursor, cx);
                }
            }
            _ => {}
        }
    }

    /// Just above the kind's icon, its left edge at the icon's (the kinds stand in the strip in order).
    pub(super) fn list_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let list = self.list.as_ref()?;
        let rows = self.rows(list.kind, cx);
        let last = rows.len() - 1;
        let rows = rows.into_iter().enumerate().map(|(k, (_, row))| {
            let line = h_flex()
                .h(px(ROW_HEIGHT))
                .px(px(8.))
                .gap(px(8.))
                .items_center()
                .text_size(px(13.))
                .text_color(rgb(theme::FG))
                .when(row.selected, |line| line.bg(rgb(theme::LIST_ACTIVE)))
                .when(!row.enabled, |line| line.opacity(0.5))
                .child(
                    div().w(px(16.)).flex_none().when(row.checked, |mark| mark.child(Icon::new(Lucide::Check).small())),
                )
                .child(div().flex_none().child(row.text))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_color(rgb(theme::FG_MUTED))
                        .child(row.detail),
                );
            let id: ElementId = if k == last { "panel-list-all".into() } else { ("panel-row", k as u32).into() };
            let line = line
                .id(id)
                .test_support()
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.hover_row(k, *hovered, cx)))
                .on_click(cx.listener(move |this, _, _, cx| this.use_row(k, cx)));
            v_flex()
                .when(k == last, |column| column.child(div().h(px(1.)).my(px(4.)).bg(rgb(theme::WIDGET_BORDER))))
                .child(line)
        });
        Some(
            popup::frame(v_flex())
                .id("panel-list")
                .test_support()
                .track_focus(&list.focus)
                // The terminals under the list must not take its clicks.
                .occlude()
                .absolute()
                .bottom(px(STRIP_HEIGHT))
                .left(px(STRIP_PADDING + ICON_WIDTH * list.kind.0 as f32))
                .w(px(WIDTH))
                .py(px(4.))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_key(event, cx)))
                .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.list_closed_at = Some(event.position);
                    this.close_list(cx);
                }))
                .children(rows),
        )
    }
}

/// The 2 px accent outline round the panel a row of the panel list stands for.
pub(super) fn outline_view(rect: Rect) -> impl IntoElement {
    div()
        .id("panel-outline")
        .test_support()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.w))
        .h(px(rect.h))
        .border_2()
        .border_color(rgb(theme::ACCENT))
}
