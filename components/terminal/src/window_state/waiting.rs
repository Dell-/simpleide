//! What the window's tabs and notices say of the kept terminals that wait.

use std::cell::Cell;
use std::rc::Rc;

use contract::Process;
use gpui_kit::App;
use workbench::record;

use super::TerminalWindow;
use crate::handover;
use crate::quiet::ATTACH_AGAIN;

impl TerminalWindow {
    pub(crate) fn writer_gone(&self) -> Rc<Cell<bool>> {
        self.writer_gone.clone()
    }

    /// The old window's host, while a tab says that its shell is there or waits for a take that has no answer.
    pub(crate) fn waited_for(&self, cx: &App) -> Option<u32> {
        let other = self.other_window()?;
        let unanswered = self.listed().is_none();
        let waits = self.tabs_and_openers().iter().any(|(tab, _)| {
            let tab = tab.read(cx);
            tab.in_old_window().is_some() || (unanswered && tab.waits_for().is_some())
        });
        waits.then(|| other.host().pid)
    }

    /// The tabs that wait for kept shells count those that are back, and one notice speaks for every tab that says
    /// its shell is not.
    pub(crate) fn tell_not_back(self: &Rc<Self>, cx: &mut App) {
        self.tell_back(cx);
        let Some(notices) = self.notices.get() else { return };
        let labels: Vec<String> =
            self.rows.borrow().iter().filter_map(|row| row.tab.read(cx).not_back()).collect();
        let waiting = self.tabs_in_old_window(cx);
        self.look_while(!waiting.is_empty(), cx);
        let elsewhere: Vec<String> = waiting.iter().map(|(tab, ..)| tab.read(cx).title()).collect();
        let window = Rc::downgrade(self);
        let take = move |cx: &mut App| {
            if let Some(window) = window.upgrade() {
                handover::take_again(&window, cx);
            }
        };
        let said = if self.writer_gone.get() {
            workbench::Notice::terminals_not_taken
        } else {
            workbench::Notice::terminals_in_old_window
        };
        self.in_old_window.tell(&elsewhere, said, take, notices, cx);
        let window = Rc::downgrade(self);
        let try_again = move |cx: &mut App| {
            let Some(window) = window.upgrade() else { return };
            for (tab, _) in window.tabs_and_openers() {
                tab.update(cx, |tab, cx| tab.try_again(cx));
            }
            window.tell_not_back(cx);
        };
        self.not_back.tell(&labels, workbench::Notice::terminals_not_back, try_again, notices, cx);
    }

    /// The old window's host exits with its last shell and tells nobody, and the old window may die, which changes
    /// what a waiting tab says: both processes are looked at while a tab waits.
    fn look_while(self: &Rc<Self>, waits: bool, cx: &mut App) {
        let Some(other) = self.other_window().filter(|_| waits) else {
            self.look.take();
            return;
        };
        let (window, host) = (Rc::downgrade(self), other.host());
        let mut writer = (!self.writer_gone.get()).then(|| other.writer());
        self.look.borrow_mut().get_or_insert_with(|| {
            cx.spawn(async move |cx| {
                let executor = cx.background_executor().clone();
                loop {
                    executor.timer(ATTACH_AGAIN).await;
                    // Off the UI thread: reading of a process may hang.
                    let looked = executor.spawn(async move {
                        let lives = |process: Process| record::same_process(process.pid, process.start);
                        (lives(host), writer.is_some_and(|writer| !lives(writer)))
                    });
                    let (host_lives, writer_ended) = looked.await;
                    if !host_lives {
                        break;
                    }
                    if writer_ended {
                        writer = None;
                        cx.update(|cx| {
                            if let Some(window) = window.upgrade() {
                                window.writer_ended(cx);
                            }
                        });
                    }
                }
                cx.update(|cx| {
                    if let Some(window) = window.upgrade() {
                        window.old_window_ended(cx);
                    }
                });
            })
        });
    }

    fn writer_ended(self: &Rc<Self>, cx: &mut App) {
        self.writer_gone.set(true);
        for (tab, ..) in self.tabs_in_old_window(cx) {
            tab.update(cx, |_, cx| cx.notify());
        }
        self.tell_not_back(cx);
    }

    fn old_window_ended(self: &Rc<Self>, cx: &mut App) {
        self.host.host_gone();
        for (tab, ..) in self.tabs_in_old_window(cx) {
            tab.update(cx, |tab, cx| tab.old_window_ended(cx));
        }
        self.tell_not_back(cx);
    }

    fn tell_back(&self, cx: &mut App) {
        let tabs = self.tabs_and_openers();
        let back = tabs.iter().filter(|(tab, _)| tab.read(cx).is_back()).count();
        let waiting = tabs.iter().filter(|(tab, _)| tab.read(cx).waits_for().is_some()).count();
        for (tab, _) in tabs {
            tab.update(cx, |tab, cx| tab.tell_back(back, back + waiting, cx));
        }
    }
}
