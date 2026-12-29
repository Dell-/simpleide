//! Git in the window: the rows of the tree, the changed lines and the blame column, over real repositories; and what the
//! Editor asks of any part that knows a file's history.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use contract::{Component, Contributes, Opening, Point as _};
use editor_points::{BlameSpan, FileHistory, Version};
use gpui_kit::component::input::{GutterColumn, InputHitArea};
use gpui_kit::{Bounds, Focusable, Modifiers, MouseButton, TestAppContext, point, px, rgb};

use super::editor::surface::{long_file, numbered_lines};
use crate::*;

const PARTS: &[Component] = &[file_tree_component::COMPONENT, editor_component::COMPONENT, git_component::COMPONENT];

fn opened(cx: &mut TestAppContext, folder: &Path) -> Fixture {
    opened_with(PARTS, folder, cx)
}

fn opened_with(parts: &'static [Component], folder: &Path, cx: &mut TestAppContext) -> Fixture {
    let app = open_list(cx, parts, Some(folder));
    app.wait_for_files("listing", cx, |app, cx| !app.tree_names(cx).is_empty());
    app
}

#[gpui_kit::test]
fn git_status_in_tree_updates_when_the_index_changes(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let git = |args: &[&str]| git_in(&folder, args);
    git(&["init", "-q"]);
    std::fs::write(folder.join("a.txt"), "example").unwrap();
    let app = opened(cx, &folder);
    app.wait_for_files("untracked status", cx, |app, cx| {
        app.row_tooltip("a.txt", cx).as_deref() == Some("Untracked by Git")
    });

    git(&["add", "a.txt"]);
    cx.executor().advance_clock(std::time::Duration::from_secs(10));
    app.wait_for_files("staged status", cx, |app, cx| {
        app.row_tooltip("a.txt", cx).as_deref() == Some("Added to Git")
    });
}

#[gpui_kit::test]
fn git_line_marks_are_painted_clear_on_commit_and_follow_unsaved_edits(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let git = |args: &[&str]| git_in(&folder, args);
    git(&["init", "-q"]);
    let path = folder.join("a.txt");
    std::fs::write(&path, "gone\nkeep\nold\nsame\n").unwrap();
    git(&["add", "a.txt"]);
    git(&["commit", "-qm", "Initial"]);
    let current = "keep\nnew\nsame\nadded\n";
    std::fs::write(&path, current).unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(current, cx);
    let paints = |app: &Fixture, cx: &mut TestAppContext| {
        [theme::ERROR, theme::LINK, theme::GIT_ADDED].map(|color| {
            let expected = gpui_kit::Rgba::from(gpui_kit::Hsla::from(rgb(color)));
            app.fills(|fill| fill == expected, cx).iter().any(|rect| rect.2 == 3.)
        })
    };
    let step = |cx: &mut TestAppContext| {
        cx.executor().advance_clock(std::time::Duration::from_millis(200));
        cx.run_until_parked();
        app.frame(cx);
    };
    app.wait_for_files("Git marks", cx, |app, cx| {
        step(cx);
        paints(app, cx) == [true; 3]
    });
    git(&["add", "a.txt"]);
    git(&["commit", "-qm", "Changes"]);
    cx.executor().advance_clock(std::time::Duration::from_secs(4));
    app.wait_for_files("clean Git gutter", cx, |app, cx| {
        step(cx);
        paints(app, cx) == [false; 3]
    });

    app.reveal(&path, (1, 1), Opening::Reveal, cx);
    app.type_key("x", Some("x"), cx);
    step(cx);
    app.wait_for_files("mark for an unsaved edit", cx, |app, cx| paints(app, cx) == [false, true, false]);
    assert_eq!(std::fs::read_to_string(path).unwrap(), current);
}

