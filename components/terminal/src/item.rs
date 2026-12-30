//! The terminal as a work item: its tab's title, its view and what closing or restarting it does to its shell.

use std::path::Path;
use std::rc::Rc;

use contract::points::BusyProbe;
use contract::{ActionState, ItemEnded, Notice, Ports, PostNotice, TabLead, TabLook, TerminalTarget, WorkItem};
use gpui_kit::assets::IconName;
use gpui_kit::{AnyView, App, AppContext as _, Entity, FocusHandle, Focusable as _, Subscription, Window};
use workbench::label_of;

use crate::handover;
use crate::names::Names;
use crate::service;
use crate::tab::control::KEEP;
use crate::tab::{Asked, Label, TabEvent, TerminalTab};
use crate::window_state::TerminalWindow;

/// The panel action that starts a new shell in the tab.
pub(crate) const RESTART: &str = "restart";

/// The row of the tab's menu that lets agents use the terminal as one of theirs.
const GIVE: &str = "Give to Agent";

pub(crate) struct TerminalItem {
    tab: Entity<TerminalTab>,
    window: Rc<TerminalWindow>,
    /// Its row in the window's list.
    row: u64,
    label: Label,
    _events: Subscription,
}

impl TerminalItem {
    /// The tab stands at once and waits for the shell that was `asked` for.
    pub(crate) fn new(
        title: String,
        window: Rc<TerminalWindow>,
        ports: Ports,
        ended: ItemEnded,
        by: Option<String>,
        asked: Asked,
        cx: &mut App,
    ) -> Self {
        let folder = asked.files.folder.clone();
        let kept = asked.restores.is_some();
        let label = Label::new(Names::new(title.clone()).into());
        let tab = cx.new(|cx| TerminalTab::new(label.clone(), window.silent(), window.writer_gone(), asked, cx));
        let row = window.enlist(&title, &folder, &tab, &ended, by, ports.open_file);
        let _events = watch(&tab, row, &label, &window, ended, ports.notices, cx);
        // The count of the kept terminals has one more.
        if kept {
            window.tell_not_back(cx);
        }
        Self { label, tab, window, row, _events }
    }

    pub(crate) fn tab_entity(&self) -> Entity<TerminalTab> {
        self.tab.clone()
    }
}

impl TerminalItem {
    pub(crate) fn row(&self) -> u64 {
        self.row
    }
}

/// What the tab says about its shell: it is there, it did not start, it ended by itself or it is gone.
fn watch(
    tab: &Entity<TerminalTab>,
    row: u64,
    label: &Label,
    window: &Rc<TerminalWindow>,
    ended: ItemEnded,
    notices: PostNotice,
    cx: &mut App,
) -> Subscription {
    let (window, label) = (window.clone(), label.clone());
    cx.subscribe(tab, move |_, event: &TabEvent, cx| match event {
        TabEvent::Started(view) => {
            window.started(row, view, cx);
            window.tell_not_back(cx);
        }
        TabEvent::Failed(failure) => {
            window.failed_to_start(row, failure, &notices, cx);
            window.tell_not_back(cx);
        }
        TabEvent::GivenUp | TabEvent::TriedAgain => window.tell_not_back(cx),
        TabEvent::TakeAsked => handover::take_again(&window, cx),
        TabEvent::Restart => window.start_again(row, window.folder().as_deref(), cx),
        TabEvent::Named => window.rename(row, &label.borrow().full()),
        TabEvent::Kept => window.kept_by_user(row),
        // An agent may choose when its shell ends: the next keys of the user must not go to another terminal then.
        TabEvent::Ended => {
            if !window.programs_tab(row).is_some_and(|tab| service::has_keys(&tab, cx).unwrap_or(true)) {
                ended.report(cx);
            }
        }
        TabEvent::Left(view) => {
            // Before the session goes: the link may go with it.
            let hosted = view.read(cx).session().hosted();
            if let Some(late) = hosted.and_then(|(_, link)| window.late.heard(link)) {
                late.tell(cx);
            }
            window.let_go(row, view);
        }
        TabEvent::NotComing => {
            // A tab without a session was waiting for its attach on the taken link.
            if let Some(late) = window.adopted().and_then(|link| window.late.heard(&link)) {
                late.tell(cx);
            }
            window.retire(row);
            window.tell_not_back(cx);
        }
    })
}

