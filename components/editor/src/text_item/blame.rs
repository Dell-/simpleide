//! An optional column that follows the editor's laid-out buffer rows.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use editor::file;
use editor_points::{BlameSpan, FileHistory};
use gpui_kit::component;
use gpui_kit::component::input::{EditorState, RopeExt as _};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::TextView;
use crate::notice_bar::one_line;

actions!(editor_text, [ToggleBlame]);

pub(super) const COLUMN_WIDTH: f32 = 152.;
const LOOK_AGAIN: Duration = Duration::from_millis(400);
const CHECK_HEAD: Duration = Duration::from_secs(3);
/// After no answer the next look waits this many times as long as that one took.
const REST: u32 = 10;

#[derive(Default)]
pub(super) struct Blame {
    worker: Option<Task<()>>,
    shown: Option<Snapshot>,
    generation: u64,
    #[cfg(feature = "test-support")]
    pub(super) menu_offer: std::cell::Cell<Option<bool>>,
}

impl Blame {
    pub(super) fn is_enabled(&self) -> bool {
        self.worker.is_some()
    }

    pub(super) fn text_changed(&mut self) {
        self.generation += 1;
    }
}

struct Snapshot {
    path: PathBuf,
    generation: u64,
    /// Of the text that was asked about.
    lines: usize,
    /// Or the words to show in their place.
    spans: Result<Rc<Vec<BlameSpan>>, &'static str>,
}

impl TextView {
    pub(super) fn toggle_blame(&mut self, _: &ToggleBlame, _: &mut Window, cx: &mut Context<Self>) {
        if self.blame.worker.take().is_some() {
            self.blame.shown = None;
        } else if let Some(history) = self.history() {
            self.blame.worker = Some(cx.spawn(async move |view, cx| blame_worker(history, view, cx).await));
        }
        cx.notify();
    }

    pub(super) fn blame_column(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) -> impl IntoElement {
        let (state, scroll, focus) = (editor.clone(), editor.clone(), editor.focus_handle(cx));
        let view = cx.weak_entity();
        let loading = self.history().map_or("", |history| history.blame_loading);
        let labels = move |cx: &App| {
            let Some(view) = view.upgrade() else { return Vec::new() };
            let editor = state.read(cx);
            let view = view.read(cx);
            let Some(snapshot) = &view.blame.shown else { return vec![message(loading)] };
            // Until an edit is asked about, the rows keep their authors; not when they have moved.
            let stale = snapshot.generation != view.blame.generation;
            if snapshot.path != view.path || (stale && snapshot.lines != editor.text().lines_len()) {
                return Vec::new();
            }
            match &snapshot.spans {
                Ok(spans) => row_labels(visible_rows(editor), spans),
                Err(words) => vec![message(words)],
            }
        };
        let drawing = canvas(
            move |bounds, window, cx| {
                let mut labels = labels(cx);
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for (top, label) in &mut labels {
                        let origin = point(bounds.left(), top.unwrap_or(bounds.top()));
                        label.prepaint_as_root(origin, bounds.size.map(AvailableSpace::Definite), window, cx);
                    }
                });
                labels
            },
            |bounds, mut labels, window, cx| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for (_, label) in &mut labels {
                        label.paint(window, cx);
                    }
                });
            },
        )
        .size_full();
        div()
            .id("blame")
            .test_support()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(px(COLUMN_WIDTH))
            .bg(rgb(theme::BG_CHROME))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    window.focus(&focus, cx);
                    this.menu_at(NativeMenu::new(), true, cx).show(event.position, window, cx);
                }),
            )
            .on_scroll(move |event, _, cx| {
                let delta = event.delta.pixel_delta(px(theme::EDITOR_LINE_HEIGHT));
                scroll.update(cx, |editor, cx| editor.scroll_by_y_f64(f64::from(f32::from(delta.y)), cx));
                cx.stop_propagation();
            })
            .child(drawing)
    }
}