/// A point on the number of the first line.
fn line_number(app: &Fixture, cx: &mut TestAppContext) -> (f32, f32) {
    let editor = app.text_view(cx, |view, _| view.editor_state()).flatten().expect("an editor");
    cx.update(|cx| {
        let editor = editor.read(cx);
        let row = editor.row_bounds(0).unwrap();
        let y = row.center().y;
        let numbers = |x: &gpui_kit::Pixels| {
            let hit = editor.hit_test(point(*x, y));
            hit.is_some_and(|hit| matches!(hit.area, InputHitArea::Gutter { column: Some(GutterColumn::LineNumbers), .. }))
        };
        let x = (0..100).map(|offset| row.left() + px(offset as f32)).find(numbers).expect("the line number");
        (f32::from(x), f32::from(y))
    })
}

fn git_in(folder: &Path, args: &[&str]) {
    let mut command = std::process::Command::new("git");
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"] {
        command.env_remove(name);
    }
    let output = command
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgSign=false"])
        .args(["-c", "core.autocrlf=false"])
        .args(args)
        .current_dir(folder)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", folder.join("empty-config"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[gpui_kit::test]
fn git_mark_hover_and_click_show_the_clicked_change(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, "keep\nold\nkeep this too\n").unwrap();
    git_in(&folder, &["init", "-q"]);
    git_in(&folder, &["add", "a.txt"]);
    git_in(&folder, &["commit", "-qm", "Initial"]);
    let current = "keep\nédit\nkeep this too\nadded\nanother line";
    std::fs::write(&path, current).unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(current, cx);
    let fills = |color, cx: &mut TestAppContext| {
        let expected = gpui_kit::Rgba::from(gpui_kit::Hsla::from(rgb(color)));
        app.fills(|fill| fill == expected, cx)
    };
    let wait_marks = |wanted, cx: &mut TestAppContext| {
        app.wait_for_files("Git marks", cx, |app, cx| {
            cx.executor().advance_clock(std::time::Duration::from_millis(200));
            cx.run_until_parked();
            app.frame(cx);
            [theme::LINK, theme::GIT_ADDED].map(|color| fills(color, cx).iter().any(|rect| rect.2 == 3.)) == wanted
        });
    };
    wait_marks([true, true], cx);
    let marker = |color, cx: &mut TestAppContext| {
        let (x, y, width, height) = fills(color, cx).into_iter().find(|rect| rect.2 == 3.).unwrap();
        point(px(x + width / 2.), px(y + height / 2.))
    };
    let modified = marker(theme::LINK, cx);
    let added = marker(theme::GIT_ADDED, cx);
    let click = |at, cx: &mut TestAppContext| {
        let mut window = app.window_context(cx);
        window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        window.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        app.frame(cx);
    };
    app.window_context(cx).simulate_mouse_move(modified, None, Modifiers::default());
    app.frame(cx);
    assert!(fills(theme::LINK, cx).iter().any(|rect| rect.2 > 3. && rect.2 <= 8.), "the hovered marker widens");
    assert!(!app.shows("change-diff", cx), "hover alone keeps the editor unobstructed");

    click(modified, cx);
    app.wait_until("the modified hunk", cx, |app, cx| app.shows("change-diff-content", cx));
    let rollback = app.bounds_of("change-diff-rollback", cx);
    assert_eq!(rollback.size.width, rollback.size.height, "Rollback fits a square toolbar slot");
    cx.update_window(app.window.into(), |_, window, _| {
        let button = gpui_kit::base::test_support::find(window, &[], &"change-diff-rollback".into()).unwrap();
        assert_eq!(button.label(), Some("Rollback"), "the icon gets its accessible name from the tooltip");
    })
    .unwrap();
    let before = gpui_kit::Rgba::from(gpui_kit::Hsla::from(gpui_kit::rgba(theme::DIFF_REMOVED)));
    assert!(!app.fills(|fill| fill == before, cx).is_empty(), "a modification shows the old text too");
    app.type_key("escape", None, cx);
    assert!(!app.shows("change-diff", cx));

    app.window_context(cx).simulate_mouse_move(added, None, Modifiers::default());
    app.frame(cx);
    click(added, cx);
    app.wait_until("the added hunk", cx, |app, cx| app.shows("change-diff-content", cx));
    assert!(app.fills(|fill| fill == before, cx).is_empty(), "an addition has no old text");
    click(modified + point(px(110.), px(-9.)), cx);
    assert!(!app.shows("change-diff", cx));
    assert_eq!(app.editor_text(cx).as_deref(), Some(current));

    for (at, rolled_back, remaining) in [
        (modified, "keep\nold\nkeep this too\nadded\nanother line", [false, true]),
        (added, "keep\nédit\nkeep this too\n", [true, false]),
    ] {
        click(at, cx);
        app.wait_until("the diff to roll back", cx, |app, cx| app.shows("change-diff-content", cx));
        assert!(app.shows("change-diff-rollback", cx), "the open diff offers Rollback");
        app.click("change-diff-rollback", cx);
        app.wait_for_editor_text(rolled_back, cx);
        assert!(!app.shows("change-diff", cx));
        wait_marks(remaining, cx);
        let undo = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
        app.type_key(undo, None, cx);
        assert_eq!(app.editor_text(cx).as_deref(), Some(current), "one Undo restores just the rolled-back hunk");
        wait_marks([true, true], cx);
    }
}

