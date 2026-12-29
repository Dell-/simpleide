//! The acts of the page: the switches, taking a row away, putting one back, adding one and Reset All.

use contract::settings::SettingsLevel;
use file_tree::{HideList, HideRow, Rule, RuleFault};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

use super::Page;
use super::list::{EVERYTHING, Kind, ListRow, SYSTEM};
use crate::TreeWindow;
use crate::hidden_files::MadeIn;
use crate::tree_view::TreeView;

/// The open row of Add….
pub(super) struct Adding {
    pub(super) input: Entity<InputState>,
    /// [Always shown] instead of [Hidden].
    pub(super) shown: bool,
    /// Why the last Save was refused.
    pub(super) refused: Option<SharedString>,
    _events: Subscription,
}

impl Page {
    pub(super) fn change(&self, after: HideList, says: String, cx: &mut Context<Self>) {
        let level = self.level;
        self.hidden.update(cx, |hidden, cx| hidden.change(MadeIn::Settings, level, after, says, cx));
    }

    fn list(&self, cx: &App) -> HideList {
        self.hidden.read(cx).list(self.level).clone()
    }

    /// Where the acts of this side hold, as a sentence ends.
    fn place(&self) -> String {
        if self.is_project() { format!(" in {}", self.project) } else { String::new() }
    }

    /// `on` none: the project's switch follows Global again.
    pub(super) fn turn(&mut self, id: &'static str, on: Option<bool>, cx: &mut Context<Self>) {
        let toggle = if id == EVERYTHING.id { EVERYTHING } else { SYSTEM };
        let mut list = self.list(cx);
        (toggle.set)(&mut list, on);
        let now = match on {
            Some(true) => "on",
            Some(false) => "off",
            None => "as in Global again",
        };
        self.change(list, format!("“{}” is {now}{}.", toggle.name, self.place()), cx);
    }

    /// The x of a row, or the arrow of a removed one. The focus goes to the row that takes its place.
    pub(super) fn act_on(&mut self, row: &ListRow, next: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let (mut list, rule) = (self.list(cx), &row.row.rule);
        let says = match row.kind {
            Kind::Own => {
                list.drop_rule(rule);
                format!("{} is off the list{}.", rule.shown(), self.place())
            }
            Kind::FromGlobal => {
                list.remove_global(rule.clone());
                format!("{} is removed{}. Global keeps it.", rule.shown(), self.place())
            }
            Kind::Removed => {
                list.put_back(rule);
                format!("{} is back{}.", rule.shown(), self.place())
            }
        };
        self.change(list, says, cx);
        // A global row stays in its place with the other button, which has the same id.
        if row.kind == Kind::Own {
            let focus = match next {
                Some(next) => self.stop(next, cx),
                None => self.undo.clone(),
            };
            window.focus(&focus, cx);
        }
    }

    pub(super) fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Name, path or pattern"));
        let events = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.save_added(window, cx),
            InputEvent::Change => {
                if let Some(adding) = &mut this.adding {
                    adding.refused = None;
                }
                cx.notify();
            }
            _ => {}
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.adding = Some(Adding { input, shown: false, refused: None, _events: events });
        self.scroll.set_offset(Point::default());
        cx.notify();
    }

    /// The tree that Pick in Tree would use, or why it cannot be used.
    pub(super) fn pick_from(&self, cx: &App) -> Result<Entity<TreeView>, &'static str> {
        let tree = self.parts.get::<TreeWindow>().tree.borrow().as_ref().and_then(WeakEntity::upgrade);
        let tree = tree.ok_or("no project is open")?;
        let is_off = self.is_project() && self.hidden.read(cx).project_off().is_some();
        if is_off { Err("the project's settings are not in use") } else { Ok(tree) }
    }

    /// Settings closes, and the tree brings it back when the user is done.
    pub(super) fn pick_in_tree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(tree) = self.pick_from(cx) else { return };
        let level = self.level;
        window.close_dialog(cx);
        // Behind the closing, which gives the focus back to what had it.
        window.defer(cx, move |window, cx| tree.update(cx, |tree, cx| tree.start_pick(level, window, cx)));
    }

    /// What the typed text means, or why it cannot be a row.
    pub(super) fn read_added(&self, cx: &App) -> Result<Rule, SharedString> {
        let Some(adding) = &self.adding else { return Err(SharedString::default()) };
        let rule = Rule::parse(&adding.input.read(cx).value()).map_err(|fault| match fault {
            RuleFault::Empty => "Type a name, a path or a pattern.",
            RuleFault::NotInProject => "A path starts at the project's folder and has no “.”, “..” or empty part.",
            RuleFault::UnseenSign => "It has a sign that cannot be seen.",
        })?;
        let same = |row: &&HideRow| row.shown == adding.shown;
        if self.list(cx).row(&rule).filter(same).is_some() {
            return Err(format!("{} is on the list already.", rule.shown()).into());
        }
        let hidden = self.hidden.read(cx);
        if self.is_project()
            && !hidden.list(SettingsLevel::Project).is_removed(&rule)
            && hidden.list(SettingsLevel::Project).row(&rule).is_none()
            && hidden.list(SettingsLevel::Global).row(&rule).filter(same).is_some()
        {
            return Err(format!("{} is on the global list already.", rule.shown()).into());
        }
        Ok(rule)
    }

    pub(super) fn save_added(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rule = self.read_added(cx);
        let Some(adding) = &mut self.adding else { return };
        let shown = adding.shown;
        match rule {
            Err(why) => adding.refused = Some(why),
            Ok(rule) => {
                let mut list = self.list(cx);
                let word = if shown { "always shown" } else { "hidden" };
                let says = format!("{} is {word}{}.", rule.shown(), self.place());
                // A global row that says the same is enough for the project.
                list.put_back(&rule);
                let global = self.hidden.read(cx).list(SettingsLevel::Global).row(&rule).is_some_and(|row| row.shown == shown);
                if self.is_project() && global {
                    // An own row of the same rule would go before it.
                    list.drop_rule(&rule);
                } else {
                    list.put(HideRow { rule, shown });
                }
                self.adding = None;
                self.change(list, says, cx);
                let add = self.stop("tree-list-add", cx);
                window.focus(&add, cx);
            }
        }
        cx.notify();
    }
}
