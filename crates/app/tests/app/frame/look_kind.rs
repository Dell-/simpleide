//! The test kinds whose items' tab, unsaved state and action state live in a GPUI entity, so a test
//! changes them from outside, with or without the item notifying its entity. Items are made by the test and handed to
//! the window with `Fixture::add_look` (a kind with no `open` has no other way in).
//!
//! - `lkind`: an Editor-like kind (`NewItem::Hint`: no "+", no strip menu) with one panel action, "save" (Lucide
//!   `save`, no question); its button is `save-lkind`.
//! - `mkind`: an `Open` kind (a "+" and the split menu) with one action "again" with a question that holds `{label}`;
//!   its button is `again-mkind`.

use std::cell::{Cell, RefCell};

use contract::points::{BusyProbe, ItemKind, Home, NewItem, PanelSize, Running};
use contract::{
    ActionState, Component, Confirm, ItemEnded, Notice, PanelAction, Ports, Start, TabLook, Unsaved, WindowParts,
    WorkItem,
};
use gpui_kit::component::IconName as KitIcon;
use gpui_kit::{
    AnyView, App, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, Task, TestSupportExt as _, Window, div,
};

use super::*;

/// What an item answers; it is read through the entity, as an item must be.
pub(crate) struct Model {
    pub look: TabLook,
    pub unsaved: Option<Unsaved>,
    pub action: ActionState,
    pub running: Option<Running>,
}

/// What the test keeps of an item it handed to the window.
pub(crate) struct LookState {
    pub number: Cell<u32>,
    pub model: Entity<Model>,
    /// How many times the frame called `act` on the item.
    pub acts: Cell<u32>,
    /// How many times the frame called `save` on the item.
    pub saves: Cell<u32>,
    pub last_action: RefCell<Option<String>>,
}

impl LookState {
    /// Changes the model. `notify`: the item notifies its own entity; false: it forgets to.
    /// Nothing else is told, and no frame is drawn by the test: what the window draws on its own is the observation.
    pub(crate) fn change(&self, notify: bool, cx: &mut TestAppContext, change: impl FnOnce(&mut Model)) {
        cx.update(|cx| {
            self.model.update(cx, |model, cx| {
                change(model);
                if notify {
                    cx.notify();
                }
            })
        });
        cx.run_until_parked();
    }
}

pub(crate) fn look(label: &str) -> TabLook {
    TabLook { lead: None, icon_only: None, label: label.into(), description: None, mark: None, tooltip: (format!("/proj/{label}"), None) }
}

struct Body {
    focus: FocusHandle,
}

impl Render for Body {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().id("look-body").track_focus(&self.focus).size_full().child("a look item").test_support()
    }
}

struct LookItem {
    first: String,
    state: Rc<LookState>,
    body: AnyView,
    focus: FocusHandle,
}

impl WorkItem for LookItem {
    fn title(&self) -> String {
        self.first.clone()
    }

    fn view(&self) -> AnyView {
        self.body.clone()
    }

    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }

    fn act(&mut self, action: &'static str, _: &Path, _: &mut App) -> Result<(), Notice> {
        self.state.acts.set(self.state.acts.get() + 1);
        *self.state.last_action.borrow_mut() = Some(action.to_string());
        Ok(())
    }

    fn tab(&self, cx: &App) -> TabLook {
        self.state.model.read(cx).look.clone()
    }

    fn unsaved(&self, cx: &App) -> Option<Unsaved> {
        self.state.model.read(cx).unsaved.clone()
    }

    fn save(&mut self, _: &mut App) -> Task<contract::Saved> {
        self.state.saves.set(self.state.saves.get() + 1);
        Task::ready(contract::Saved::Done)
    }

    fn action_state(&self, _: &'static str, cx: &App) -> ActionState {
        self.state.model.read(cx).action
    }

    fn busy_probe(&self, cx: &App) -> Option<BusyProbe> {
        let running = self.state.model.read(cx).running.clone()?;
        Some(Box::new(move || running))
    }
}

fn never(_: &Path, _: &WindowParts, _: Ports, _: ItemEnded, _: &mut App) -> Result<Box<dyn WorkItem>, Notice> {
    Err(Notice {
        title: "the look kinds open nothing by themselves".into(),
        detail: String::new(),
        path: None,
        detail_path: None,
        tone: contract::Tone::Error,
        actions: Vec::new(),
    })
}

