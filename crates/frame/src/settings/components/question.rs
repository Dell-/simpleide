//! The questions of the page: before a part that others need goes off, and before a restart that ends or loses
//! something.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use contract::RestartFacts;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, v_flex};
use gpui_kit::*;
use workbench::close_text::{self, RestartLine};

use super::super::question::{self, Second, Words};
use super::{Page, also_starts, listed};
use crate::registry::Launch;
use crate::window::own_restart::OwnRestart;
use crate::work_area::{ClosingRow, icon_row, words_of};

const RESTART_TITLE: &str = "Restart now?";
const RESTART_NOW: &str = "Restart Now";
const SECOND_ID: &str = "components-restart-without-saving";

#[derive(Clone)]
pub(super) struct SwitchOff {
    title: String,
    text: String,
    accept: String,
}

pub(super) struct RestartAsk {
    facts: RestartFacts,
    /// Once a file was shown, the question keeps the buttons of unsaved files.
    had_unsaved: bool,
}

impl RestartAsk {
    fn new(facts: RestartFacts) -> Self {
        Self { had_unsaved: !facts.unsaved.is_empty(), facts }
    }

    fn follow(&mut self, facts: RestartFacts) {
        self.had_unsaved |= !facts.unsaved.is_empty();
        self.facts = facts;
    }

    fn accept(&self) -> &'static str {
        if self.had_unsaved { close_text::SAVE_AND_RESTART } else { RESTART_NOW }
    }

    fn second(&self) -> Option<&'static str> {
        self.had_unsaved.then_some(close_text::RESTART_WITHOUT_SAVING)
    }

    fn unsaved_line(&self) -> Option<RestartLine> {
        let names: Vec<_> = self.facts.unsaved.iter().map(|file| file.name.clone()).collect();
        self.had_unsaved.then(|| match names.is_empty() {
            true => RestartLine { text: close_text::NO_UNSAVED.into(), mono: None },
            false => close_text::unsaved_line(&names),
        })
    }

    fn rows(&self) -> close_text::RestartRows {
        let facts = &self.facts;
        let folder = facts.folder.as_deref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy());
        let rows = facts.rows.iter().map(|row| ClosingRow { label: row.label.clone(), running: row.running.clone() });
        let terminals = words_of(rows.collect());
        close_text::restart_block(folder.as_deref(), &terminals, facts.kept, &facts.because, facts.off.as_deref())
    }
}

#[derive(Clone)]
#[cfg_attr(not(feature = "test-support"), expect(dead_code, reason = "the tests read what is asked"))]
pub(super) enum Asked {
    SwitchOff(SwitchOff),
    Restart(Rc<RefCell<RestartAsk>>),
}

#[cfg(feature = "test-support")]
impl Asked {
    fn accept(&self) -> String {
        match self {
            Self::SwitchOff(asked) => asked.accept.clone(),
            Self::Restart(ask) => ask.borrow().accept().to_owned(),
        }
    }

    fn second(&self) -> Option<String> {
        match self {
            Self::SwitchOff(_) => None,
            Self::Restart(ask) => ask.borrow().second().map(str::to_owned),
        }
    }
}

fn body(ask: &RestartAsk, newer: Option<String>, window: &Window) -> Div {
    let line = |line: &RestartLine| theme::mono_line(line.text.clone(), line.mono.clone(), window);
    let muted = || div().text_color(rgb(theme::FG_MUTED));
    let unsaved = ask.unsaved_line().map(|unsaved| {
        let (icon, tint) = match ask.facts.unsaved.is_empty() {
            true => (Icon::new(IconName::CircleCheck), theme::FG_MUTED),
            false => (Icon::new(Lucide::Save), theme::WARNING),
        };
        icon_row(icon, tint, line(&unsaved))
    });
    let rows = ask.rows();
    let lines = v_flex().children(rows.lines.iter().map(line));
    let rows = match rows.warning {
        true => icon_row(IconName::TriangleAlert, theme::WARNING, lines).into_any_element(),
        false => muted().child(lines).into_any_element(),
    };
    v_flex()
        .gap(px(6.))
        .text_size(px(13.))
        .line_height(px(19.))
        .children(unsaved)
        .child(rows)
        .children(newer.map(|newer| muted().child(newer)))
}

fn words(ask: &Rc<RefCell<RestartAsk>>, own_restart: &Entity<OwnRestart>, window: &Window, cx: &App) -> Words {
    let held = ask.borrow();
    let newer = own_restart.read(cx).newer().map(also_starts);
    let refused = held.had_unsaved && held.facts.unsaved.iter().any(|file| !file.can_save);
    let second = held.second().map(|label| {
        let (ask, own_restart) = (ask.clone(), own_restart.clone());
        let run = Rc::new(move |window: &mut Window, cx: &mut App| {
            let shown = ask.borrow().facts.clone();
            own_restart.update(cx, |own, cx| own.restart(Some(shown), false, window, cx));
        });
        Second { id: SECOND_ID, label: label.to_owned(), run }
    });
    Words {
        title: RESTART_TITLE.into(),
        body: body(&held, newer, window),
        accept: held.accept().into(),
        refused: refused.then_some(close_text::CANNOT_SAVE),
        second,
    }
}

