//! The work area: the shown panels of every kind, each with its tab strip, tiled in the field with dividers
//! between them, or the empty state, above the kind strip. The panels, their order, the hidden state
//! and the focus are `layout::Layout`; the sizes are `layout::geometry`; this file holds the tabs and paints them.
//! What needs the window (open an item, a panel action, close an item) leaves as events. An item is a
//! `contract::WorkItem`: the work area never knows what kind it is beyond the kind's `ItemKind` words.

mod close_confirm;
mod dividers;
mod drawn;
mod empty_state;
mod focus;
mod hint;
pub(crate) mod keep;
mod kind_icon;
mod panel_list;
mod place;
#[cfg(feature = "test-support")]
mod queries;
mod rename;
mod restart_confirm;
mod saving;
mod split_menu;
mod tab_drag;
mod tab_item;
mod tab_motion;
mod tab_strip;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use layout::geometry::Rect;
use layout::{Axis, ItemId, KindId, KindState, Layout, Panel, PanelId};

use contract::{CloseItem, Notice, WorkItem};

use crate::kind_strip::{self, IconClick, OnClick};
use crate::kinds::Kinds;
pub use close_confirm::Closing;
#[cfg(feature = "test-support")]
pub use close_confirm::ClosingCheckLimit;
pub(crate) use close_confirm::{ClosingRow, icon_row, recheck, row_text, words_of};
pub(crate) use saving::{SAVING_LIMIT, within};
#[cfg(feature = "test-support")]
pub use queries::{DrawnAction, DrawnRect, DrawnSlot, DrawnStrip, DrawnTab, DrawnText, PanelSummary};

/// The dividers' thickness.
const LINE: f32 = 1.;
const GONE_REASON: &str = "the folder no longer exists";
const NO_ROOM: &str = "not enough room";

/// The strip's focusable controls and where they were painted.
type StripControls = Rc<RefCell<Vec<(FocusHandle, Bounds<Pixels>)>>>;

/// One row of the panel list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRow {
    pub text: String,
    pub detail: String,
    pub checked: bool,
    pub selected: bool,
    pub enabled: bool,
}

/// Where an item that the user or the window starts goes (an item a part adds through its `Placement` follows
/// the rule in `place.rs` instead).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewAt {
    /// A panel of its own at the kind's home: the kind has none.
    Open,
    /// A tab of the panel.
    Tab(PanelId),
    /// A panel of its own: the right half (`Row`) or the lower half (`Column`) of the panel.
    Split(PanelId, Axis),
}

