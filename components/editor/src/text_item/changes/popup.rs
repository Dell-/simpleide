use std::borrow::Cow;
use std::rc::Rc;

use editor::compare::LineHunk;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::diff::{Diff, DiffDecoration, DiffHunkSeparator, DiffMode, DiffState};
use gpui_kit::component::input::{EditorState, GutterColumn, InputHitArea, RopeExt as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::*;

use super::{Changes, TextView, color};
use crate::{diff_view, highlighter, notice_bar};

const HOVER_WIDTH: f32 = 6.;
// GPUI Kit paints an empty gutter decoration as an 8 px mark across the boundary.
const DELETION_MARK_HEIGHT: f32 = 8.;
const POPUP_WIDTH: f32 = 520.;
const POPUP_HEIGHT: f32 = 248.;
const TOOLBAR_HEIGHT: f32 = 28.;

pub(super) struct OpenChange {
    marker: usize,
    placement: Option<(Bounds<Pixels>, Subscription)>,
    diff: Option<(Entity<DiffState>, Vec<DiffDecoration>, usize)>,
    _read: Task<()>,
}

impl TextView {
    pub(in crate::text_item) fn change_overlay(
        &self,
        editor: &Entity<EditorState>,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let changes = self.changes.changes.clone()?;
        let state = editor.clone();
        let view = cx.weak_entity();
        let opened = self.changes.popup.as_ref().map(|popup| popup.marker);
        Some(
            canvas(
                {
                    let changes = changes.clone();
                    move |bounds, window, cx| hitboxes(state.read(cx), &changes.hunks, bounds, window)
                },
                move |_, markers, window, _| {
                    let hovered = hovered_marker(&markers, window);
                    for marker in &markers {
                        window.set_cursor_style(CursorStyle::PointingHand, &marker.hitbox);
                        if Some(marker.index) == hovered || Some(marker.index) == opened {
                            window.paint_quad(fill(marker.hitbox.bounds, marker.color).corner_radii(px(2.)));
                        }
                    }
                    if markers.is_empty() {
                        return;
                    }
                    let markers = Rc::new(markers);
                    let moving = markers.clone();
                    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
                        if phase.capture() && hovered_marker(&moving, window) != hovered {
                            window.refresh();
                        }
                    });
                    let view = view.clone();
                    let changes = changes.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if !phase.capture() || event.button != MouseButton::Left {
                            return;
                        }
                        let Some(marker) =
                            markers.iter().find(|marker| marker.hitbox.is_hovered_at(event.position, window))
                        else {
                            return;
                        };
                        if view
                            .update(cx, |view, cx| {
                                view.open_change(&changes, marker.index, Some(marker.hitbox.bounds), window, cx)
                            })
                            .unwrap_or(false)
                        {
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    });
                },
            )
            .absolute()
            .size_full()
            .top_0()
            .left_0(),
        )
    }

    fn open_change(
        &mut self,
        changes: &Rc<Changes>,
        marker: usize,
        bounds: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.changes.changes.as_ref().is_none_or(|current| !Rc::ptr_eq(changes, current)) {
            return false;
        }
        let Some(editor) = &self.editor else { return false };
        let hunk = changes.hunks[marker].clone();
        let (base, current) = (changes.base.text.clone(), changes.current.clone());
        let name = self.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let syntax = highlighter::pick(&name, &self.ports.contributions);
        let read = cx.spawn(async move |this, cx| {
            let shown = cx
                .background_spawn(async move {
                    let before = &base[hunk.before];
                    let after = &current[hunk.after];
                    let rows = before.lines().count() + after.lines().count();
                    let (files, marked) =
                        diff_view::diff(before, after, &name, syntax, |text| Cow::Borrowed(text)).ok()?;
                    Some((files, marked, rows))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some((files, marked, rows)) = shown else { return this.close_change(cx) };
                let Some(popup) = &mut this.changes.popup else { return };
                let state = diff_view::state(files, syntax, cx);
                state.update(cx, |state, cx| state.set_mode(DiffMode::Unified, cx));
                popup.diff = Some((state, marked, rows));
                cx.notify();
            });
        });
        let placement = bounds.map(|bounds| track_placement(editor, bounds, cx));
        window.focus(&editor.focus_handle(cx), cx);
        let close = |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            this.close_change(cx);
            true
        };
        theme::menu::closes_with_the_menus(cx.weak_entity(), close, window, cx);
        self.changes.popup = Some(OpenChange { marker, placement, diff: None, _read: read });
        cx.notify();
        true
    }

    fn go_to_change(
        &mut self,
        changes: &Rc<Changes>,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.changes.popup.as_ref().is_none_or(|popup| popup.marker != from) {
            return;
        }
        let Some(editor) = self.editor.clone() else { return };
        if self.open_change(changes, to, None, window, cx) {
            let start = changes.hunks[to].after.start;
            editor.update(cx, |state, cx| {
                let position = state.text().offset_to_position(start);
                state.unfold_at(position, cx);
                state.set_cursor_position(position, window, cx);
            });
        }
    }

    fn place_change(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(popup), Some(changes), Some(editor)) =
            (&mut self.changes.popup, &self.changes.changes, &self.editor)
        else {
            return;
        };
        if popup.placement.is_some() {
            return;
        }
        let Some(bounds) = hunk_bounds(editor.read(cx), &changes.hunks[popup.marker]) else {
            return self.close_change(cx);
        };
        popup.placement = Some(track_placement(editor, bounds, cx));
        cx.notify();
    }

    pub(in crate::text_item) fn change_escape(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" && self.changes.popup.is_some() {
            self.close_change(cx);
            cx.stop_propagation();
        }
    }

    pub(in crate::text_item) fn close_change(&mut self, cx: &mut Context<Self>) {
        if self.changes.popup.take().is_some() {
            cx.notify();
        }
    }

    /// Why no change of the file can be taken back, if so.
    fn no_rollback(&self, changes: &Changes) -> Option<&'static str> {
        self.locked().map(|locked| locked.tooltip.trim_start_matches("Read-only: ")).or(changes.base.not_committed)
    }

    fn roll_back_change(&mut self, changes: &Rc<Changes>, marker: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.no_rollback(changes).is_some()
            || self.changes.popup.as_ref().is_none_or(|popup| popup.marker != marker || popup.diff.is_none())
            || self.changes.changes.as_ref().is_none_or(|current| !Rc::ptr_eq(changes, current))
        {
            return;
        }
        let Some(editor) = self.editor.clone() else { return };
        let state = editor.read(cx);
        let current: &str = &changes.current;
        if !state.is_editable() || state.is_composing() || *state.text() != *current {
            self.close_change(cx);
            return;
        }
        let hunk = &changes.hunks[marker];
        let before = &changes.base.text[hunk.before.clone()];
        self.close_change(cx);
        editor.update(cx, |state, cx| {
            state.set_selected_range(hunk.after.clone(), cx);
            state.replace(before, window, cx);
            window.focus(&state.focus_handle(cx), cx);
        });
    }

    pub(in crate::text_item) fn change_popover(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let popup = self.changes.popup.as_ref()?;
        let Some((anchor, _)) = popup.placement else {
            // Navigation may scroll or unfold. The next layout supplies the new marker's bounds.
            cx.defer_in(window, Self::place_change);
            return None;
        };
        let changes = self.changes.changes.clone()?;
        let marker = popup.marker;
        let navigation = [
            ("change-diff-previous", IconName::ArrowUp, "Previous Change", marker.checked_sub(1)),
            (
                "change-diff-next",
                IconName::ArrowDown,
                "Next Change",
                (marker + 1 < changes.hunks.len()).then_some(marker + 1),
            ),
        ];
        let off = self.no_rollback(&changes);
        let rollback = off.map_or("Rollback".to_string(), |why| format!("Rollback: {why}"));
        let viewport = window.viewport_size();
        let rows = popup.diff.as_ref().map_or(1, |(_, _, rows)| *rows);
        let toolbar_height = if popup.diff.is_some() { TOOLBAR_HEIGHT } else { 0. };
        let height = px((rows as f32 * 24. + 16. + toolbar_height).min(POPUP_HEIGHT)).min(viewport.height - px(16.));
        let body = theme::popup::frame(div())
            .id("change-diff")
            .test_support()
            .occlude()
            .overflow_hidden()
            .flex()
            .flex_col()
            .w(px(POPUP_WIDTH).min(viewport.width - px(16.)).max(px(1.)))
            .h(height.max(px(1.)))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_change(cx)))
            .children(popup.diff.is_some().then(|| {
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(TOOLBAR_HEIGHT))
                    .px(px(4.))
                    .bg(rgb(theme::BG_CHROME))
                    .border_b_1()
                    .border_color(rgb(theme::WIDGET_BORDER))
                    .children(navigation.map(|(id, icon, tooltip, target)| {
                        let changes = changes.clone();
                        Button::new(id)
                            .xsmall()
                            .ghost()
                            .icon(icon)
                            .tooltip(tooltip)
                            .disabled(target.is_none())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(target) = target {
                                    this.go_to_change(&changes, marker, target, window, cx);
                                }
                            }))
                    }))
                    .child(
                        Button::new("change-diff-rollback")
                            .xsmall()
                            .ghost()
                            .icon(IconName::Undo2)
                            .tooltip(rollback)
                            .disabled(off.is_some())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.roll_back_change(&changes, marker, window, cx);
                            })),
                    )
            }))
            .child(match &popup.diff {
                Some((diff, marked, _)) => div()
                    .id("change-diff-content")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        Diff::new(diff)
                            .header_visible(false)
                            .hunk_separator(DiffHunkSeparator::Simple)
                            .change_background(false)
                            .decorations(marked.clone())
                            .border_0()
                            .size_full(),
                    )
                    .into_any_element(),
                None => notice_bar::loading_at_the_top("change-diff-loading").into_any_element(),
            });
        Some(deferred(anchored().attach(anchor, Anchor::BottomLeft).child(body)))
    }
}