impl WorkItem for TerminalItem {
    fn title(&self) -> String {
        self.label.borrow().shown().into()
    }

    fn can_rename(&self) -> bool {
        true
    }

    fn rename(&mut self, name: &str) {
        let mut names = self.label.borrow_mut();
        names.given = (!label_of(name).is_empty()).then(|| name.to_string());
        self.window.rename(self.row, &names.full());
    }

    fn tab_act(&self, cx: &App) -> Option<(&'static str, IconName)> {
        let agents = self.window.opened_by(self.row).is_some();
        (!self.tab.read(cx).has_no_shell()).then_some(if agents {
            (KEEP, IconName::UserRound)
        } else {
            (GIVE, IconName::Bot)
        })
    }

    fn use_tab_act(&mut self, window: &mut Window, cx: &mut App) {
        if self.window.opened_by(self.row).is_some() {
            self.tab.update(cx, |tab, cx| tab.keep(window, cx));
        } else {
            self.window.given_to_agents(self.row);
            self.tab.update(cx, |tab, cx| tab.give(window, cx));
        }
    }

    fn kept_label(&self, _: &App) -> String {
        self.label.borrow().kept().into()
    }

    fn view(&self) -> AnyView {
        self.tab.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.tab.focus_handle(cx)
    }

    fn tab(&self, cx: &App) -> TabLook {
        let by = self.window.opened_by(self.row);
        let tab = self.tab.read(cx);
        let given = tab.is_given();
        let whose = |by: &str| if given { "You gave it to agents".into() } else { format!("Opened by {by}") };
        let (asked, user) = (tab.is_asked_for(), tab.user_has_it());
        // Before the name, which the agent chose.
        let state = match (asked, user) {
            (true, _) => "An agent asks for it. ",
            (_, true) => "You have it now. ",
            _ => "",
        };
        TabLook {
            label: self.title(),
            description: None,
            mark: None,
            tooltip: (self.label.borrow().full(), by.as_ref().map(|by| format!("{state}{}", whose(by)))),
            lead: match asked {
                true => Some(TabLead::Waiting(IconName::Bot)),
                false => tab.agents_have_it().then_some(TabLead::Icon(IconName::Bot)),
            },
            icon_only: None,
        }
    }

    fn terminal(&self) -> Option<TerminalTarget> {
        self.window.target_of(self.row)
    }

    /// Ends the shell and its programs at once and without a question.
    fn close(&mut self, cx: &mut App) {
        self.tab.update(cx, |tab, cx| tab.close(cx));
        self.window.release_closed(cx);
        self.window.release_name(&self.label.borrow().own);
        self.window.strike(self.row, cx);
        self.window.tell_not_back(cx);
    }

    /// The tab gets a new shell in the folder and keeps its name.
    fn act(&mut self, action: &'static str, folder: &Path, cx: &mut App) -> Result<(), Notice> {
        let tab = self.tab.read(cx);
        if action != RESTART || tab.is_starting() || tab.in_old_window().is_some() {
            return Ok(());
        }
        self.window.start_again(self.row, Some(folder), cx);
        Ok(())
    }

    fn action_state(&self, action: &'static str, cx: &App) -> ActionState {
        // From the spinner on, not from the press: the button would dim for one frame at every open.
        let tab = self.tab.read(cx);
        let starting = action == RESTART && tab.spins();
        let elsewhere = action == RESTART && tab.in_old_window().is_some();
        let reason = (starting || elsewhere).then_some("Restart Terminal: the terminal is starting");
        ActionState { enabled: !starting && !elsewhere, reason }
    }

    fn busy_probe(&self, cx: &App) -> Option<BusyProbe> {
        self.tab.read(cx).busy_probe(cx)
    }
}
