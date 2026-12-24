//! The terminal as a work item: its tab's title, its view and what closing or restarting it does to its shell.

use std::path::Path;
use std::rc::Rc;

use contract::points::BusyProbe;
use contract::{ActionState, ItemEnded, Notice, Ports, PostNotice, TabLead, TabLook, TerminalTarget, WorkItem};
use gpui_kit::assets::IconName;
use gpui_kit::{AnyView, App, AppContext as _, Entity, FocusHandle, Focusable as _, Subscription};

use crate::names::Names;
use crate::tab::{Label, TabEvent, TerminalTab};
use crate::window_state::TerminalWindow;

/// The panel action that starts a new shell in the tab.
pub(crate) const RESTART: &str = "restart";

pub(crate) struct TerminalItem {
    tab: Entity<TerminalTab>,
    window: Rc<TerminalWindow>,
    /// Its row in the window's list.
    row: u64,
    label: Label,
    _events: Subscription,
}

impl TerminalItem {
    /// The tab stands at once and asks for its shell.
    pub(crate) fn new(
        title: String,
        window: Rc<TerminalWindow>,
        ports: Ports,
        ended: ItemEnded,
        by: Option<String>,
        folder: &Path,
        cx: &mut App,
    ) -> Self {
        let asked = window.ask(folder, ports.open_file.clone(), cx);
        let label = Label::new(Names::new(title.clone()).into());
        let tab = cx.new(|cx| TerminalTab::new(label.clone(), asked, cx));
        let row = window.enlist(&title, folder, &tab, &ended, by, ports.open_file);
        let _events = watch(&tab, row, &label, &window, ended, ports.notices, cx);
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
        TabEvent::Started(view) => window.started(row, view, cx),
        TabEvent::Failed(failure) => window.failed_to_start(row, failure, &notices, cx),
        TabEvent::Named => window.rename(row, &label.borrow().full()),
        TabEvent::Ended => ended.report(cx),
        TabEvent::Left(view) => window.let_go(row, view),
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
        names.given = (!name.is_empty()).then(|| name.to_string());
        self.window.rename(self.row, &names.full());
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
        let (asked, user) = (tab.is_asked_for(), tab.user_has_it());
        // Before the name, which the agent chose.
        let state = match (asked, user) {
            (true, _) => "An agent asks for it. ",
            (_, true) => "You have it now. ",
            _ => "",
        };
        // The badge is not seen while another tab is on screen.
        let lead = if asked { TabLead::Waiting(IconName::Bot) } else { TabLead::Icon(IconName::Bot) };
        TabLook {
            label: self.title(),
            description: None,
            mark: None,
            tooltip: (self.label.borrow().full(), by.as_ref().map(|by| format!("{state}Opened by {by}"))),
            lead: by.map(|_| lead),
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
    }

    /// The tab gets a new shell in the folder and keeps its name.
    fn act(&mut self, action: &'static str, folder: &Path, cx: &mut App) -> Result<(), Notice> {
        if action != RESTART || self.tab.read(cx).is_starting() {
            return Ok(());
        }
        self.window.start_again(self.row, Some(folder), cx);
        Ok(())
    }

    fn action_state(&self, action: &'static str, cx: &App) -> ActionState {
        // From the spinner on, not from the press: the button would dim for one frame at every open.
        let starting = action == RESTART && self.tab.read(cx).spins();
        let reason = starting.then_some("Restart Terminal: the terminal is starting");
        ActionState { enabled: !starting, reason }
    }

    fn busy_probe(&self, cx: &App) -> Option<BusyProbe> {
        self.tab.read(cx).busy_probe(cx)
    }
}