fn track_placement(
    editor: &Entity<EditorState>,
    bounds: Bounds<Pixels>,
    cx: &mut Context<TextView>,
) -> (Bounds<Pixels>, Subscription) {
    let scroll = editor.read(cx).scroll_offset();
    let viewport = editor.read(cx).input_bounds();
    let watch = cx.observe(editor, move |this, editor, cx| {
        let editor = editor.read(cx);
        if editor.scroll_offset() != scroll || editor.input_bounds() != viewport {
            this.close_change(cx);
        }
    });
    let anchor = Bounds::new(point(bounds.right(), bounds.top()), size(px(0.), bounds.size.height));
    (anchor, watch)
}

fn hunk_bounds(editor: &EditorState, hunk: &LineHunk) -> Option<Bounds<Pixels>> {
    let viewport = editor.input_bounds();
    let x = decoration_x(editor, viewport.center().y)?;
    if hunk.rows.is_empty() {
        return deletion_bounds(editor, hunk.after.start, x, &viewport);
    }
    let position = editor.text().offset_to_position(hunk.after.start);
    let first = editor.row_bounds(position.line as usize)?;
    let bottom = editor.row_bounds(hunk.rows.end - 1).map_or(viewport.bottom(), |last| last.bottom());
    Some(Bounds::from_corners(
        point(x, first.top().max(viewport.top())),
        point(x + px(HOVER_WIDTH), bottom.min(viewport.bottom())),
    ))
}