/// What the work area asks of the window.
pub enum WorkAreaEvent {
    New(KindId, NewAt),
    /// One of the kind's panel actions (`PanelAction::id`) on the item, after its question was accepted.
    Act(ItemId, &'static str),
    Close(ItemId),
    /// Several tabs of one panel, by one item of a tab's menu: the window asks once for all of them.
    CloseTabs(Closing),
}

impl EventEmitter<WorkAreaEvent> for WorkArea {}

struct Tab {
    item: Box<dyn WorkItem>,
    /// The tab is a stop of the Tab key.
    focus: FocusHandle,
}

pub struct WorkArea {
    kinds: Kinds,
    layout: Layout,
    tabs: HashMap<ItemId, Tab>,
    next_item: u32,
    /// Scrolls a panel's strip so its active tab is in view.
    scrolls: HashMap<PanelId, ScrollHandle>,
    overflowing_tabs: HashSet<PanelId>,
    /// The tab under the pointer: it shows its x like the active one.
    hovered: Option<ItemId>,
    /// The open folder is gone: what would start an item does nothing.
    gone: bool,
    /// The opening waits for the check of `.side` or its answer: nothing is offered here and nothing starts.
    pub(crate) waits: bool,
    /// The open folder and the user's home: a tooltip names a file below them by what is below.
    folder: Option<PathBuf>,
    home: Option<PathBuf>,
    /// Each kind's button of the empty state, by the kind's place; one more, for a build with no kind.
    empty_focus: Vec<FocusHandle>,
    /// Each kind's icon's, by the kind's place: where the focus goes while the empty state's button is disabled.
    icon_focus: Vec<FocusHandle>,
    /// The shown item, else the empty state's button, takes the focus at the next frame (the window is not at
    /// hand where an item is started, closed or hidden).
    refocus: bool,
    taking: place::Taking,
    /// The items that had the focus, the last one first.
    focused: Vec<ItemId>,
    /// A kept layout is being brought back: files go in without the room check, the tree is rebuilt after.
    pub(crate) restoring: bool,
    /// Where the panels are tiled, as last painted; the geometry rules work in it.
    field: Bounds<Pixels>,
    drag: Option<dividers::Drag>,
    tab_drag: Option<tab_drag::TabDrag>,
    slides: tab_motion::Slides,
    list: Option<panel_list::PanelList>,
    /// Where the press that closed the panel list landed: the click it completes must not open the list again.
    list_closed_at: Option<Point<Pixels>>,
    /// The open panel-action question.
    confirm: Option<restart_confirm::Confirm>,
    /// The open question about closing a tab, and the check that decides whether to ask.
    close_question: Option<close_confirm::Question>,
    asking: Option<(ItemId, Task<()>)>,
    /// The open tab strip menu.
    menu: Option<split_menu::SplitMenu>,
    renaming: Option<rename::Renaming>,
    /// What gets the focus back at the next frame after the menu closed.
    restore: Option<FocusHandle>,
    /// The + button's focus of each panel (a tab's is in `Tab`).
    plus_focus: HashMap<PanelId, FocusHandle>,
    /// The focus of each panel action's button in the strip.
    action_focus: HashMap<(PanelId, &'static str), FocusHandle>,
    /// The tabs and + as last painted, with their bounds: Shift+F10 opens the menu at the focused one.
    strip_controls: StripControls,
    /// What the strips handed to paint (kept only for the window tests).
    drawn: drawn::Drawn,
    /// The divider (its index in the field) lit by 300 ms of hover, and the timer that lights it.
    lit_divider: Option<usize>,
    hover_timer: Option<Task<()>>,
    /// The open hint of a kind whose icon makes no item.
    hint: Option<hint::Hint>,
    /// What the hint of a file kind says about the side view: whether one is registered, and the handle to focus it.
    side: hint::Side,
}

impl WorkArea {
    /// `side_view` says a `SideView` is registered, which the hint of a file kind tells.
    pub fn new(kinds: Kinds, side_view: bool, cx: &mut Context<Self>) -> Self {
        let icon_focus: Vec<_> = kinds.all().iter().map(|_| cx.focus_handle().tab_stop(true)).collect();
        // With no kind no item takes the focus, and on a focus that is not drawn Tab does nothing.
        let refocus = kinds.all().is_empty();
        Self {
            kinds,
            layout: Layout::new(),
            tabs: HashMap::new(),
            next_item: 0,
            scrolls: HashMap::new(),
            overflowing_tabs: HashSet::new(),
            hovered: None,
            gone: false,
            waits: false,
            folder: None,
            home: None,
            empty_focus: (0..=icon_focus.len()).map(|_| cx.focus_handle()).collect(),
            icon_focus,
            refocus,
            taking: place::Taking::default(),
            focused: Vec::new(),
            restoring: false,
            field: Bounds::default(),
            drag: None,
            tab_drag: None,
            slides: Default::default(),
            list: None,
            list_closed_at: None,
            confirm: None,
            close_question: None,
            asking: None,
            menu: None,
            renaming: None,
            restore: None,
            plus_focus: HashMap::new(),
            action_focus: HashMap::new(),
            strip_controls: Rc::default(),
            drawn: Default::default(),
            lit_divider: None,
            hover_timer: None,
            hint: None,
            side: hint::Side::new(side_view),
        }
    }

    /// Numbers this work area's items after those of the one it replaces: a part keeps item keys for the window's life,
    /// so a number is never used twice in it.
    pub(crate) fn number_after(&mut self, replaced: &Self) {
        self.next_item = replaced.next_item;
    }

    pub fn new_item(&mut self) -> ItemId {
        self.next_item += 1;
        ItemId(self.next_item)
    }

    /// Drops whichever question is open: the tab's close question or the restart question.
    pub(super) fn cancel_questions(&mut self, cx: &mut Context<Self>) {
        self.cancel_close_question(cx);
        self.cancel_confirm(cx);
    }

    pub fn set_gone(&mut self, gone: bool, cx: &mut Context<Self>) {
        self.gone = gone;
        if gone {
            self.cancel_questions(cx);
            self.close_menu(true, cx);
        }
        cx.notify();
    }

