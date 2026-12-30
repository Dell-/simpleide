//! The toast that asks about programs left running: what is drawn, where, and how it is answered.

use ::frame::test_support::Answerer;
use gpui_kit::SharedString;
use workbench::{Answer, FolderRows, LeftRow, Question, Returns};

use super::projects_list_support::*;
use super::*;

type Answers = Rc<RefCell<Vec<Answer>>>;

fn row(label: &str, detail: Option<&str>, note: Option<&str>) -> LeftRow {
    LeftRow { label: label.into(), detail: detail.map(Into::into), note: note.map(Into::into) }
}

fn question(part: &str, rows: usize, bring_back: bool) -> Question {
    let rows = (1..=rows).map(|n| row(&format!("bash {n}"), (n == 1).then_some("claude"), None));
    Question {
        part: part.into(),
        kept_running: Some("2 terminals kept running".into()),
        folders: vec![FolderRows { folder: Some("~/x".into()), rows: rows.collect() }],
        returns: if bring_back { Returns::All { opens: Vec::new() } } else { Returns::NoneOfThem },
        failed: None,
    }
}

fn ask(app: &Fixture, question: Question, cx: &mut TestAppContext) -> Answers {
    let answers = Answers::default();
    let heard = answers.clone();
    let answer: Answerer = Rc::new(move |answer, _| heard.borrow_mut().push(answer));
    cx.update(|cx| app.app.update(cx, |app, cx| app.ask_about_left(question, answer, cx)));
    app.frame(cx);
    answers
}

fn id(part: &str, what: &str) -> SharedString {
    format!("question-{part}{what}").into()
}

// Breaks (bug): a question closed by an x, or dropped as the oldest toast, leaves programs that nobody asks about.
#[gpui_kit::test]
fn the_question_has_two_buttons_and_no_close_and_errors_do_not_drop_it(cx: &mut TestAppContext) {
    let app = open(cx, None);
    let answers = ask(&app, question("Terminal", 2, true), cx);
    for n in 0..4 {
        let notice = plain(&format!("error {n}"));
        let ports = app.ports(cx);
        cx.update(|cx| ports.notices.post(notice, cx));
        app.frame(cx);
    }
    assert_eq!(app.notices(cx).len(), 3, "the setup: the cap dropped one");
    assert!(app.shows(id("Terminal", ""), cx));
    assert!(!app.shows(id("Terminal", "-close"), cx));
    let (back, end) = (id("Terminal", "-bring-back"), id("Terminal", "-end"));
    assert!(app.bounds_of(back.clone(), cx).right() < app.bounds_of(end.clone(), cx).left());
    for button in [back.clone(), end.clone()] {
        let bounds = app.bounds_of(button, cx);
        assert!(bounds.size.height == px(28.) && bounds.size.width >= px(72.), "{bounds:?}");
    }
    app.click(end, cx);
    app.click(back, cx);
    assert_eq!(*answers.borrow(), [Answer::EndThem, Answer::BringBack]);
}

// Breaks (bug): the stack covers the Components button, or a question alone draws no stack.
#[gpui_kit::test]
fn with_the_kind_strip_the_toast_ends_above_it(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    ask(&app, question("Terminal", 2, true), cx);
    let bounds = app.bounds_of(id("Terminal", ""), cx);
    assert_eq!((bounds.bottom(), bounds.right(), bounds.size.width), (px(800. - 46.), px(1280. - 16.), px(420.)));
}

// Breaks (bug): the toasts in the order asked, or laid over each other.
#[gpui_kit::test]
fn two_questions_stand_in_name_order(cx: &mut TestAppContext) {
    let app = open(cx, None);
    ask(&app, question("Terminal", 1, true), cx);
    ask(&app, question("Editor", 1, true), cx);
    let editor = app.bounds_of(id("Editor", ""), cx);
    assert!(editor.bottom() + px(8.) <= app.bounds_of(id("Terminal", ""), cx).top());
}

#[gpui_kit::test]
fn four_rows_are_drawn_then_how_many_more(cx: &mut TestAppContext) {
    let app = open(cx, None);
    ask(&app, question("Terminal", 6, true), cx);
    let drawn: Vec<bool> = (0..6).map(|n| app.shows(id("Terminal", &format!("-row-{n}")), cx)).collect();
    assert_eq!(drawn, [true, true, true, true, false, false]);
    assert!(app.shows(id("Terminal", "-more"), cx));
}