fn deletion_bounds(
    editor: &EditorState,
    offset: usize,
    x: Pixels,
    viewport: &Bounds<Pixels>,
) -> Option<Bounds<Pixels>> {
    let at = editor.text().offset_to_point(offset);
    let display = editor.display_map();
    let (top, height) = if display.is_buffer_line_hidden(at.row) {
        let row = display.display_row_to_buffer_line(display.buffer_line_to_display_row(at.row));
        let line = editor.row_bounds(row)?;
        (line.top(), editor.line_height().unwrap_or(line.size.height))
    } else {
        let boundary = match editor.row_bounds(at.row) {
            Some(line) if at.column == 0 => line.top(),
            Some(line) => line.bottom(),
            // The upper half of the mark can be visible before its own row is laid out.
            None if at.column == 0 => editor.row_bounds(at.row.checked_sub(1)?)?.bottom(),
            None => return None,
        };
        (boundary - px(DELETION_MARK_HEIGHT / 2.), px(DELETION_MARK_HEIGHT))
    };
    let bounds = Bounds::new(point(x, top), size(px(HOVER_WIDTH), height)).intersect(viewport);
    (bounds.size.height > px(0.)).then_some(bounds)
}

struct Marker {
    index: usize,
    hitbox: Hitbox,
    color: Rgba,
}