const SAVE: &[PanelAction] =
    &[PanelAction { id: "save", label: "Save", confirm: None, icon: gpui_kit::assets::IconName::Save }];
const AGAIN: &[PanelAction] = &[PanelAction {
    id: "again",
    label: "Again",
    confirm: Some(Confirm { title: "Do it again?", detail: "{label} is started again.", accept: "Again" }),
    icon: gpui_kit::assets::IconName::RotateCw,
}];

fn kind(id: &'static str, new_item: NewItem, actions: &'static [PanelAction]) -> ItemKind {
    ItemKind {
        single_panel: false,
        id,
        name: "Look kind",
        icon: gpui_kit::assets::IconName::File,
        least: PanelSize { w: 200., h: 120. },
        opens_with_folder: false,
        home: Home::Below,
        new_item,
        restore: None,
        panel_actions: actions,
    }
}

const fn part(id: &'static str, start: fn(&mut Start)) -> Component {
    Component {
        id,
        name: id,
        icon: KitIcon::FolderOpen,
        written_for: contract::VERSION,
        can_run: None,
        keeps: None,
        requires: &[],
        replaces: None,
        contributes: &[],
        start,
    }
}

/// The Editor-like kind alone.
pub(crate) const LKIND: Component = part("lkind", |start| {
    start.contribute::<ItemKind>(kind("lkind", NewItem::Hint { with_side_view: "Pick a file", without: "Open a folder" }, SAVE))
});
pub(crate) const LKIND_ALONE: &[Component] = &[LKIND];
/// The `Open` kind with a confirmed action.
pub(crate) const MKIND: Component =
    part("mkind", |start| start.contribute::<ItemKind>(kind("mkind", NewItem::Open(never), AGAIN)));

impl Fixture {
    /// Hands a new item with this look to the kind `key`; its tab is the panel's last, and it is active.
    pub(crate) fn add_look(&self, key: &str, first: TabLook, cx: &mut TestAppContext) -> Rc<LookState> {
        let label = first.label.clone();
        let item = cx.update(|cx| {
            let model = cx.new(|_| Model {
                look: first,
                unsaved: None,
                action: ActionState { enabled: true, reason: None },
                running: None,
            });
            let state = Rc::new(LookState {
                number: Cell::new(0),
                model,
                acts: Cell::new(0),
                saves: Cell::new(0),
                last_action: RefCell::new(None),
            });
            let focus = cx.focus_handle();
            let body = cx.new(|_| Body { focus: focus.clone() }).into();
            (state.clone(), Box::new(LookItem { first: label, state, body, focus }) as Box<dyn WorkItem>)
        });
        let (state, item) = item;
        let number = cx.update(|cx| self.app.update(cx, |window, cx| window.add_made(key, item, cx)));
        state.number.set(number);
        cx.run_until_parked();
        self.frame(cx);
        state
    }

    /// The numbers of the panels, in `PanelSummary` order.
    pub(crate) fn panel_numbers(&self, cx: &mut TestAppContext) -> Vec<u32> {
        self.panels(cx).iter().map(|panel| panel.id).collect()
    }

    /// The strip of the panel as the last draw handed it to paint. Draws nothing.
    pub(crate) fn strip(&self, panel: u32, cx: &mut TestAppContext) -> ::frame::test_support::DrawnStrip {
        cx.update(|cx| self.app.read(cx).drawn_strip(panel, cx)).expect("the panel exists")
    }

    /// The first panel's strip.
    pub(crate) fn first_strip(&self, cx: &mut TestAppContext) -> ::frame::test_support::DrawnStrip {
        let panel = self.panel_numbers(cx)[0];
        self.strip(panel, cx)
    }

    /// The drawn tab of this item.
    pub(crate) fn drawn_tab(&self, item: &LookState, cx: &mut TestAppContext) -> ::frame::test_support::DrawnTab {
        let number = item.number.get();
        let panels = self.panel_numbers(cx);
        let found = panels.into_iter().find_map(|p| self.strip(p, cx).tabs.into_iter().find(|t| t.item == number));
        found.expect("the item has a drawn tab")
    }

    /// The element ids of an item's tab, made from its number.
    pub(crate) fn tab_el(item: &LookState) -> String {
        format!("tab-{}", item.number.get())
    }

    pub(crate) fn close_el(item: &LookState) -> String {
        format!("close-{}", item.number.get())
    }

    pub(crate) fn focus_el(item: &LookState) -> String {
        format!("focus-tab-{}", item.number.get())
    }
}
