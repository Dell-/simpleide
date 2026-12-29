//! The highlighter point, the colours of the classes and the sample's highlighter.

use std::cell::{Cell, RefCell};

use contract::{Component, Contributes, Point};
use editor_component::test_support::highlight_runs;
use editor_points::{FileTypes, Highlighter, LineHighlight, LineState, Span, class};
use gpui_kit::{FontWeight, Hsla};

use super::large::{BLOCK, folder_with, large_setup, size_limit};
use super::*;

const WITH_SAMPLE: &[Component] =
    &[file_tree_component::COMPONENT, editor_component::COMPONENT, sample_component::COMPONENT];

thread_local! {
    static MADE: Cell<usize> = const { Cell::new(0) };
    static ASKED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// A highlighter of `ini` files that records what it is asked and colours nothing.
struct Recording;

impl LineHighlight for Recording {
    fn initial(&self) -> LineState {
        LineState(0)
    }

    fn line(&self, text: &str, state: LineState, _: &mut Vec<Span>) -> LineState {
        ASKED.with_borrow_mut(|asked| asked.push(text.to_string()));
        state
    }
}

const RECORDER: Component = Component {
    id: "recorder",
    name: "Recorder",
    contributes: &[Contributes { point: Highlighter::ID, what: "Test highlighter" }],
    start: |start| {
        start.contribute::<Highlighter>(Highlighter {
            name: "recorder",
            files: FileTypes { names: &[], extensions: &["ini"] },
            make: || {
                MADE.set(MADE.get() + 1);
                Box::new(Recording)
            },
        });
    },
    ..editor_component::COMPONENT
};

/// A highlighter of `ini` files that also gives spans no line can have.
struct Careless;

impl LineHighlight for Careless {
    fn initial(&self) -> LineState {
        LineState(0)
    }

    fn line(&self, text: &str, state: LineState, spans: &mut Vec<Span>) -> LineState {
        if !text.is_empty() {
            let given = [
                (0..1, class::STRING), // half of the two-byte letter
                (2..3, class::KEYWORD),
                (2..4, class::TYPE), // over the one before
                (4..5, class::NUMBER),
                (0..2, class::COMMENT), // behind the ones before
                (5..99, class::REGEXP), // past the line
            ];
            spans.extend(given.map(|(range, class)| Span { range, class }));
        }
        state
    }
}

const CARELESS: Component = Component {
    id: "careless",
    name: "Careless",
    start: |start| {
        start.contribute::<Highlighter>(Highlighter {
            name: "careless",
            files: FileTypes { names: &[], extensions: &["ini"] },
            make: || Box::new(Careless),
        });
    },
    ..RECORDER
};

const WITH_CARELESS: &[Component] = &[file_tree_component::COMPONENT, editor_component::COMPONENT, CARELESS];
const WITH_RECORDER: &[Component] = &[file_tree_component::COMPONENT, editor_component::COMPONENT, RECORDER];

fn color(rgb: u32) -> Hsla {
    gpui_kit::rgb(rgb).into()
}

// Breaks (bug): a class renamed or lost, a point a contributor cannot find.
#[test]
fn the_point_has_its_id_and_its_sixteen_classes() {
    assert_eq!((Highlighter::ID.host, Highlighter::ID.name), ("editor", "highlighter"));
    let names = [
        class::KEYWORD,
        class::KEYWORD_CONTROL,
        class::TYPE,
        class::FUNCTION,
        class::STRING,
        class::STRING_ESCAPE,
        class::NUMBER,
        class::CONSTANT,
        class::COMMENT,
        class::PROPERTY,
        class::TAG,
        class::HEADING,
        class::LIST,
        class::INSERTED,
        class::DELETED,
        class::REGEXP,
    ];
    assert_eq!(
        names.join(" "),
        "keyword keyword.control type function string string.escape number constant comment property tag heading list \
         inserted deleted regexp"
    );
}

// Breaks (bug): a swapped colour, bold elsewhere than on a heading, an unknown class coloured.
#[test]
fn each_class_has_its_colour_and_only_a_heading_is_bold() {
    for (name, rgb) in [
        ("keyword", 0xc59172),
        ("keyword.control", 0xc59172),
        ("type", 0xb4b9d9),
        ("function", 0x6ba6ef),
        ("string", 0x79a978),
        ("string.escape", 0xcd9d72),
        ("number", 0x56a9b6),
        ("constant", 0xbd80b8),
        ("comment", 0x8c8f96),
        ("property", 0xc59172),
        ("tag", 0xc59172),
        ("heading", 0x6ba6ef),
        ("list", 0x6ba6ef),
        ("inserted", 0x79a978),
        ("deleted", 0xd98282),
        ("regexp", 0xd98282),
    ] {
        let style = theme::syntax_style(name);
        assert_eq!(style.color, Some(color(rgb)), "{name}");
        assert_eq!(style.font_weight, (name == "heading").then_some(FontWeight::BOLD), "{name}");
    }
    assert_eq!(theme::syntax_style("strong"), Default::default());
}

/// The coloured pieces of the runs of `range`, after checking that the runs cover it without a gap.
fn coloured(text: &str, range: std::ops::Range<usize>) -> Vec<(&str, Hsla)> {
    let runs = highlight_runs("a.rs", text, range.clone());
    let mut at = range.start;
    for (run, _) in &runs {
        assert_eq!(run.start, at, "{runs:?}");
        at = run.end;
    }
    assert_eq!(at, range.end, "{runs:?}");
    runs.into_iter().filter_map(|(run, color)| Some((&text[run], color?))).collect()
}

// Breaks (bug): colours shifted by the bytes of the lines above, a `\r` coloured, a long line that shifts what follows.
#[test]
fn the_runs_of_a_group_of_lines_are_in_the_bytes_of_the_whole_text() {
    let (keyword, number) = (color(0xc59172), color(0x56a9b6));
    let text = "let a = 1;\r\nlet b = 2;\r\nlet c = 3;\r\n";
    assert_eq!(
        coloured(text, 1..30),
        [("et", keyword), ("1", number), ("let", keyword), ("2", number), ("let", keyword)]
    );
    let long = format!("let x = {};\r\nlet y = 4;\r\n", "1".repeat(10_000));
    assert_eq!(coloured(&long, 0..long.len()), [("let", keyword), ("4", number)]);
}

const INI: &str = "alpha beta\n[section]\nkey = 1\n";

// Breaks (bug): a contribution asked by one of the views only, one that takes over other file types too, one still
// asked when its component is off.
#[gpui_kit::test]
fn the_samples_highlighter_colours_its_type_in_the_text_tab_and_the_large_view(cx: &mut TestAppContext) {
    let many = INI.repeat(40);
    let toml = "[section]\n";
    let (_guard, folder) =
        folder_with(&[("a.ini", INI.as_bytes()), ("big.ini", many.as_bytes()), ("b.toml", toml.as_bytes())]);
    let app = open_list(cx, WITH_SAMPLE, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    large_setup(cx, size_limit(INI.len() as u64 + 1), BLOCK);
    let first_words = [("alpha", "[section]", "key")];
    let keyword = color(0xc59172);
    let sample: Vec<Vec<(String, Hsla)>> =
        first_words.iter().flat_map(|(a, b, c)| [a, b, c]).map(|word| vec![(word.to_string(), keyword)]).collect();

    app.open_kept(&folder.join("a.ini"), cx);
    app.wait_for_editor_text(INI, cx);
    assert_eq!(app.text_view(cx, |view, cx| view.line_colors(3, cx)).unwrap(), sample);

    app.open_kept(&folder.join("big.ini"), cx);
    let rows = app.wait_for_rows(cx);
    assert_eq!(rows[..3].iter().map(|row| row.colors.clone()).collect::<Vec<_>>(), sample);

    app.open_kept(&folder.join("b.toml"), cx);
    app.wait_for_editor_text(toml, cx);
    assert_eq!(
        app.text_view(cx, |view, cx| view.line_colors(1, cx)).unwrap(),
        [vec![("[section]".to_string(), color(0xc59172))]]
    );
}

// Breaks (bug): a span inside a character ends the program from the large view, with the unsaved text of every tab;
// overlapping spans draw a text twice.
#[gpui_kit::test]
fn spans_no_line_can_have_are_left_out(cx: &mut TestAppContext) {
    let text = "éa bc\n";
    let many = text.repeat(40);
    let (_guard, folder) = folder_with(&[("a.ini", text.as_bytes()), ("big.ini", many.as_bytes())]);
    let app = open_list(cx, WITH_CARELESS, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    large_setup(cx, size_limit(text.len() as u64 + 1), BLOCK);
    let expected = vec![("a".to_string(), color(0xc59172)), ("b".to_string(), color(0x56a9b6))];

    app.open_kept(&folder.join("big.ini"), cx);
    let rows = app.wait_for_rows(cx);
    assert_eq!(rows[0].text, "éa bc");
    assert_eq!(rows[0].colors, expected);

    app.open_kept(&folder.join("a.ini"), cx);
    app.wait_for_editor_text(text, cx);
    assert_eq!(app.text_view(cx, |view, cx| view.line_colors(1, cx)).unwrap(), [expected]);
}

// Breaks (bug): a component switched off still colours.
#[gpui_kit::test]
fn with_the_sample_off_its_type_keeps_the_built_in_colours(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("a.ini", INI.as_bytes())]);
    let app = open_chosen(cx, WITH_SAMPLE, &Choices::off(&["sample"]), Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    app.open_kept(&folder.join("a.ini"), cx);
    app.wait_for_editor_text(INI, cx);
    let lines = app.text_view(cx, |view, cx| view.line_colors(3, cx)).unwrap();
    assert!(lines[0].is_empty(), "{lines:?}");
    assert_eq!(lines[1], [("[section]".to_string(), color(0xc59172))]);
}

// Breaks (bug): Compare keeps the built-in language for a type a component highlights.
#[gpui_kit::test]
fn compare_asks_the_contributed_highlighter(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("a.ini", b"ours\n")]);
    let path = folder.join("a.ini");
    let app = open_list(cx, WITH_RECORDER, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    app.open_kept(&path, cx);
    app.wait_for_editor_text("ours\n", cx);
    app.type_key("x", Some("x"), cx);
    std::fs::write(&path, "theirs, and longer\n").unwrap();
    app.save_and_wait_for_toast(cx);
    app.press_compare(cx);
    app.wait_until("the compare view", cx, |app, cx| app.compared(cx).is_some());
    app.wait_until("the disk's lines to be coloured", cx, |_, _| {
        ASKED.with_borrow(|asked| asked.iter().any(|line| line == "theirs, and longer"))
    });
}

// Breaks (bug): a highlighter made while the Editor, its host, is off.
#[gpui_kit::test]
fn with_the_editor_off_no_highlighter_is_made(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("a.ini", INI.as_bytes())]);
    let app = open_chosen(cx, WITH_RECORDER, &Choices::off(&["editor"]), Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    app.open_file(folder.join("a.ini").to_str().unwrap(), Opening::Keep, cx);
    app.frame(cx);
    assert_eq!(MADE.get(), 0);
}

// Breaks (bug): a reload that replaces the whole text, so that the lines above the change are coloured again.
#[gpui_kit::test]
fn a_tail_appended_on_disk_asks_no_line_above_the_change(cx: &mut TestAppContext) {
    let text: String = (1..=500).map(|line| format!("key{line:04} = 1\n")).collect();
    let (_guard, folder) = folder_with(&[("a.ini", text.as_bytes())]);
    let path = folder.join("a.ini");
    let app = open_list(cx, WITH_RECORDER, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    app.reveal(&path, (500, 1), Opening::Keep, cx);
    app.wait_for_editor_text(&text, cx);
    app.wait_for_cursor((499, 0), cx);
    app.frame(cx);
    ASKED.take();

    let appended = format!("{text}tail = 1\n");
    std::fs::write(&path, &appended).unwrap();
    app.wait_for_editor_text(&appended, cx);
    app.frame(cx);
    let asked = ASKED.take();
    assert!(asked.iter().any(|line| line == "tail = 1"), "{asked:?}");
    // The checkpoint above the change is at the start of line 449 (64 * 7, counted from 0).
    assert!(asked.iter().all(|line| line.is_empty() || line == "tail = 1" || line.as_str() >= "key0449"), "{asked:?}");
}
