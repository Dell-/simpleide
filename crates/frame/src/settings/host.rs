//! What the Settings window holds while it is open: the pages, the chosen one, its side and the search.

use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use contract::points::SettingsPages;
use contract::settings::{BottomLine, Levels, PageHost, PageState, Refused, SettingsLevel, SettingsPage, SettingsPageKind};
use contract::{Lucide, Ports, WindowParts};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use workbench::signed::Versions;

use super::components::{self, ComponentsPage};
use super::shortcuts::{Page, ShortcutsPage};
use crate::registry::Registry;
use crate::shortcuts::{ProjectSide, Shortcuts};
use crate::window::own_restart::OwnRestart;
use crate::window::{AppWindow, KEYS, SideSettled};

/// What Settings needs of the window it stands over. The window is being updated at the opening, so it is not read then.
pub(crate) struct Over {
    pub(crate) window: WeakEntity<AppWindow>,
    pub(crate) parts: WindowParts,
    pub(crate) ports: Ports,
    pub(crate) kinds: Vec<SettingsPageKind>,
    pub(crate) own_restart: Entity<OwnRestart>,
}

impl Over {
    pub(crate) fn new(
        window: WeakEntity<AppWindow>,
        parts: &WindowParts,
        ports: &Ports,
        registry: &Registry,
        own_restart: Entity<OwnRestart>,
    ) -> Self {
        let kinds = registry.of::<SettingsPages>().to_vec();
        Self { window, parts: parts.clone(), ports: ports.clone(), kinds, own_restart }
    }
}

pub(super) struct OpenPage {
    pub(super) id: &'static str,
    pub(super) title: &'static str,
    pub(super) icon: Lucide,
    order: u16,
    pub(super) levels: Levels,
    pub(super) page: Rc<dyn SettingsPage>,
}

/// A failure told from outside while a component's page is shown.
pub(super) struct Failure {
    pub(super) text: SharedString,
    pub(super) was_a_look: bool,
    /// What the page itself said when the failure was first drawn.
    beside: OnceCell<BottomLine>,
    ended: Cell<bool>,
}

impl Failure {
    /// The page's next message takes its place for good.
    pub(super) fn stands_beside(&self, own: &BottomLine) -> bool {
        if self.beside.get_or_init(|| own.clone()) != own {
            self.ended.set(true);
        }
        !self.ended.get()
    }
}

pub(super) struct Settings {
    /// Of the inside's root: a click beside every control puts the focus here, where Escape is still heard.
    pub(super) focus: FocusHandle,
    pub(super) undo_focus: FocusHandle,
    pub(super) search: Entity<InputState>,
    pub(super) nav_focus: FocusHandle,
    pub(super) nav_scroll: ScrollHandle,
    pub(super) global_side: FocusHandle,
    pub(super) project_side: FocusHandle,
    pub(super) ask_focus: FocusHandle,
    /// Never empty: the frame's own page is always there.
    pub(super) pages: Vec<OpenPage>,
    chosen: usize,
    /// The frame's own page, for what only the frame tells it.
    pub(super) shortcuts: Entity<Page>,
    /// The same, for the bottom line's button.
    pub(super) components: ComponentsPage,
    pub(super) restart_focus: FocusHandle,
    pub(super) level: SettingsLevel,
    project: ProjectSide,
    window: WeakEntity<AppWindow>,
    /// The project's files the user stays on the defaults for, as the last look found them.
    refused: Versions,
    /// How many looks were started: only the newest one's answer counts.
    looks: u64,
    pub(super) failure: Option<Failure>,
    _subscriptions: Vec<Subscription>,
}

