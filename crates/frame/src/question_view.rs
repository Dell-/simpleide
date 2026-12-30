//! The toast that asks what to do with programs left running by a window that is gone. No x: it goes when it is
//! answered.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use workbench::{Answer, LeftRow, Question};

pub type Answerer = Rc<dyn Fn(Answer, &mut App)>;

pub(crate) fn question_toast(question: &Question, answerer: &Answerer, window: &Window) -> AnyElement {
    let id = |what: &str| SharedString::from(format!("question-{}{what}", question.part));
    let button = |what: &str, label: &'static str, answer: Answer| {
        let answerer = answerer.clone();
        Button::new(id(what)).label(label).h(px(28.)).min_w(px(72.)).on_click(move |_, _, cx| answerer(answer, cx))
    };
    let mono = theme::mono_font(window);
    let (folders, more) = question.drawn();
    let mut index = 0;
    let folders = folders.into_iter().map(|(folder, rows)| {
        let rows = rows.iter().map(|row| {
            let row_id = id(&format!("-row-{index}"));
            let line = left_line(row, mono.clone(), &row_id).id(row_id).test_support();
            index += 1;
            line
        });
        let folder = folder.unwrap_or("folder not known").to_owned();
        let folder = div().truncate().font(mono.clone()).text_color(rgb(theme::FG_MUTED)).child(folder);
        v_flex().child(folder).children(rows.collect::<Vec<_>>())
    });
    h_flex()
        .id(id(""))
        .test_support()
        // A click on the toast must not reach the panel under it, which would take the focus.
        .occlude()
        .items_start()
        .gap(px(8.))
        .px(px(12.))
        .pt(px(10.))
        .pb(px(12.))
        .rounded(px(4.))
        .bg(rgb(theme::TOAST_BG))
        .border_1()
        .border_color(rgb(theme::ACCENT))
        .text_size(px(12.))
        .child(div().flex_none().mt(px(2.)).child(Icon::new(IconName::Info).size_4().text_color(rgb(theme::ACCENT))))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .child(div().text_size(px(13.)).text_color(rgb(theme::FG)).child(question.title()))
                .children(folders.collect::<Vec<_>>())
                .children(more.map(|more| {
                    div().id(id("-more")).test_support().truncate().text_color(rgb(theme::FG_MUTED)).child(more)
                }))
                .child(div().text_color(rgb(theme::FG_MUTED)).child(question.returns.muted_line()))
                .children(question.failed.clone().map(|failed| {
                    div().id(id("-failed")).test_support().text_color(rgb(theme::FG)).child(failed)
                }))
                .child(
                    h_flex()
                        .justify_end()
                        .gap(px(12.))
                        .when(question.returns.bring_back(), |buttons| {
                            buttons.child(button("-bring-back", "Bring Back", Answer::BringBack).primary())
                        })
                        .child(button("-end", "End Them", Answer::EndThem).secondary()),
                ),
        )
        .into_any_element()
}

fn left_line(row: &LeftRow, mono: Font, id: &str) -> Div {
    let part = |what: &str| SharedString::from(format!("{id}-{what}"));
    let program = row.detail.clone().map(|program| {
        let words = div().min_w_0().truncate().font(mono).text_color(rgb(theme::FG)).child(program);
        words.id(part("program")).test_support()
    });
    let note = row.note.clone().map(|note| {
        let words = div().flex_none().text_color(rgb(theme::FG_MUTED)).child(note);
        words.id(part("note")).test_support()
    });
    let words = h_flex().flex_1().min_w_0().overflow_hidden().children(program).children(note);
    let label = div().min_w(px(56.)).max_w(px(180.)).truncate().text_color(rgb(theme::FG));
    h_flex().pl(px(12.)).gap(px(12.)).child(label.child(row.label.clone())).child(words)
}