// Breaks (bug): a button that does nothing where nobody can bring the programs back.
#[gpui_kit::test]
fn without_bring_back_there_is_one_button(cx: &mut TestAppContext) {
    let app = open(cx, None);
    ask(&app, question("Terminal", 2, false), cx);
    assert!(app.shows(id("Terminal", "-end"), cx));
    assert!(!app.shows(id("Terminal", "-bring-back"), cx));
    assert!(!app.shows(id("Terminal", "-more"), cx));
}

// Breaks (bug): the toast takes the focus, so an Enter meant for the window answers it; or the keyboard cannot reach it.
#[gpui_kit::test]
fn the_buttons_are_tab_stops_after_the_window_s_own_and_take_no_focus_by_themselves(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let app = open_1280(cx, read_setup(&guard.path().join("state")));
    assert!(app.button_focused(cx), "the setup: Open Folder… has the focus");
    let answers = ask(&app, question("Terminal", 2, true), cx);
    assert!(app.button_focused(cx));
    for _ in 0..2 {
        app.keys("tab", cx);
        app.frame(cx);
        app.press_enter(cx);
        app.frame(cx);
    }
    assert_eq!(*answers.borrow(), [Answer::BringBack, Answer::EndThem]);
}

// Breaks (bug): a failed answer closes the question, or says nothing.
#[gpui_kit::test]
fn a_failed_answer_is_said_above_the_buttons_which_stay(cx: &mut TestAppContext) {
    let app = open(cx, None);
    ask(&app, question("Terminal", 2, true), cx);
    assert!(!app.shows(id("Terminal", "-failed"), cx));
    cx.update(|cx| {
        app.app.update(cx, |app, cx| app.left_failed("Terminal", Answer::EndThem, "a program ignores the signal", cx))
    });
    app.frame(cx);
    let failed = app.bounds_of(id("Terminal", "-failed"), cx);
    assert!(failed.bottom() <= app.bounds_of(id("Terminal", "-end"), cx).top());
    assert!(app.shows(id("Terminal", "-bring-back"), cx));
}

// Breaks (bug): words of the frame's own beside a part's, as "no program" where nobody knows what runs.
#[gpui_kit::test]
fn a_row_draws_the_program_and_the_note_it_was_given_and_nothing_else(cx: &mut TestAppContext) {
    let app = open(cx, None);
    let mut asked = question("Terminal", 0, true);
    asked.folders[0].rows = vec![
        row("bash 1", Some("sleep"), None),
        row("bash 2", Some("sleep"), Some(", in the background")),
        row("bash 3", None, Some("program not known")),
    ];
    ask(&app, asked, cx);
    let drawn = |n: usize, cx: &mut TestAppContext| {
        ["program", "note"].map(|what| app.shows(id("Terminal", &format!("-row-{n}-{what}")), cx))
    };
    assert_eq!([drawn(0, cx), drawn(1, cx), drawn(2, cx)], [[true, false], [true, true], [false, true]]);
    let program = app.bounds_of(id("Terminal", "-row-1-program"), cx);
    assert_eq!(program.right(), app.bounds_of(id("Terminal", "-row-1-note"), cx).left());
}

// Breaks (bug): the tallest toast runs out of the smallest window, and its first line is never read.
#[gpui_kit::test]
fn at_640_x_400_the_tallest_toast_is_inside_the_window(cx: &mut TestAppContext) {
    let app = open_sized(cx, size(px(640.), px(400.)), None, "/bin/sh", None);
    let mut asked = question("Terminal", 0, true);
    let programs = ["cargo", "npm", "make", "vim"];
    asked.folders = programs
        .map(|p| FolderRows { folder: Some(format!("~/{p}")), rows: vec![row("bash", Some(p), None)] })
        .into();
    asked.returns = Returns::Some;
    ask(&app, asked, cx);
    let reason = "the system does not say whether they ended";
    cx.update(|cx| app.app.update(cx, |app, cx| app.left_failed("Terminal", Answer::EndThem, reason, cx)));
    app.frame(cx);
    assert!(app.shows(id("Terminal", "-more"), cx));
    let bounds = app.bounds_of(id("Terminal", ""), cx);
    assert!(bounds.top() >= px(0.) && bounds.bottom() <= px(400.), "{bounds:?}");
}

fn plain(title: &str) -> contract::Notice {
    contract::Notice {
        title: title.into(),
        detail: String::new(),
        path: None,
        detail_path: None,
        tone: contract::Tone::Error,
        actions: Vec::new(),
    }
}