#[gpui_kit::test]
fn git_deleted_markers_open_their_diff_when_clicked(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, "removed first\nkeep a\nremoved middle\nkeep b\nold\nkeep c\nremoved last\n").unwrap();
    git_in(&folder, &["init", "-q"]);
    git_in(&folder, &["add", "a.txt"]);
    git_in(&folder, &["commit", "-qm", "Initial"]);
    let current = "keep a\nkeep b\nedited\nkeep c\n";
    std::fs::write(&path, current).unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(current, cx);

    let red = gpui_kit::Rgba::from(gpui_kit::Hsla::from(rgb(theme::ERROR)));
    let marks = |cx: &mut TestAppContext| app.fills(|fill| fill == red, cx);
    let markers = |cx: &mut TestAppContext| {
        let mut markers = marks(cx);
        markers.retain(|rect| rect.2 == 3.);
        markers.dedup();
        markers
    };
    app.wait_for_files("the red markers", cx, |app, cx| {
        cx.executor().advance_clock(std::time::Duration::from_millis(200));
        cx.run_until_parked();
        app.frame(cx);
        markers(cx).len() == 3
    });
    let marks_at = markers(cx);
    let editor = app.text_view(cx, |view, _| view.editor_state()).flatten().expect("an editor");
    let viewport = cx.update(|cx| editor.read(cx).input_bounds());
    for index in [0, 2, 1] {
        let (x, y, width, height) = marks_at[index];
        let y = px(y + height / 2.).clamp(viewport.top() + px(1.), viewport.bottom() - px(1.));
        let at = point(px(x + width / 2.), y);
        let mut window = app.window_context(cx);
        window.simulate_mouse_move(at, None, Modifiers::default());
        app.frame(cx);
        assert!(
            marks(cx).iter().any(|&(x, top, width, height)| {
                width > 3. && Bounds::new(point(px(x), px(top)), gpui_kit::size(px(width), px(height))).contains(&at)
            }),
            "the deletion marker widens under the pointer"
        );
        window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        window.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        app.wait_until("the clicked deletion's diff", cx, |app, cx| app.shows("change-diff-content", cx));
        if index != 1 {
            app.type_key("escape", None, cx);
            assert!(!app.shows("change-diff", cx));
        }
    }

    app.click("change-diff-rollback", cx);
    app.wait_for_editor_text("keep a\nremoved middle\nkeep b\nedited\nkeep c\n", cx);
    let undo = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
    app.type_key(undo, None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some(current));
}