fn hovered_marker(markers: &[Marker], window: &Window) -> Option<usize> {
    markers.iter().find(|marker| marker.hitbox.is_hovered(window)).map(|marker| marker.index)
}

fn hitboxes(editor: &EditorState, hunks: &[LineHunk], bounds: Bounds<Pixels>, window: &mut Window) -> Vec<Marker> {
    let Some(visible) = editor.visible_row_range().filter(|range| !range.is_empty()) else { return Vec::new() };
    let viewport = bounds.intersect(&editor.input_bounds());
    let Some(x) = decoration_x(editor, viewport.center().y) else { return Vec::new() };
    let display = editor.display_map();
    let first_row = display.display_row_to_buffer_line(visible.start);
    let next_display = visible.end.min(display.display_row_count().saturating_sub(1));
    let last_boundary = display.display_row_to_buffer_line(next_display) + 1;
    let first_hunk = hunks.partition_point(|hunk| hunk.rows.start < first_row);
    let deletions = hunks[first_hunk..]
        .iter()
        .take_while(|hunk| hunk.rows.start <= last_boundary)
        .enumerate()
        .filter(|(_, hunk)| hunk.rows.is_empty())
        .filter_map(|(index, hunk)| {
            deletion_bounds(editor, hunk.after.start, x, &viewport).map(|bounds| (index + first_hunk, bounds))
        });
    let mut bands: Vec<(usize, Bounds<Pixels>)> = Vec::new();
    for display_row in visible {
        let row = display.display_row_to_buffer_line(display_row);
        let index = hunks.partition_point(|hunk| hunk.rows.end <= row);
        if !hunks.get(index).is_some_and(|hunk| hunk.rows.contains(&row)) {
            continue;
        }
        let Some(line) = editor.row_bounds(row) else { continue };
        let rect = Bounds::new(point(x, line.top()), size(px(HOVER_WIDTH), line.size.height)).intersect(&viewport);
        if rect.size.height <= px(0.) {
            continue;
        }
        match bands.last_mut() {
            Some((previous, band)) if *previous == index => *band = band.union(&rect),
            _ => bands.push((index, rect)),
        }
    }
    deletions
        .chain(bands)
        .map(|(index, bounds)| Marker {
            index,
            hitbox: window.insert_hitbox(bounds, HitboxBehavior::Normal),
            color: color(hunks[index].kind()),
        })
        .collect()
}

/// Finds the existing decoration lane from the editor's own hit geometry. Its
/// position changes with the gutter, for example when the blame column is shown.
fn decoration_x(editor: &EditorState, y: Pixels) -> Option<Pixels> {
    let left = editor.input_bounds().left();
    (0..f32::from(editor.line_number_width()).ceil() as usize).map(|inset| left + px(inset as f32)).find(|&x| {
        editor
            .hit_test(point(x, y))
            .is_some_and(|hit| matches!(hit.area, InputHitArea::Gutter { column: Some(GutterColumn::Decorations), .. }))
    })
}
