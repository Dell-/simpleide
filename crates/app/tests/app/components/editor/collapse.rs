//! The click on the Editor's icon hides the panel whatever the tab shows (focused -> hidden).

use layout::KindState;

use super::image::ppm;
use super::large::{folder_with, large_setup, numbered_lines, size_limit};
use super::*;

impl Fixture {
    /// The icon's state after each of four clicks, the focus being in the Editor before the first.
    fn four_clicks(&self, cx: &mut TestAppContext) -> [KindState; 4] {
        [(); 4].map(|()| {
            self.click("kind-editor", cx);
            self.frame(cx);
            self.editor_icon(cx)
        })
    }
}

const HIDES_AND_SHOWS: [KindState; 4] =
    [KindState::Hidden, KindState::Focused, KindState::Hidden, KindState::Focused];

fn active(cx: &mut TestAppContext, folder: &Path) -> Fixture {
    let app = opened(cx, folder);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app
}

// Breaks (bug): what the tab shows does not hold the focus the frame gave it, so the icon says "Focus Editor" for ever
// and no click hides the panel.
#[gpui_kit::test]
fn a_click_on_the_icon_hides_the_editor_whatever_the_tab_shows(cx: &mut TestAppContext) {
    let (_guard, folder) =
        folder_with(&[("a.txt", b"one\n"), ("b.md", b"# two\n"), ("big.log", numbered_lines(2_000).as_bytes())]);
    ppm(&folder, "logo.ppm", 64, 32);
    let app = active(cx, &folder);
    let _probe = large_setup(cx, size_limit(1_000), 1024);

    app.open_kept(&folder.join("a.txt"), cx);
    app.wait_for_editor_text("one\n", cx);
    assert_eq!(app.four_clicks(cx), HIDES_AND_SHOWS, "a text");

    app.open_kept(&folder.join("logo.ppm"), cx);
    app.wait_until("the picture's tab", cx, |app, cx| app.active_tab(cx).as_deref() == Some("logo.ppm"));
    app.frame(cx);
    assert_eq!(app.four_clicks(cx), HIDES_AND_SHOWS, "a picture");

    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    assert_eq!(app.four_clicks(cx), HIDES_AND_SHOWS, "a large file");

    app.open_kept(&folder.join("b.md"), cx);
    app.wait_for_editor_text("# two\n", cx);
    assert_eq!(app.four_clicks(cx), HIDES_AND_SHOWS, "Markdown, the source");
    app.click("markdown-toggle", cx);
    app.frame(cx);
    assert!(app.shows("markdown-preview", cx), "precondition");
    assert_eq!(app.four_clicks(cx), HIDES_AND_SHOWS, "Markdown, the rendered text");
}

// Breaks (bug): the switch back to the source, or a Reveal out of the rendered text, leaves the keys outside the text;
// a key typed over the rendered text changes the hidden source.
#[gpui_kit::test]
fn the_keys_follow_the_switch_between_the_rendered_text_and_the_source(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("b.md", b"two\n")]);
    let path = folder.join("b.md");
    let app = active(cx, &folder);
    app.open_kept(&path, cx);
    app.wait_for_editor_text("two\n", cx);
    app.click("markdown-toggle", cx);
    app.frame(cx);
    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("two\n"), "the rendered text takes no letter");
    app.click("markdown-toggle", cx);
    app.frame(cx);
    app.type_key("y", Some("y"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("ytwo\n"), "the source again");

    app.click("markdown-toggle", cx);
    app.frame(cx);
    app.reveal(&path, (1, 1), Opening::Reveal, cx);
    app.wait_for_cursor((0, 0), cx);
    app.type_key("z", Some("z"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("zytwo\n"), "after a Reveal");
}

// Breaks (bug): Ctrl+S does nothing over the rendered text; Compare left for the rendered text keeps the focus on the
// view that is gone, so the keys are dead and the icon's click hides nothing.
#[gpui_kit::test]
fn a_save_and_a_compare_out_of_the_rendered_text_give_the_focus_back_to_it(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("b.md", b"two\n")]);
    let path = folder.join("b.md");
    let app = active(cx, &folder);
    app.open_kept(&path, cx);
    app.wait_for_editor_text("two\n", cx);
    app.type_key("x", Some("x"), cx);
    app.click("markdown-toggle", cx);
    app.frame(cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save", cx, |_, _| std::fs::read(&path).unwrap() == b"xtwo\n");

    app.click("markdown-toggle", cx);
    app.frame(cx);
    app.type_key("y", Some("y"), cx);
    app.click("markdown-toggle", cx);
    app.frame(cx);
    std::fs::write(&path, "theirs, and longer\n").unwrap();
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the refused save", cx, |app, cx| !app.notices(cx).is_empty());
    app.compare(cx);
    app.click("compare-back", cx);
    app.wait_to_leave_compare(cx);
    app.frame(cx);
    assert!(app.shows("markdown-preview", cx), "precondition: the rendered text again");
    assert_eq!(app.four_clicks(cx), HIDES_AND_SHOWS);
}