#[gpui_kit::test]
fn git_diff_arrows_follow_offscreen_hunks_in_file_order(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    let between = numbered_lines(150);
    std::fs::write(&path, format!("old\n{between}\nremoved\nkeep\n")).unwrap();
    git_in(&folder, &["init", "-q"]);
    git_in(&folder, &["add", "a.txt"]);
    git_in(&folder, &["commit", "-qm", "Initial"]);
    let current = format!("changed\n{between}\nkeep\nadded\n");
    std::fs::write(&path, &current).unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&current, cx);
    let modified = gpui_kit::Rgba::from(gpui_kit::Hsla::from(rgb(theme::LINK)));
    let mark = |cx: &mut TestAppContext| app.fills(|fill| fill == modified, cx).into_iter().find(|rect| rect.2 == 3.);
    app.wait_for_files("the first Git hunk", cx, |app, cx| {
        cx.executor().advance_clock(std::time::Duration::from_millis(200));
        cx.run_until_parked();
        app.frame(cx);
        mark(cx).is_some()
    });
    let (x, y, width, height) = mark(cx).unwrap();
    let at = point(px(x + width / 2.), px(y + height / 2.));
    let mut window = app.window_context(cx);
    window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    app.wait_until("the first diff", cx, |app, cx| app.shows("change-diff-content", cx));

    let disabled = |id: &'static str, cx: &mut TestAppContext| {
        cx.update_window(app.window.into(), |_, window, _| {
            gpui_kit::base::test_support::find(window, &[], &id.into()).expect(id).disabled() == Some(true)
        })
        .unwrap()
    };
    let previous = "change-diff-previous";
    let next = "change-diff-next";
    assert!(disabled(previous, cx));
    assert!(!disabled(next, cx));

    let step = |direction, row, cx: &mut TestAppContext| {
        app.click(direction, cx);
        app.wait_until("the selected hunk and its diff", cx, |app, cx| {
            app.cursor_at(cx) == Some((row, 0)) && app.shows("change-diff-content", cx)
        });
    };
    step(next, 151, cx);
    assert!(app.scrolled(cx) < -1000., "the deleted hunk is outside the original viewport");
    assert!(!disabled(previous, cx) && !disabled(next, cx));
    let before = gpui_kit::Rgba::from(gpui_kit::Hsla::from(gpui_kit::rgba(theme::DIFF_REMOVED)));
    assert!(!app.fills(|fill| fill == before, cx).is_empty(), "the deleted hunk shows removed text");
    step(next, 152, cx);
    assert!(disabled(next, cx));
    assert!(app.fills(|fill| fill == before, cx).is_empty(), "the added hunk shows its own diff");
    step(previous, 151, cx);
    step(previous, 0, cx);
    assert_eq!(app.scrolled(cx), 0.);
    assert!(disabled(previous, cx));
    assert_eq!(app.editor_text(cx).as_deref(), Some(current.as_str()));
}

#[gpui_kit::test]
fn git_blame_toggles_from_the_gutter_and_follows_editor_rows(cx: &mut TestAppContext) {
    let (_guard, folder) = long_file();
    let path = folder.join("a.txt");
    std::fs::write(&path, numbered_lines(300).replace('\n', "\r\n")).unwrap();
    git_in(&folder, &["init", "-q"]);
    git_in(&folder, &["add", "a.txt"]);
    git_in(&folder, &["commit", "-qm", "Initial"]);
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&numbered_lines(300), cx);
    let editor = app.text_view(cx, |view, _| view.editor_state()).flatten().expect("an editor");
    let first = cx.update(|cx| editor.read(cx).range_to_bounds(&(0..1))).expect("the first letter");
    let gutter = line_number(&app, cx);
    let offer = |cx: &mut TestAppContext| app.text_view(cx, |view, _| view.blame_menu_offer()).unwrap();
    let toggle = |cx: &mut TestAppContext| {
        // The platform menu can be absent in a headless test. Dispatch its action to the editor.
        app.type_key("escape", None, cx);
        cx.update_window(app.window.into(), |_, window, cx| {
            let action = cx.build_action("editor_text::ToggleBlame", None).unwrap();
            editor.focus_handle(cx).dispatch_action(action.as_ref(), window, cx);
        })
        .unwrap();
        app.frame(cx);
    };
    assert!(!app.shows("blame", cx));
    app.right_at(gutter, cx);
    assert_eq!(offer(cx), Some(false));
    toggle(cx);
    let column = app.bounds_of("blame", cx);
    let shifted = cx.update(|cx| editor.read(cx).range_to_bounds(&(0..1))).unwrap();
    assert_eq!(shifted.left() - first.left(), column.size.width);

    let band = gpui_kit::Rgba::from(gpui_kit::Hsla::from(rgb(theme::LIST_ACTIVE)));
    let aligned = |row, cx: &mut TestAppContext| {
        let rect = cx.update(|cx| editor.read(cx).row_bounds(row)).unwrap();
        app.fills(|fill| fill == band, cx).iter().any(|&(x, y, width, height)| {
            [column.left(), rect.top(), column.size.width, rect.size.height]
                .into_iter()
                .zip([x, y, width, height])
                .all(|(expected, actual)| (f32::from(expected) - actual).abs() <= 1.)
        })
    };
    app.wait_until("the first Git blame row", cx, |_, cx| aligned(0, cx));
    cx.update(|cx| editor.update(cx, |editor, cx| editor.set_scroll_y_f64(-220., cx)));
    app.frame(cx);
    assert!(aligned(12, cx));

    app.right_at((f32::from(column.center().x), f32::from(column.center().y)), cx);
    assert_eq!(offer(cx), Some(true));
    toggle(cx);
    assert!(!app.shows("blame", cx));
    app.right_at((f32::from(first.left()) + 20., f32::from(first.center().y) + 44.), cx);
    assert_eq!(offer(cx), None);
}

