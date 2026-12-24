//! The find bar of the text tab, searched in the background.
#![allow(clippy::single_range_in_vec_init, reason = "`vec![2..5]` is a list of one marked range")]

use std::ops::Range;

use ::frame::test_support::AppAssets;
use editor_component::test_support::{Current, FindStatus, StatusWords, status_words};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{AssetSource as _, Bounds, Pixels, rgb, rgba};

use super::*;

mod keys;
mod look;
mod replace;
mod search;

/// The theme's selection colour, which it does not name outside itself.
const SELECTION: u32 = 0x264f78;

/// Three matches of `needle` on screen, one a line.
const THREE: &str = "one needle\ntwo needle\nthree needle\n";
const NEEDLES: [Range<usize>; 3] = [4..10, 15..21, 28..34];

/// `text` open in an active window, with the keys in the text and the cursor at its start.
fn active_text(text: &str, cx: &mut TestAppContext) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), text).unwrap();
    let app = opened(cx, &folder);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(text, cx);
    // The kit paints the focused selection, and its own marks, in an active window only.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.click_text(cx);
    app.type_key("ctrl-home", None, cx);
    (guard, folder, app)
}

impl Fixture {
    /// Where `range` of the active text was last drawn.
    fn drawn_at(&self, range: &Range<usize>, cx: &mut TestAppContext) -> Bounds<Pixels> {
        let editor = self.text_view(cx, |view, _| view.editor_state()).flatten().expect("a text");
        cx.update(|cx| editor.read(cx).range_to_bounds(range)).expect("on screen")
    }
}

/// What the tests of the bar read and do, in the text tab.
impl Fixture {
    /// The count, or the message in its place, as the bar shows it.
    fn status(&self, cx: &mut TestAppContext) -> String {
        self.status_shown(cx).text
    }

    fn status_shown(&self, cx: &mut TestAppContext) -> StatusWords {
        self.text_view(cx, |view, cx| view.find_status(cx)).flatten().expect("the bar's status")
    }

    /// The ranges of the two collections: the current match's and the others'.
    fn find_marks(&self, cx: &mut TestAppContext) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        self.text_view(cx, |view, cx| view.find_marks(cx)).flatten().expect("the two collections")
    }

    /// Lets what was released run, and draws.
    fn run_and_draw(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        self.frame(cx);
    }

    /// Puts `text` in the place of the focused field's selection, as one change.
    pub(super) fn paste(&self, text: &str, cx: &mut TestAppContext) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
        self.type_key("ctrl-v", None, cx);
    }

    /// Replaces all the text of the focused field, as one change.
    pub(super) fn refill(&self, text: &str, cx: &mut TestAppContext) {
        self.type_key("ctrl-a", None, cx);
        self.paste(text, cx);
    }

    /// All the text of the focused field.
    pub(super) fn field(&self, cx: &mut TestAppContext) -> String {
        cx.write_to_clipboard(ClipboardItem::new_string("nothing was copied".into()));
        self.type_key("ctrl-a", None, cx);
        self.type_key("ctrl-c", None, cx);
        cx.read_from_clipboard().and_then(|item| item.text()).expect("a text")
    }

    /// The text of the editor's selection.
    fn selection_string(&self, cx: &mut TestAppContext) -> String {
        let editor = self.text_view(cx, |view, _| view.editor_state()).flatten().expect("a text");
        cx.update(|cx| {
            let state = editor.read(cx);
            state.value()[state.selected_range()].to_string()
        })
    }

    /// Whether the button with this id is disabled.
    fn disabled(&self, id: &'static str, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, _| window.try_find(id).expect(id).disabled() == Some(true))
            .unwrap()
    }
}

fn same_place(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() <= 1.;
    near(a.left(), b.left()) && near(a.top(), b.top()) && near(a.right(), b.right()) && near(a.bottom(), b.bottom())
}

/// More than a touching edge is shared.
fn overlaps(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let shared = a.intersect(&b).size;
    f32::from(shared.width) > 1. && f32::from(shared.height) > 1.
}

/// The frame has the current mark at `NEEDLES[current]`, the other mark at the two others, no selection's fill over the
/// current one, and the two collections hold the same.
fn assert_marked(app: &Fixture, current: usize, cx: &mut TestAppContext) {
    let at = NEEDLES.map(|range| app.drawn_at(&range, cx));
    let others: Vec<usize> = (0..3).filter(|&index| index != current).collect();

    let marked = app.paths(rgb(theme::FIND_MATCH), cx);
    assert!(marked.len() == 1 && same_place(marked[0], at[current]), "current {current}: {marked:?}, matches {at:?}");
    let mut marked = app.paths(rgba(theme::FIND_OTHER), cx);
    marked.sort_by(|a, b| f32::from(a.top()).total_cmp(&f32::from(b.top())));
    assert!(
        marked.len() == 2 && others.iter().zip(&marked).all(|(&index, &mark)| same_place(mark, at[index])),
        "current {current}: the others {marked:?}, matches {at:?}"
    );
    for color in [SELECTION, theme::SELECTION_INACTIVE] {
        let over: Vec<_> = app.paths(rgb(color), cx).into_iter().filter(|&fill| overlaps(fill, at[current])).collect();
        assert!(over.is_empty(), "a selection's fill {color:#x} over the current match: {over:?}");
    }

    let marks = app.text_view(cx, |view, cx| view.find_marks(cx)).flatten().expect("the two collections");
    assert_eq!(marks, (vec![NEEDLES[current].clone()], others.iter().map(|&index| NEEDLES[index].clone()).collect()));
}

// Checks the helper that the two tests of the marks read the frame with. Breaks (bug): a reader of the frame's paths that sees
// none, so that a missing mark is taken for a kit that cannot paint it.
#[gpui_kit::test]
fn a_plain_selection_in_the_focused_text_is_a_path_of_the_selection_colour(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    assert!(app.paths(rgb(SELECTION), cx).is_empty(), "nothing is selected yet");
    for _ in 0..3 {
        app.type_key("shift-right", None, cx);
    }
    let selected = app.paths(rgb(SELECTION), cx);
    let at = app.drawn_at(&(0..3), cx);
    assert!(selected.len() == 1 && same_place(selected[0], at), "{selected:?}, the selection {at:?}");
}

// Breaks (bug): the selection's fill over the current match, so every match looks the same; or the current match's
// colour does not move with a step.
#[gpui_kit::test]
fn the_current_match_and_the_others_are_painted_in_their_own_colours(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    app.find("needle", cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some(THREE), "the typing goes to the bar's field");
    assert_marked(&app, 0, cx);
    assert!(app.shows("find-bar", cx));
    app.type_key("enter", None, cx);
    assert_marked(&app, 1, cx);
}

#[test]
fn every_icon_of_the_bar_is_served() {
    use Lucide::{CaseSensitive, ChevronLeft, ChevronRight, Close, Regex, Replace, WholeWord};
    for icon in [CaseSensitive, WholeWord, Regex, Replace, ChevronLeft, ChevronRight, Close] {
        assert!(AppAssets.load(&icon.path()).unwrap().is_some(), "{icon:?}");
    }
}