    /// Adds the item of `kind` where `target` says and makes it active; a panel appears with its first tab.
    pub fn add(&mut self, target: NewAt, kind: KindId, id: ItemId, item: Box<dyn WorkItem>, cx: &mut Context<Self>) {
        self.close_menu(false, cx);
        match target {
            NewAt::Open => {
                self.layout.open_at(kind, id, self.kinds.get(kind).home);
            }
            NewAt::Tab(panel) => {
                self.layout.add_item(panel, id);
            }
            NewAt::Split(source, axis) if self.fits_split(source, axis) => {
                self.layout.split(source, id, axis);
            }
            // The item was enabled when it was used; if the room went since, the item is kept as a tab.
            NewAt::Split(source, _) => {
                self.layout.add_item(source, id);
            }
        }
        self.register(id, item, cx);
        self.refocus = true;
        cx.notify();
    }

    /// Keeps the new tab's item and the controls of its panel.
    fn register(&mut self, id: ItemId, item: Box<dyn WorkItem>, cx: &mut Context<Self>) {
        self.tabs.insert(id, Tab { item, focus: cx.focus_handle().tab_stop(true) });
        if let Some(panel) = self.panel_of(id) {
            self.scrolls.entry(panel).or_default();
            self.plus_focus.entry(panel).or_insert_with(|| cx.focus_handle());
            let actions =
                self.kinds.get(self.layout.panel(panel).expect("the panel was just filled").kind()).panel_actions;
            for action in actions {
                self.action_focus.entry((panel, action.id)).or_insert_with(|| cx.focus_handle());
            }
            self.reveal_active(panel);
        }
    }

    /// Closes the tab and the item with it; its panel leaves with its last tab.
    pub fn close(&mut self, item: ItemId, cx: &mut Context<Self>) {
        let Some(panel) = self.panel_of(item) else { return };
        let was_focused = self.layout.focus().is_some_and(|(_, active)| active == item);
        let Some(outcome) = self.layout.close_item(item) else { return };
        self.close_menu(false, cx);
        if !self.end_tab(item, cx) {
            return;
        }
        if outcome.panel_removed {
            self.scrolls.remove(&panel);
            self.overflowing_tabs.remove(&panel);
            self.plus_focus.remove(&panel);
            self.action_focus.retain(|(of, _), _| *of != panel);
        } else {
            self.reveal_active(panel);
        }
        self.refocus |= was_focused;
        cx.notify();
    }

    /// Ends the tab's item and drops what asked about it; false when there is no such tab.
    fn end_tab(&mut self, item: ItemId, cx: &mut Context<Self>) -> bool {
        if self.asks_close(item) {
            self.drop_close_question(cx);
        }
        // The tab went while its check ran (its program ended): nothing to ask, and no wait that blocks the other x.
        if self.asking.as_ref().is_some_and(|(asked, _)| *asked == item) {
            self.asking = None;
        }
        self.end_drag_of(item, cx);
        if self.renames(item) {
            self.renaming = None;
        }
        self.focused.retain(|focused| *focused != item);
        let Some(mut tab) = self.tabs.remove(&item) else { return false };
        tab.item.close(cx);
        true
    }

    /// Every item ends: another folder opens and this work area goes.
    pub fn end_items(&mut self, cx: &mut App) {
        for tab in self.tabs.values_mut() {
            tab.item.close(cx);
        }
    }

    /// One of the kind's panel actions on the item, in `folder`; the notice says why it failed.
    pub fn act(
        &mut self,
        item: ItemId,
        action: &'static str,
        folder: &Path,
        cx: &mut Context<Self>,
    ) -> Result<(), Notice> {
        let Some(tab) = self.tabs.get_mut(&item) else { return Ok(()) };
        tab.item.act(action, folder, cx)?;
        self.refocus = true;
        cx.notify();
        Ok(())
    }

    fn select(&mut self, item: ItemId, cx: &mut Context<Self>) {
        if let Some(panel) = self.panel_of(item) {
            self.taking.used(panel);
            self.layout.focus_item(panel, item);
            self.reveal_active(panel);
        }
        self.refocus = true;
        cx.notify();
    }