// Breaks (bug): the tree or the Editor shows Git, or breaks, in a program built or run without the Git part.
#[gpui_kit::test]
fn without_the_git_part_the_tree_and_the_editor_show_none_of_it(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, "one\n").unwrap();
    git_in(&folder, &["init", "-q"]);
    git_in(&folder, &["add", "a.txt"]);
    let app = opened_with(&PARTS[..2], &folder, cx);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\n", cx);
    for _ in 0..5 {
        cx.executor().advance_clock(Duration::from_secs(4));
        app.frame(cx);
    }
    assert_eq!(app.row_tooltip("a.txt", cx), None);
    let added = gpui_kit::Rgba::from(gpui_kit::Hsla::from(rgb(theme::GIT_ADDED)));
    assert!(app.fills(|fill| fill == added, cx).is_empty());
    app.right_at(line_number(&app, cx), cx);
    assert_eq!(app.text_view(cx, |view, _| view.blame_menu_offer()).unwrap(), None);
}

/// What the Editor asked of `ASKED_PART`, by all the tests of this process: each looks for its own folder's files.
static VERSIONS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static BLAMED: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());

const ASKED_PART: Component = Component {
    contributes: &[Contributes { point: FileHistory::ID, what: "Editor: counts the questions" }],
    start: |start| {
        start.contribute::<FileHistory>(FileHistory {
            blame_label: "Blame",
            blame_loading: "",
            version: |path| {
                VERSIONS.lock().unwrap().push(path.to_path_buf());
                Some(Version::Committed("1".into()))
            },
            read: |path, _, _| {
                // The first question about this file gets no answer.
                static FAILED: AtomicBool = AtomicBool::new(false);
                let fails = path.ends_with("slow.txt") && !FAILED.swap(true, Ordering::SeqCst);
                (!fails).then(|| b"one\n".to_vec())
            },
            revision: |_| Ok("1".into()),
            blame: |path, text| {
                BLAMED.lock().unwrap().push((path.to_path_buf(), String::from_utf8(text.to_vec()).unwrap()));
                if path.ends_with("slow.txt") {
                    return Err("too long");
                }
                Ok(vec![BlameSpan { rows: 0..1, attribution: None }])
            },
        });
    },
    ..git_component::COMPONENT
};
const ASKED: &[Component] = &[file_tree_component::COMPONENT, editor_component::COMPONENT, ASKED_PART];

fn pass(times: usize, step: Duration, app: &Fixture, cx: &mut TestAppContext) {
    for _ in 0..times {
        cx.executor().advance_clock(step);
        cx.run_until_parked();
        app.frame(cx);
    }
}