async fn blame_worker(history: FileHistory, view: WeakEntity<TextView>, cx: &mut AsyncApp) {
    let mut previous: Option<(PathBuf, u64)> = None;
    let mut revision = Err("");
    let mut check_head = cx.background_executor().now();
    // The edit seen by the last look: Git is asked once the typing has stopped for one look.
    let mut resting = None;
    loop {
        let Ok(Some((path, generation, text, format, on_screen))) = view.update(cx, |view, cx| {
            let text = view.editor.as_ref()?.read(cx).text().clone();
            Some((view.path.clone(), view.blame.generation, text, view.format, view.on_screen()))
        }) else {
            break;
        };
        if !on_screen {
            cx.background_executor().timer(LOOK_AGAIN).await;
            continue;
        }
        let now = cx.background_executor().now();
        let moved = previous.as_ref().is_none_or(|(old, _)| old != &path);
        let mut revision_changed = false;
        let mut unanswered = false;
        if moved || now >= check_head {
            let path = path.clone();
            let head = cx.background_spawn(async move { (history.revision)(&path) }).await;
            revision_changed = head != revision;
            revision = head;
            unanswered = revision.is_err();
            check_head = now + CHECK_HEAD;
        }
        let edited = previous.as_ref().is_some_and(|(_, version)| *version != generation);
        let rested = resting.replace(generation) == Some(generation);
        if moved || revision_changed || (edited && rested) {
            let lines = text.lines_len();
            let spans = match &revision {
                Ok(_) => {
                    let path = path.clone();
                    let ask = async move { (history.blame)(&path, &file::encode(&text.to_string(), &format)) };
                    cx.background_spawn(ask).await
                }
                Err(words) => Err(*words),
            };
            previous = Some((path.clone(), generation));
            unanswered = spans.is_err();
            if view
                .update(cx, |view, cx| {
                    view.blame.shown = Some(Snapshot { path, generation, lines, spans: spans.map(Rc::new) });
                    cx.notify();
                })
                .is_err()
            {
                break;
            }
        }
        let took = if unanswered { cx.background_executor().now() - now } else { Duration::ZERO };
        cx.background_executor().timer(LOOK_AGAIN.max(took * REST)).await;
    }
}

fn visible_rows(editor: &EditorState) -> Vec<(usize, Bounds<Pixels>)> {
    let Some(visible) = editor.visible_row_range() else { return Vec::new() };
    let map = editor.display_map();
    let mut rows = Vec::new();
    for display_row in visible {
        let row = map.display_row_to_buffer_line(display_row);
        if rows.last().is_none_or(|&(previous, _)| row != previous)
            && let Some(bounds) = editor.row_bounds(row)
        {
            rows.push((row, bounds));
        }
    }
    rows
}

/// A label and its top edge; without one it stands at the top of the column.
type Label = (Option<Pixels>, AnyElement);

fn row_labels(rows: Vec<(usize, Bounds<Pixels>)>, spans: &[BlameSpan]) -> Vec<Label> {
    let mut labels = Vec::new();
    for (row, rect) in rows {
        let group = spans.partition_point(|span| span.rows.end <= row);
        let Some(commit) =
            spans.get(group).filter(|span| span.rows.contains(&row)).and_then(|span| span.attribution.as_ref())
        else {
            continue;
        };
        let text = format!("{}  {}", commit.date, commit.author);
        let label = line()
            .h(rect.size.height)
            .text_color(rgb(theme::FG))
            .when(group % 2 == 0, |label| label.bg(rgb(theme::LIST_ACTIVE)))
            .child(one_line(("blame-name", row), text.into(), Vec::new()));
        labels.push((Some(rect.top()), label.into_any_element()));
    }
    labels
}

fn message(text: &'static str) -> Label {
    (None, line().pt(px(4.)).text_color(rgb(theme::FG_MUTED)).child(component::label::Label::new(text)).into_any_element())
}

fn line() -> Div {
    div().w(px(COLUMN_WIDTH)).px(px(6.)).text_size(px(12.)).line_height(px(theme::EDITOR_LINE_HEIGHT))
}