    /// The icon's click: the decision is `kind_strip::icon_click`.
    fn click_kind(
        &mut self,
        kind: KindId,
        pressed: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The press of this click already closed the list; the release must not open it again.
        let closed_by = self.list_closed_at.take();
        if closed_by.is_some() && closed_by == pressed {
            return;
        }
        let panels = self.layout.panels_of(kind);
        let state = self.icon_state(kind, window, cx);
        match kind_strip::icon_click(state, panels.len(), self.icon_disabled(kind, state)) {
            IconClick::New if self.kinds.get(kind).is_hint() => self.open_hint(kind, window, cx),
            IconClick::New => cx.emit(WorkAreaEvent::New(kind, NewAt::Open)),
            IconClick::Show => {
                self.layout.show(panels[0]);
            }
            IconClick::Focus => {
                let (panel, active) = self.focus_target(kind);
                self.taking.used(panel);
                self.layout.focus_item(panel, active);
            }
            IconClick::Hide => {
                self.taking.used(panels[0]);
                self.layout.hide(panels[0]);
            }
            IconClick::OpenList => self.open_list(kind, window, cx),
            IconClick::Nothing => {}
        }
        self.refocus |= self.list.is_none() && self.hint.is_none();
        cx.notify();
    }

    /// The strip scrolls at the next frame, when the tab's bounds are known.
    fn reveal_active(&self, panel: PanelId) {
        let (Some(scroll), Some(panel)) = (self.scrolls.get(&panel), self.layout.panel(panel)) else { return };
        if let Some(index) = panel.items().iter().position(|item| *item == panel.active_item()) {
            scroll.scroll_to_item(tab_strip::child_of(panel, index));
        }
    }

    fn panels(&self) -> Vec<PanelId> {
        self.layout.all_panels()
    }

    fn panel_of(&self, item: ItemId) -> Option<PanelId> {
        let has = |panel: &PanelId| self.layout.panel(*panel).is_some_and(|p| p.items().contains(&item));
        self.panels().into_iter().find(has)
    }

    /// Those items of `kind` that hold a program (`busy_probe` is `Some`); none of them is asked what runs.
    pub(crate) fn programs_of(&self, kind: KindId, cx: &App) -> Vec<ItemId> {
        let of_kind = |item: &ItemId| {
            let panel = self.panel_of(*item).and_then(|panel| self.layout.panel(panel));
            panel.is_some_and(|panel| panel.kind() == kind)
        };
        let holds = |item: &ItemId| self.tabs.get(item).is_some_and(|tab| tab.item.busy_probe(cx).is_some());
        self.closing_items().into_iter().filter(|item| of_kind(item) && holds(item)).collect()
    }

    /// The kind's panel the window's questions about one panel are about: the focused one, else the first.
    fn current_panel(&self, kind: KindId) -> Option<PanelId> {
        let focused = self.layout.focus().map(|(panel, _)| panel);
        let of_kind = |panel: &PanelId| self.layout.panel(*panel).is_some_and(|p| p.kind() == kind);
        focused.filter(of_kind).or_else(|| self.layout.panels_of(kind).first().copied())
    }

    /// The labels the items answer now, in tab order.
    fn titles(&self, panel: &Panel, cx: &App) -> Vec<String> {
        panel.items().iter().map(|item| self.tabs[item].item.tab(cx).label).collect()
    }

    /// Some kind has a panel, shown or hidden.
    pub fn has_panel(&self) -> bool {
        self.kinds.all().iter().any(|kind| self.layout.kind_state(kind.id) != KindState::Absent)
    }

    pub fn count(&self, kind: KindId) -> usize {
        self.layout.item_count(kind)
    }

    /// The layout's state, but focused only while the kind's item really has the focus.
    pub fn icon_state(&self, kind: KindId, window: &Window, cx: &App) -> KindState {
        let state = self.layout.kind_state(kind);
        if state == KindState::Focused && !self.has_focus_in(kind, window, cx) {
            return KindState::Shown;
        }
        state
    }

    fn panel_view(
        &self,
        panel: &Panel,
        rect: Rect,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let content = v_flex().size_full().child(self.strip(panel, window, cx)).child(
            div()
                .flex_1()
                .min_h_0()
                .bg(rgb(theme::BG_MAIN))
                .pl(px(8.))
                .pt(px(4.))
                .children(self.tabs.get(&panel.active_item()).map(|tab| tab.item.view())),
        );
        let id = panel.id();
        div()
            .id(("panel", panel.id().0))
            .test_support()
            .on_action(cx.listener(move |work, _: &CloseItem, window, cx| {
                if let Some(item) = work.layout.panel(id).map(Panel::active_item) {
                    // The close reads the item, whose view may be in the middle of an update here.
                    cx.defer_in(window, move |work, window, cx| work.ask_close(item, window, cx));
                }
            }))
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(rect.w))
            .h(px(rect.h))
            .overflow_hidden()
            .child(self.drawn.probe(drawn::Part::Panel(panel.id())))
            .child(content)
            // The strip already rounds the outside corners of the work area.
            .when(rect.y + rect.h < self.field_size().h - LINE / 2., |panel| panel.child(panel_bottom_corners()))
    }