// Breaks: every open tab starts programs every few seconds, seen or not; or a tab shown again is asked about no more.
#[gpui_kit::test]
fn only_the_file_on_screen_is_asked_about(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let [a, b] = ["a.txt", "b.txt"].map(|name| folder.join(name));
    std::fs::write(&a, "one\n").unwrap();
    std::fs::write(&b, "two\n").unwrap();
    let app = opened_with(ASKED, &folder, cx);
    let asked = |path: &Path| VERSIONS.lock().unwrap().iter().filter(|asked| *asked == path).count();
    app.open_file(a.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\n", cx);
    app.wait_until("a question about the first file", cx, |_, _| asked(&a) > 0);
    app.open_file(b.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("two\n", cx);
    pass(2, Duration::from_secs(4), &app, cx);
    let (hidden, shown) = (asked(&a), asked(&b));
    pass(4, Duration::from_secs(4), &app, cx);
    assert_eq!(asked(&a), hidden, "the tab behind is not asked about");
    assert!(asked(&b) >= shown + 3, "the one on screen is: {shown}, then {}", asked(&b));
    app.select_tab("a.txt", cx);
    pass(2, Duration::from_secs(4), &app, cx);
    assert!(asked(&a) > hidden, "shown again, it is asked about again");
}

// Breaks: Git Blame of the whole file runs again and again while the user types; or the last edit is never asked about.
#[gpui_kit::test]
fn blame_waits_until_the_typing_rests(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, "one\n").unwrap();
    let app = opened_with(ASKED, &folder, cx);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\n", cx);
    let editor = app.text_view(cx, |view, _| view.editor_state()).flatten().expect("an editor");
    cx.update_window(app.window.into(), |_, window, cx| {
        let action = cx.build_action("editor_text::ToggleBlame", None).unwrap();
        editor.focus_handle(cx).dispatch_action(action.as_ref(), window, cx);
    })
    .unwrap();
    let asked = || BLAMED.lock().unwrap().iter().filter(|(of, _)| *of == path).map(|(_, text)| text.clone()).collect::<Vec<_>>();
    app.wait_until("the first blame", cx, |_, _| asked() == ["one\n"]);
    for _ in 0..8 {
        app.type_key("x", Some("x"), cx);
        pass(1, Duration::from_millis(300), &app, cx);
    }
    assert_eq!(asked(), ["one\n"], "not while the user types");
    pass(5, Duration::from_millis(400), &app, cx);
    assert_eq!(asked(), ["one\n", "xxxxxxxxone\n"], "once, when the typing rests");
}

// Breaks: the button of a change that cannot be taken back does not say why.
#[cfg(unix)]
#[gpui_kit::test]
fn rollback_in_a_read_only_file_says_why_it_is_off(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, "changed\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    let app = opened_with(ASKED, &folder, cx);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("changed\n", cx);
    open_first_change(&app, theme::LINK, cx);
    app.rest_on("change-diff-rollback", cx);
    let painted = app.painted(cx);
    assert!(painted.iter().any(|text| text == "Rollback: no permission to write"), "{painted:?}");
}

// Breaks (bug): the change popup stays over the text when a window key has taken the user elsewhere.
#[gpui_kit::test]
fn a_window_key_closes_the_change_popup(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let git = |args: &[&str]| git_in(&folder, args);
    git(&["init", "-q"]);
    let path = folder.join("a.txt");
    std::fs::write(&path, "old\n").unwrap();
    git(&["add", "a.txt"]);
    git(&["commit", "-qm", "Initial"]);
    std::fs::write(&path, "new\n").unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("new\n", cx);
    open_first_change(&app, theme::LINK, cx);

    app.keys(if cfg!(target_os = "macos") { "cmd-o" } else { "ctrl-o" }, cx);
    app.frame(cx);
    assert!(!app.shows("change-diff", cx));
    assert!(cx.did_prompt_for_paths(), "and the key acts");
}

/// Waits for a mark of this colour and clicks it.
fn open_first_change(app: &Fixture, colour: u32, cx: &mut TestAppContext) {
    let colour = gpui_kit::Rgba::from(gpui_kit::Hsla::from(rgb(colour)));
    let mark = |cx: &mut TestAppContext| app.fills(|fill| fill == colour, cx).into_iter().find(|rect| rect.2 == 3.);
    app.wait_until("the mark", cx, |app, cx| {
        pass(1, Duration::from_millis(200), app, cx);
        mark(cx).is_some()
    });
    let (x, y, width, height) = mark(cx).unwrap();
    let at = point(px(x + width / 2.), px(y + height / 2.));
    let mut window = app.window_context(cx);
    window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    app.wait_until("the change", cx, |app, cx| app.shows("change-diff-content", cx));
}

// Breaks (bug, data loss): Rollback in a file that is in no commit empties it; or a file committed empty has no
// Rollback.
#[gpui_kit::test]
fn an_added_file_has_marks_and_no_rollback(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let [added, empty] = ["added.txt", "empty.txt"].map(|name| folder.join(name));
    std::fs::write(&empty, "").unwrap();
    git_in(&folder, &["init", "-q"]);
    git_in(&folder, &["add", "."]);
    git_in(&folder, &["commit", "-qm", "First"]);
    std::fs::write(&empty, "filled\n").unwrap();
    std::fs::write(&added, "mine\n").unwrap();
    git_in(&folder, &["add", "added.txt"]);
    let app = opened(cx, &folder);

    app.open_file(added.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("mine\n", cx);
    open_first_change(&app, theme::GIT_ADDED, cx);
    app.rest_on("change-diff-rollback", cx);
    let painted = app.painted(cx);
    assert!(painted.iter().any(|text| text == "Rollback: the file is not in the last commit"), "{painted:?}");
    app.click("change-diff-rollback", cx);
    pass(3, Duration::from_secs(1), &app, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("mine\n"));
    assert_eq!(std::fs::read_to_string(&added).unwrap(), "mine\n");
    app.type_key("escape", None, cx);

    app.open_file(empty.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("filled\n", cx);
    open_first_change(&app, theme::GIT_ADDED, cx);
    app.click("change-diff-rollback", cx);
    app.wait_for_editor_text("", cx);
}

// Breaks: a long name in the blame column is cut with no sign of it and can be read nowhere.
#[gpui_kit::test]
fn a_cut_name_in_the_blame_column_is_whole_in_its_tooltip(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, "one\n").unwrap();
    git_in(&folder, &["init", "-q"]);
    git_in(&folder, &["add", "a.txt"]);
    let author = "Maximiliana Featherstonehaugh-Cholmondeley";
    let by = format!("--author={author} <a@example.invalid>");
    git_in(&folder, &["commit", "-qm", "First", &by, "--date=2025-01-02T12:00:00Z"]);
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\n", cx);
    let editor = app.text_view(cx, |view, _| view.editor_state()).flatten().expect("an editor");
    cx.update_window(app.window.into(), |_, window, cx| {
        let action = cx.build_action("editor_text::ToggleBlame", None).unwrap();
        editor.focus_handle(cx).dispatch_action(action.as_ref(), window, cx);
    })
    .unwrap();
    app.wait_until("the author", cx, |app, cx| app.shows(("blame-name", 0usize), cx));
    let whole = format!("02.01.2025  {author}");
    assert!(!app.painted(cx).contains(&whole));
    app.rest_on(("blame-name", 0usize), cx);
    assert!(app.painted(cx).contains(&whole), "{:?}", app.painted(cx));
}

// Breaks (bug): after one slow answer the marks stay away until the next commit; or the blame column calls it "no history".
#[gpui_kit::test]
fn an_answer_that_did_not_come_is_asked_for_again_and_said(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("slow.txt");
    std::fs::write(&path, "changed\n").unwrap();
    let app = opened_with(ASKED, &folder, cx);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("changed\n", cx);
    let modified = gpui_kit::Rgba::from(gpui_kit::Hsla::from(rgb(theme::LINK)));
    app.wait_until("the mark", cx, |app, cx| {
        pass(1, Duration::from_secs(4), app, cx);
        app.fills(|fill| fill == modified, cx).iter().any(|rect| rect.2 == 3.)
    });
    let editor = app.text_view(cx, |view, _| view.editor_state()).flatten().expect("an editor");
    cx.update_window(app.window.into(), |_, window, cx| {
        let action = cx.build_action("editor_text::ToggleBlame", None).unwrap();
        editor.focus_handle(cx).dispatch_action(action.as_ref(), window, cx);
    })
    .unwrap();
    app.wait_until("the words", cx, |app, cx| app.painted(cx).iter().any(|text| text == "too long"));
}