impl Page {
    /// What switching `id` off has to ask first; `None` when nothing goes off with it.
    fn to_ask(&self, id: &str, cx: &App) -> Option<SwitchOff> {
        let gone = cx.global::<Launch>().goes_off_with(&self.saved.read(cx).asked(), id);
        if gone.is_empty() {
            return None;
        }
        let names: Vec<_> =
            self.rows.iter().filter(|row| gone.iter().any(|part| part.id == row.id)).map(|row| row.name).collect();
        let name = self.name_of(id);
        let (needs, goes, all, accept) = match names.len() {
            1 => ("needs", "goes", "Both go", "Switch Off Both".to_owned()),
            others => ("need", "go", "All go", format!("Switch Off All {}", others + 1)),
        };
        let others = listed(&names);
        Some(SwitchOff {
            title: format!("Switch off {name}?"),
            text: format!("{others} {needs} {name} and {goes} off with it. {all} off after a restart."),
            accept,
        })
    }

    /// Asks when other parts go off with `id`, and then saves only its own choice. False: there is nothing to ask.
    pub(super) fn ask_switch_off(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(asked) = self.to_ask(id, cx) else { return false };
        let words = {
            let asked = asked.clone();
            move |_: &mut Window, _: &mut App| {
                let text = div().text_size(px(13.)).line_height(px(19.)).child(asked.text.clone());
                let (title, accept) = (asked.title.clone(), asked.accept.clone());
                Some(Words { title, body: text, accept, refused: None, second: None })
            }
        };
        let saved = self.saved.clone();
        let yes = move |_: &mut Window, cx: &mut App| saved.update(cx, |saved, cx| saved.set(id, false, cx));
        let ids = ["components-switch-off-yes", "components-switch-off-cancel"];
        let (held, _) = question::open(ids, words, yes, window, cx);
        self.question = Some((held, Asked::SwitchOff(asked)));
        cx.notify();
        true
    }

    /// The question before a restart that would end or lose something; it follows the facts while it is open.
    pub(super) fn ask_restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own_restart = self.own_restart.clone();
        let Some(facts) = own_restart.read(cx).would_end().cloned() else { return };
        own_restart.update(cx, |own, cx| own.look_for_newer(cx));
        let ask = Rc::new(RefCell::new(RestartAsk::new(facts)));
        let drawn = {
            let (ask, own_restart) = (ask.clone(), own_restart.clone());
            move |window: &mut Window, cx: &mut App| Some(words(&ask, &own_restart, window, cx))
        };
        let yes = {
            let ask = ask.clone();
            move |window: &mut Window, cx: &mut App| {
                let (shown, save) = (ask.borrow().facts.clone(), ask.borrow().had_unsaved);
                own_restart.update(cx, |own, cx| own.restart(Some(shown), save, window, cx));
            }
        };
        let ids = ["components-restart-yes", "components-restart-cancel"];
        let (held, _) = question::open(ids, drawn, yes, window, cx);
        self.question = Some((held.clone(), Asked::Restart(ask.clone())));
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if held.upgrade().is_none() {
                    break;
                }
                let look = this.update_in(cx, |page, window, cx| page.own_restart.read(cx).look(window, cx));
                let Ok(look) = look else { break };
                let Some(facts) = look.await else { break };
                ask.borrow_mut().follow(facts);
                if cx.update(|window, _| window.refresh()).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn open_question(&self) -> Option<(Entity<question::Question>, &Asked)> {
        let (held, asked) = self.question.as_ref()?;
        Some((held.upgrade()?, asked))
    }

    /// The lines of `test_support::switch_question`.
    #[cfg(feature = "test-support")]
    pub(super) fn question_lines(&self, cx: &App) -> Option<Vec<String>> {
        let (_, asked) = self.open_question()?;
        let mut lines = match asked {
            Asked::SwitchOff(asked) => vec![asked.title.clone(), asked.text.clone()],
            Asked::Restart(ask) => {
                let ask = ask.borrow();
                let rows = ask.unsaved_line().into_iter().chain(ask.rows().lines).map(|line| line.text);
                let newer = self.own_restart.read(cx).newer().map(also_starts);
                [RESTART_TITLE.to_owned()].into_iter().chain(rows).chain(newer).collect()
            }
        };
        lines.push(asked.accept());
        lines.extend(asked.second());
        lines.push(question::CANCEL.to_owned());
        Some(lines)
    }

    #[cfg(feature = "test-support")]
    pub(super) fn question_focus(&self, window: &Window, cx: &App) -> Option<String> {
        let (question, asked) = self.open_question()?;
        question.read(cx).focus_name(asked.accept(), asked.second(), window)
    }
}
