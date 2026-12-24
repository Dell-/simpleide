//! What is selected in the text, for the listeners of `ShownFile`.

use std::ops::Range;
use std::path::PathBuf;

use editor_points::{LONGEST_TEXT, Place, Selection};
use gpui_kit::component::input::RopeExt as _;
use gpui_kit::App;

use super::TextView;

impl TextView {
    pub(crate) fn path(&self) -> PathBuf {
        self.path.clone()
    }

    /// Whether the tab shows a Markdown file rendered, with the editor not drawn.
    pub(super) fn rendered(&self) -> bool {
        self.preview && self.is_markdown()
    }

    /// The bytes of the text that are selected on screen; none while something else stands in the editor's place.
    pub(crate) fn selected(&self, cx: &App) -> Option<Range<usize>> {
        if self.shown().is_some() || self.rendered() {
            return None;
        }
        Some(self.editor.as_ref()?.read(cx).selected_range()).filter(|range| !range.is_empty())
    }

    pub(crate) fn selection(&self, cx: &App) -> Option<Selection> {
        let range = self.selected(cx)?;
        let text = self.editor.as_ref()?.read(cx).text();
        // The kit's `Position` counts characters.
        let place = |offset| {
            let point = text.offset_to_point(offset);
            let character = text.slice_line(point.row).byte_to_utf16_idx(point.column);
            Place { line: point.row as u32, character: character as u32 }
        };
        let (start, end) = (place(range.start), place(range.end));
        let text = (range.len() <= LONGEST_TEXT).then(|| text.slice(range).to_string().into());
        Some(Selection { start, end, text })
    }
}
