//! The kit's editor set up for this app: sizes, line numbers, sliders, the wrap of a paste, and preview pictures.

use std::path::Path;
use std::rc::Rc;

use editor::file;
use gpui_kit::base::Scrollbar;
use gpui_kit::base::input::EditorScrollbarRenderer;
use gpui_kit::component::input::{Editor, EditorState, GutterStyle, RopeExt as _};
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::*;

use super::TextView;

pub(super) fn editor(state: &Entity<EditorState>, readonly: bool, cx: &mut Context<TextView>) -> Editor {
    let view = cx.weak_entity();
    let menu_of = view.clone();
    Editor::new(state)
        .gutter_style(line_numbers())
        .bordered(false)
        .readonly(readonly)
        // Only the smallest size has no padding above the first row.
        .with_size(Size::XSmall)
        .text_size(px(theme::EDITOR_TEXT_SIZE))
        .text_color(rgb(theme::EDITOR_FG))
        .line_height(px(theme::EDITOR_LINE_HEIGHT))
        .on_paste(move |item, _, cx| {
            if let Some(text) = item.text() {
                let _ = view.update(cx, |view, cx| view.wrap_for_paste(&text, cx));
            }
            false
        })
        .context_menu(move |menu, _, cx| match menu_of.upgrade() {
            Some(view) => view.read(cx).menu(menu, cx),
            None => menu,
        })
        .size_full()
}

/// Stamps each key as `editor_input`, one of the stamps `tools/perf/highlight.sh` measures by. A key listener on the
/// view would miss the keys the kit binds to actions.
pub(super) fn stamp_keys(cx: &mut Context<TextView>) -> Subscription {
    cx.intercept_keystrokes(|_, _, cx| contract::probe::stamp("editor_input", cx))
}

/// The editor in its place, with the other two stamps: a drag as `editor_input`, each frame as `editor_paint`. The
/// drag's listener is painted before the editor, whose scrollbar stops the events for what comes after it; the frame's
/// stamp is painted after it.
pub(super) fn stamped(editor: Editor) -> Div {
    let drags = canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|event: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() && event.dragging() {
                    contract::probe::stamp("editor_input", cx);
                }
            });
        },
    );
    let drawn = canvas(|_, _, _| (), |_, _, _, cx| contract::probe::stamp("editor_paint", cx));
    div().flex_1().min_h_0().child(drags.absolute().size_0()).child(editor).child(drawn.absolute().size_0())
}

pub(crate) fn line_numbers() -> GutterStyle {
    GutterStyle::default()
        .with_line_number_color(rgb(theme::LINE_NUMBER).into())
        .with_active_line_number_color(rgb(theme::LINE_NUMBER_ACTIVE).into())
}

/// The editor colours that the kit's editor style has no key for.
pub(crate) fn set_colors(state: &mut EditorState, cx: &mut Context<EditorState>) {
    state.set_inactive_selection_background(Some(rgb(theme::SELECTION_INACTIVE).into()), cx);
    state.set_active_indent_guide_color(Some(rgb(theme::INDENT_GUIDE_ACTIVE).into()), cx);
}

pub(crate) fn sliders() -> EditorScrollbarRenderer {
    Rc::new(|editor, _, _| {
        let (axis, placement) = (editor.axis(), editor.placement());
        Scrollbar::new(&editor).axis(axis).placement(placement).styles(theme::slider_styles).into_any_element()
    })
}

/// Whether the editor has to wrap its lines once `pasted` is in it.
pub(crate) fn wraps_with(editor: &Entity<EditorState>, pasted: &str, cx: &App) -> bool {
    let lines = (editor.read(cx).text().lines_len() + pasted.matches('\n').count()) as u64;
    pasted.split('\n').any(|line| file::line_wraps(line.len(), lines))
}

impl TextView {
    /// The pasted lines decide here: a paste that ends with a line ending leaves the cursor on the next one.
    fn wrap_for_paste(&mut self, pasted: &str, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        self.wrap |= wraps_with(editor, pasted, cx);
        cx.notify();
    }
}

/// A Markdown image: a web address as it is, anything else a file relative to the Markdown file's folder.
pub(super) fn local_image(folder: &Path, uri: &SharedUri) -> ImageSource {
    let text = uri.as_ref();
    if text.starts_with("http://") || text.starts_with("https://") || text.starts_with("data:") {
        return ImageSource::from(uri.clone());
    }
    let path = text.strip_prefix("file://").unwrap_or(text).replace("%20", " ");
    ImageSource::from(folder.join(path))
}