    /// Measures the field after layout and tells the work area when it changed; a dragged divider follows the
    /// pointer from here.
    fn measure(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let known = self.field;
        let measured = this.clone();
        canvas(
            move |bounds, window, cx| {
                if bounds != known {
                    window.defer(cx, move |_, cx| {
                        measured.update(cx, |work, cx| {
                            work.field = bounds;
                            work.cancel_questions(cx);
                            work.close_menu(true, cx);
                            cx.notify();
                        })
                    });
                }
            },
            move |_, _, window, _| dividers::follow_pointer(&this, window),
        )
        .absolute()
        .size_full()
    }
}

impl Render for WorkArea {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let placement = self.placement();
        self.drop_stale_confirm(&placement);
        self.drop_stale_menu(cx);
        // The tab bounds of the last paint: this frame's tabs are painted after the popover is built.
        let painted = self.strip_controls.take();
        let focused = window.focused(cx);
        self.sync_focus(window, cx);
        self.note_focus();
        // A focus moved while drawing asks for no new frame, and the parts drawn before still show the old one.
        if window.focused(cx) != focused {
            window.defer(cx, |window, _| window.refresh());
        }
        self.sync_hint(window, cx);
        let outline = self.outlined_rect(&placement, cx);
        let panels: Vec<_> = placement
            .panels
            .iter()
            .map(|(id, rect)| self.panel_view(self.layout.panel(*id).expect("a shown panel exists"), *rect, window, cx))
            .collect();
        let lines: Vec<_> = placement.dividers.iter().enumerate().map(|(n, d)| self.divider(n, d, cx)).collect();
        let field = div()
            .id("field")
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(self.measure(cx))
            .children(panels)
            .children(lines)
            .children(self.tab_drag.is_some().then(|| tab_drag::follow_pointer(cx.entity())))
            .children(self.hovered.is_some().then(tab_motion::compile_shadow))
            .children(outline.map(panel_list::outline_view))
            .when(placement.panels.is_empty(), |field| {
                field
                    .bg(rgb(theme::BG_MAIN))
                    .rounded_tl(px(theme::PANEL_CORNER_RADIUS))
                    .rounded_tr(px(theme::PANEL_CORNER_RADIUS))
                    .children((!self.waits).then(|| self.empty_view(window, cx)))
            });
        let this = cx.entity();
        let on_click: OnClick = Rc::new(move |kind, pressed, window, cx| {
            this.update(cx, |work, cx| work.click_kind(kind, pressed, window, cx))
        });
        v_flex()
            .size_full()
            .relative()
            .child(field)
            .child(kind_strip::view(self.entries(window, cx), &on_click, window, cx))
            .children(self.list_view(cx))
            .children(self.hint_view(cx))
            .children(self.confirm_view(&placement, cx))
            .children(self.close_confirm_view(&painted, window, cx))
            .children(self.menu_view(cx))
    }
}

/// The overflow clip is rectangular. Cover the two corner cutouts after painting the panel's content.
fn panel_bottom_corners() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            let radius = px(theme::PANEL_CORNER_RADIUS).min(bounds.size.width / 2.).min(bounds.size.height);
            if radius <= px(0.) {
                return;
            }
            let bottom = bounds.bottom();
            for (edge, inset) in [(bounds.left(), radius), (bounds.right(), -radius)] {
                let upper = point(edge, bottom - radius);
                let mut corner = PathBuilder::fill();
                corner.move_to(upper);
                corner.line_to(point(edge, bottom));
                corner.line_to(point(edge + inset, bottom));
                corner.arc_to(point(radius, radius), px(0.), false, inset > px(0.), upper);
                corner.close();
                if let Ok(path) = corner.build() {
                    window.paint_path(path, rgb(theme::BG_WINDOW_BAR));
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A disabled control's tooltip gives the reason.
fn reason_or(action: &str, gone: bool) -> String {
    if gone { format!("{action}: {GONE_REASON}") } else { action.to_string() }
}