impl Settings {
    pub(super) fn new(over: Over, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let stop = |cx: &Context<Self>| cx.focus_handle().tab_stop(true);
        let undo_focus = stop(cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search…"));
        let typed = cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_changed(window, cx);
            }
        });
        let search_focus = search.focus_handle(cx);
        let shortcuts = cx.new(|cx| Page::new(undo_focus.clone(), search_focus, window, cx));
        let project = cx.observe_in(&Shortcuts::of(cx), window, |this, _, window, cx| this.follow_project(window, cx));
        // A subscription does not read the view, which is being updated now.
        let settled = over.window.upgrade().map(|settled| {
            cx.subscribe_in(&settled, window, |this, _, _: &SideSettled, window, cx| this.look(window, cx))
        });
        let components = components::page(over.own_restart, window, cx);
        let mut pages = vec![OpenPage {
            id: "shortcuts",
            title: "Keyboard Shortcuts",
            icon: Lucide::Keyboard,
            order: 100,
            levels: Levels::GlobalAndProject { file: KEYS },
            page: Rc::new(ShortcutsPage(shortcuts.clone())),
        }];
        let host = PageHost { parts: over.parts, ports: over.ports, undo: undo_focus.clone() };
        pages.extend(over.kinds.into_iter().map(|kind| OpenPage {
            id: kind.id,
            title: kind.title,
            icon: kind.icon,
            order: kind.order,
            levels: kind.levels,
            page: (kind.make)(&host, window, cx),
        }));
        pages.push(OpenPage {
            id: components::ID,
            title: components::TITLE,
            icon: Lucide::Blocks,
            // The last entry.
            order: u16::MAX,
            levels: Levels::Global,
            page: Rc::new(components.clone()),
        });
        // Stable: pages of one order stay in component-id order.
        pages.sort_by_key(|page| page.order);
        let chosen = pages.iter().position(|page| page.order == 100 && page.id == "shortcuts").unwrap_or_default();
        let this = Self {
            focus: cx.focus_handle(),
            undo_focus,
            search,
            nav_focus: stop(cx),
            nav_scroll: ScrollHandle::new(),
            global_side: stop(cx),
            project_side: stop(cx),
            ask_focus: stop(cx),
            pages,
            chosen,
            shortcuts,
            components,
            restart_focus: stop(cx),
            level: SettingsLevel::Global,
            project: Shortcuts::of(cx).read(cx).project().clone(),
            window: over.window,
            refused: Versions::default(),
            looks: 0,
            failure: None,
            _subscriptions: [typed, project].into_iter().chain(settled).collect(),
        };
        this.tell_state(window, cx);
        this.chosen_page().page.shown(window, cx);
        this
    }

    pub(super) fn chosen_page(&self) -> &OpenPage {
        &self.pages[self.chosen]
    }

    pub(super) fn is_chosen(&self, at: usize) -> bool {
        self.chosen == at
    }

    pub(super) fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.focus(window, cx));
    }

    fn state_for(&self, page: &OpenPage, window: &Window, cx: &App) -> PageState {
        let shortcuts = Shortcuts::of(cx).read(cx);
        let is_open = matches!(shortcuts.project(), ProjectSide::Of(_));
        let (level, refused) = match page.levels {
            Levels::GlobalAndProject { file } if self.level == SettingsLevel::Project => {
                let refused = match () {
                    () if self.refused.has(file) => Refused::Own,
                    () if self.refused.is_empty() => Refused::No,
                    () => Refused::Others,
                };
                (SettingsLevel::Project, refused)
            }
            _ => (SettingsLevel::Global, Refused::No),
        };
        let project = if is_open { shortcuts.project_name().into() } else { SharedString::default() };
        PageState { level, project, refused, size: window.viewport_size() }
    }

    pub(super) fn state(&self, window: &Window, cx: &App) -> PageState {
        self.state_for(self.chosen_page(), window, cx)
    }

    fn tell_state(&self, window: &mut Window, cx: &mut Context<Self>) {
        for page in &self.pages {
            let state = self.state_for(page, window, cx);
            page.page.state_changed(&state, window, cx);
        }
        cx.notify();
    }

    /// Global again with each page, so that no change lands in a shared project by accident.
    pub(super) fn choose(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.chosen != at {
            let focus = window.focused(cx);
            self.pages[self.chosen].page.escape(window, cx);
            self.chosen = at;
            self.failure = None;
            if self.level == SettingsLevel::Project {
                self.level = SettingsLevel::Global;
                self.refused = Versions::default();
                self.tell_state(window, cx);
            }
            self.chosen_page().page.shown(window, cx);
            // The page that is left may have moved the focus into itself.
            if let Some(focus) = focus {
                window.focus(&focus, cx);
            }
        }
        self.chosen_page().page.go_to(None, cx);
        cx.notify();
    }

    pub(super) fn go_to(&mut self, page: &str, level: SettingsLevel, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.pages.iter().position(|open| open.id == page) else { return };
        self.choose(at, window, cx);
        self.choose_level(level, window, cx);
    }

    pub(super) fn choose_level(&mut self, level: SettingsLevel, window: &mut Window, cx: &mut Context<Self>) {
        let is_open = matches!(Shortcuts::of(cx).read(cx).project(), ProjectSide::Of(_));
        if self.level == level || level == SettingsLevel::Project && !is_open {
            return;
        }
        self.level = level;
        self.tell_state(window, cx);
        self.look(window, cx);
    }

    fn search_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.search.read(cx).value();
        for page in &self.pages {
            page.page.search(&typed, cx);
        }
        if !self.chosen_page().page.matches(cx)
            && let Some(other) = self.pages.iter().position(|page| page.page.matches(cx))
        {
            self.choose(other, window, cx);
        }
        cx.notify();
    }

    /// One step of Escape: the page's own, else the text of the search goes. False: there was neither.
    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.chosen_page().page.escape(window, cx) || self.clear_search(window, cx)
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.search.read(cx).value().is_empty() {
            return false;
        }
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.search_changed(window, cx);
        self.focus_search(window, cx);
        true
    }

    /// Whether a question lies over the window.
    pub(super) fn is_under_a_question(&self, cx: &App) -> bool {
        self.chosen_page().page.is_asking(cx)
            || self.window.upgrade().is_some_and(|window| window.read(cx).is_asking_arrived())
    }

    pub(super) fn offers_ask_again(&self, window: &Window, cx: &App) -> bool {
        self.state(window, cx).refused != Refused::No
    }

    /// Asks the window what of the project is refused now, while the project's side is shown.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.level != SettingsLevel::Project {
            return;
        }
        let Some(over) = self.window.upgrade() else { return };
        self.looks += 1;
        let (look, this, handle) = (self.looks, cx.weak_entity(), window.window_handle());
        let looked = move |versions: Versions, cx: &mut App| {
            _ = handle.update(cx, |_, window, cx| this.update(cx, |this, cx| this.looked(look, versions, window, cx)));
        };
        over.update(cx, |over, cx| over.look_refused(looked, cx));
    }

    fn looked(&mut self, look: u64, versions: Versions, window: &mut Window, cx: &mut Context<Self>) {
        // Two looks may answer in the wrong order.
        if look != self.looks || self.level != SettingsLevel::Project {
            return;
        }
        if self.refused != versions {
            self.refused = versions;
            self.tell_state(window, cx);
        }
        if !self.offers_ask_again(window, cx) && self.ask_focus.is_focused(window) {
            window.focus(&self.project_side, cx);
        }
    }

    pub(super) fn ask_again(&mut self, cx: &mut Context<Self>) {
        let Some(over) = self.window.upgrade() else { return };
        let this = cx.weak_entity();
        let answered = move |window: &mut Window, cx: &mut App| {
            _ = this.update(cx, |this, cx| {
                // The button may go with the answer: the look then moves the focus on.
                window.focus(&this.ask_focus, cx);
                this.look(window, cx);
            });
        };
        over.update(cx, |over, cx| over.ask_refused(answered, cx));
    }

    fn follow_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = Shortcuts::of(cx).read(cx).project().clone();
        if self.project == project {
            return cx.notify();
        }
        self.project = project;
        self.refused = Versions::default();
        if self.level == SettingsLevel::Project {
            self.level = SettingsLevel::Global;
        }
        self.tell_state(window, cx);
        if self.ask_focus.is_focused(window) {
            window.focus(&self.global_side, cx);
        }
    }

    /// The frame's own page keeps the Undo of its last act beside a failure.
    pub(super) fn say_failed(&mut self, text: String, was_a_look: bool, cx: &mut Context<Self>) {
        if self.chosen_page().id != "shortcuts" {
            self.failure = Some(Failure { text: text.into(), was_a_look, beside: OnceCell::new(), ended: Cell::new(false) });
            return cx.notify();
        }
        self.shortcuts.update(
            cx,
            |page, cx| {
                if was_a_look { page.say_not_looked(text, cx) } else { page.say_failed(text, cx) }
            },
        );
    }
}
