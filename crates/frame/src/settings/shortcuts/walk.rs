//! How the keyboard and the left list's entries move over the rows.

use gpui_kit::*;

use super::super::controls::{consume_key, unmodified};
use super::Page;

impl Page {
    /// The shown group of the chosen entry; none: the page's own entry.
    pub(super) fn chosen(&self) -> Option<usize> {
        if self.searching() {
            return None;
        }
        let offset = self.scroll.offset().y;
        if let Some((group, left_at)) = self.picked
            && left_at == offset
        {
            return Some(group);
        }
        if offset >= px(0.) {
            return None;
        }
        let top = self.scroll.bounds().top() - offset + px(1.);
        (0..self.shown.len()).rev().find(|&group| {
            self.scroll.bounds_for_item(self.heading_child(group)).is_some_and(|heading| heading.top() <= top)
        })
    }

    /// The place of a shown group's heading among the scroll's children.
    pub(super) fn heading_child(&self, group: usize) -> usize {
        self.shown[..group].iter().map(|(_, rows)| rows.len() + 1).sum()
    }

    /// The place of the `row`th shown row among the scroll's children.
    pub(super) fn row_child(&self, mut row: usize) -> usize {
        let mut child = 1;
        for (_, rows) in &self.shown {
            if row < rows.len() {
                break;
            }
            row -= rows.len();
            child += rows.len() + 1;
        }
        child + row
    }

    pub(super) fn show_top(&mut self, cx: &mut Context<Self>) {
        self.row = 0;
        self.picked = None;
        self.scroll.set_offset(Point::default());
        cx.notify();
    }

    /// Moves the scroll at once, so that the left list drawn after it agrees: the child's top to the top, or else no
    /// further than shows it whole.
    pub(super) fn reveal(&mut self, child: usize, at_top: bool, cx: &mut Context<Self>) {
        let Some(item) = self.scroll.bounds_for_item(child) else { return };
        let view = self.scroll.bounds();
        let mut offset = self.scroll.offset();
        if at_top || item.top() + offset.y < view.top() {
            offset.y = view.top() - item.top();
        } else if item.bottom() + offset.y > view.bottom() {
            offset.y = view.bottom() - item.bottom();
        }
        offset.y = offset.y.max(-self.scroll.max_offset().y);
        self.scroll.set_offset(offset);
        cx.notify();
    }

    pub(super) fn go_to(&mut self, group: usize, cx: &mut Context<Self>) {
        self.row = self.shown[..group].iter().map(|(_, rows)| rows.len()).sum();
        self.reveal(self.heading_child(group), true, cx);
        self.picked = Some((group, self.scroll.offset().y));
    }

    pub(super) fn rows_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The keys of what stands in the open row are its own.
        if !self.rows_focus.is_focused(window) {
            return;
        }
        if matches!(unmodified(event), Some("enter" | "space")) {
            consume_key(window, cx);
            self.keep_row_in_view();
            let focused = self.shown_rows().nth(self.row).map(|entry| entry.row.id);
            if let Some(row) = focused {
                self.open_row(row, 0, window, cx);
            }
            return;
        }
        let count = self.row_count();
        let Some(last) = count.checked_sub(1) else { return };
        self.keep_row_in_view();
        let row = match unmodified(event) {
            Some("up") => self.row.saturating_sub(1),
            Some("down") => (self.row + 1).min(last),
            Some("home") => 0,
            Some("end") => last,
            Some("pageup") => self.a_page_from(self.row, (0..self.row).rev()),
            Some("pagedown") => self.a_page_from(self.row, self.row + 1..count),
            _ => return,
        };
        consume_key(window, cx);
        self.row = row;
        if row == 0 {
            self.show_top(cx);
        } else {
            self.reveal(self.row_child(row), false, cx);
        }
    }

    /// A click leaves the page where it is; the keyboard's arrival brings its row into sight.
    pub(super) fn rows_focused(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if theme::keyboard_input(cx) {
            self.keep_row_in_view();
            self.reveal(self.row_child(self.row), false, cx);
        }
    }

    /// The wheel can take the focused row out of sight: the keyboard then goes on from the first row seen.
    pub(super) fn keep_row_in_view(&mut self) {
        if !self.seen(self.row)
            && let Some(first) = (0..self.row_count()).find(|&row| self.seen(row))
        {
            self.row = first;
        }
    }

    pub(super) fn seen(&self, row: usize) -> bool {
        let Some(item) = self.scroll.bounds_for_item(self.row_child(row)) else { return false };
        let (view, down) = (self.scroll.bounds(), self.scroll.offset().y);
        item.bottom() + down > view.top() && item.top() + down < view.bottom()
    }

    /// The farthest of `onward`, the rows going away from `row`, that shares a view's height with it; the next one
    /// where none does.
    pub(super) fn a_page_from(&self, row: usize, onward: impl Iterator<Item = usize> + Clone) -> usize {
        let height = self.scroll.bounds().size.height;
        let Some(from) = self.scroll.bounds_for_item(self.row_child(row)) else { return row };
        let fits = |other: &usize| {
            self.scroll
                .bounds_for_item(self.row_child(*other))
                .is_some_and(|to| to.bottom() - from.top() <= height && from.bottom() - to.top() <= height)
        };
        onward.clone().take_while(fits).last().or_else(|| onward.clone().next()).unwrap_or(row)
    }
}
