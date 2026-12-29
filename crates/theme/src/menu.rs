//! The app's one menu view: levels of rows, a row has a label, a state (enabled,
//! or disabled with a reason) and children or none.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::popup::{self, next_enabled};

mod place;
mod registry;

use place::place_child;
pub use place::{Level, Rect, child_level, first_level};
pub use registry::{close_all, closes_with_the_menus};

/// At most this many levels open at once.
pub const MAX_DEPTH: usize = 3;

const ROW_HEIGHT: f32 = 28.;
const MIN_WIDTH: f32 = 200.;
/// The room between a label and what follows it.
const REASON_GAP: f32 = 24.;
/// The line between two groups and the room round it: 4 px above and below.
const SEPARATOR: f32 = 9.;
const CHEVRON: f32 = 16.;
const ICON: f32 = 16.;
const ICON_GAP: f32 = 8.;
/// A level stays this far inside the window.
const WINDOW_MARGIN: f32 = 8.;
/// The pointer rests this long on a row before its level opens.
const REST: Duration = Duration::from_millis(250);

/// One row of a level: `reason: Some(_)` = disabled (the reason is shown); `children` empty = a row to use.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuRow {
    pub label: SharedString,
    /// Left of the label; the other labels of its level keep the room of one, so that all stand in line.
    pub icon: Option<Lucide>,
    pub reason: Option<SharedString>,
    pub children: Vec<MenuRow>,
    /// A line above it parts it from the rows before; the first row of a level draws none.
    pub starts_group: bool,
}

impl MenuRow {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self { label: label.into(), icon: None, reason: None, children: Vec::new(), starts_group: false }
    }

    pub fn with_icon(mut self, icon: Lucide) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    pub fn starting_group(mut self) -> Self {
        self.starts_group = true;
        self
    }

    pub fn with_children(mut self, children: Vec<MenuRow>) -> Self {
        self.children = children;
        self
    }
}

/// What a test sees of one drawn row (`Menu::shown`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownRow {
    pub label: String,
    pub reason: Option<String>,
    pub enabled: bool,
    /// The one accent row of the whole menu.
    pub highlighted: bool,
    /// Its level is open (the path stays visible).
    pub open: bool,
    pub has_children: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEvent {
    /// A row without children was used: its index path from level 1, resolved against the rows given now.
    Used(Vec<usize>),
    /// The menu closed with nothing used (Escape on level 1, the owner's `outside` answer, lost activation).
    Closed,
}

/// How the menu was opened: by the pointer no row is highlighted; by the keyboard the first enabled row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    Pointer,
    Keyboard,
}

/// The owner's answer to a press outside every level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside {
    /// The menu closes (`Closed`, the focus goes back).
    Close,
    /// The menu stays (the owner reopened it elsewhere or took the press).
    Stay,
}

type Rows = Rc<dyn Fn(&App) -> Vec<MenuRow>>;
type OutsideFn = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App) -> Outside>;

/// A row's place: its level (0 = the first) and its index in that level.
type Cursor = (usize, usize);

pub struct Menu {
    rows: Rows,
    outside: OutsideFn,
    id: ElementId,
    at: Point<Pixels>,
    focus: FocusHandle,
    /// What had the focus before: it gets it back when the menu closes with nothing used.
    restore: Option<FocusHandle>,
    /// `path[k]` = the row of level k whose child level is open.
    path: Vec<usize>,
    /// The one highlighted row of the whole menu.
    cursor: Option<Cursor>,
    /// A keyboard opening highlights the first enabled row at the first look at the rows: the owner's closure may
    /// not be readable while it opens the menu.
    first_pending: bool,
    /// Where the levels were drawn last, for the press-outside rule.
    rects: Vec<Rect>,
    /// The 250 ms rest in progress, with the row it belongs to.
    rest: Option<(Cursor, Task<()>)>,
    /// The row and side each open child level was placed with: a level that widens keeps its side.
    sides: Vec<(usize, bool)>,
    _deactivated: Subscription,
}

impl EventEmitter<MenuEvent> for Menu {}

impl Menu {
    /// Opens the menu with its first level's top-left corner at `at` (moved to stay 8 px inside the window); takes
    /// the focus. `rows` is asked at every draw.
    pub fn new(
        rows: impl Fn(&App) -> Vec<MenuRow> + 'static,
        at: Point<Pixels>,
        opening: Opening,
        outside: impl Fn(&MouseDownEvent, &mut Window, &mut App) -> Outside + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let restore = window.focused(cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let close = |menu: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            menu.close(window, cx);
            true
        };
        closes_with_the_menus(cx.weak_entity(), close, window, cx);
        let deactivated = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.close(window, cx);
            }
        });
        Self {
            rows: Rc::new(rows),
            outside: Rc::new(outside),
            id: "menu".into(),
            at,
            focus,
            restore,
            path: Vec::new(),
            cursor: None,
            first_pending: opening == Opening::Keyboard,
            rects: Vec::new(),
            rest: None,
            sides: Vec::new(),
            _deactivated: deactivated,
        }
    }

    /// The element id of the first level's box.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// What had the focus when the menu opened, for an owner that closes the menu itself.
    pub fn restore(&self) -> Option<FocusHandle> {
        self.restore.clone()
    }

    /// The rows of each open level, level 1 first.
    #[cfg(feature = "test-support")]
    pub fn shown(&self, cx: &App) -> Vec<Vec<ShownRow>> {
        let root = (self.rows)(cx);
        let (path, cursor) = self.current(&root);
        level_rows(&root, &path)
            .iter()
            .enumerate()
            .map(|(k, rows)| {
                rows.iter()
                    .enumerate()
                    .map(|(r, row)| ShownRow {
                        label: row.label.to_string(),
                        reason: row.reason.as_ref().map(|reason| reason.to_string()),
                        enabled: row.reason.is_none(),
                        highlighted: cursor == Some((k, r)),
                        open: path.get(k) == Some(&r),
                        has_children: !row.children.is_empty(),
                    })
                    .collect()
            })
            .collect()
    }

    /// The menu closes with nothing used: the focus goes back.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = &self.restore {
            window.focus(handle, cx);
        }
        cx.emit(MenuEvent::Closed);
    }

    /// Drops what the rows given now no longer hold: levels, the highlight.
    fn settle(&mut self, root: &[MenuRow]) {
        (self.path, self.cursor) = self.current(root);
        self.first_pending = false;
    }

    fn current(&self, root: &[MenuRow]) -> (Vec<usize>, Option<Cursor>) {
        let cursor = if self.first_pending { first_enabled(root).map(|row| (0, row)) } else { self.cursor };
        settled(root, &self.path, cursor)
    }

    fn open_level(&mut self, level: usize, row: usize) {
        self.path.truncate(level);
        self.path.push(row);
    }

    fn use_row(&mut self, level: usize, row: usize, cx: &mut Context<Self>) {
        let mut used = self.path[..level].to_vec();
        used.push(row);
        self.path.clear();
        self.cursor = None;
        cx.emit(MenuEvent::Used(used));
    }

    /// A row with children opens its level now; one without is used.
    fn act(&mut self, level: usize, row: usize, highlight_first: bool, root: &[MenuRow], cx: &mut Context<Self>) {
        let rows = level_rows(root, &self.path);
        let Some(chosen) = rows.get(level).and_then(|rows| rows.get(row)).filter(|chosen| chosen.reason.is_none()) else {
            return;
        };
        if chosen.children.is_empty() {
            self.use_row(level, row, cx);
            return;
        }
        if level + 1 < MAX_DEPTH {
            if highlight_first {
                self.cursor = first_enabled(&chosen.children).map(|first| (level + 1, first));
            }
            self.open_level(level, row);
        }
        cx.notify();
    }

    fn click(&mut self, level: usize, row: usize, cx: &mut Context<Self>) {
        let root = (self.rows)(cx);
        self.settle(&root);
        self.rest = None;
        self.act(level, row, false, &root, cx);
    }

    /// The pointer enters a row: it takes the highlight; its level opens, or the deeper ones close, after `REST`.
    fn hover(&mut self, level: usize, row: usize, cx: &mut Context<Self>) {
        let root = (self.rows)(cx);
        self.settle(&root);
        self.rest = None;
        let chosen = level_rows(&root, &self.path).get(level).and_then(|rows| rows.get(row)).cloned();
        let Some(chosen) = chosen.filter(|chosen| chosen.reason.is_none()) else {
            self.cursor = None;
            cx.notify();
            return;
        };
        self.cursor = Some((level, row));
        cx.notify();
        let wanted = self.path.get(level) != Some(&row) && (!chosen.children.is_empty() || self.path.len() > level);
        if !wanted {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            this.update(cx, |menu, cx| {
                let root = (menu.rows)(cx);
                menu.settle(&root);
                menu.path.truncate(level);
                if !chosen.children.is_empty() && level + 1 < MAX_DEPTH {
                    menu.path.push(row);
                }
                cx.notify();
            })
            .ok();
        });
        self.rest = Some(((level, row), task));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let root = (self.rows)(cx);
        self.settle(&root);
        let deepest = self.path.len();
        let here = self.cursor.filter(|(level, _)| *level == deepest).map(|(_, row)| row);
        match event.keystroke.key.as_str() {
            "down" | "up" => {
                let enabled: Vec<bool> =
                    level_rows(&root, &self.path)[deepest].iter().map(|row| row.reason.is_none()).collect();
                let next = next_enabled(&enabled, here, event.keystroke.key == "down");
                self.cursor = next.map(|row| (deepest, row));
            }
            "right" | "enter" | "space" => {
                let Some(row) = here else { return };
                let children = !level_rows(&root, &self.path)[deepest][row].children.is_empty();
                if event.keystroke.key != "right" || children {
                    self.act(deepest, row, true, &root, cx);
                }
            }
            "left" if deepest > 0 => self.close_deepest(),
            "escape" if deepest > 0 => self.close_deepest(),
            "escape" => self.close(window, cx),
            _ => return,
        }
        cx.notify();
    }

    /// The deepest level closes; its parent row is highlighted again.
    fn close_deepest(&mut self) {
        let Some(row) = self.path.pop() else { return };
        self.cursor = Some((self.path.len(), row));
    }

    /// A press outside every level is the owner's to decide.
    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = (f32::from(event.position.x), f32::from(event.position.y));
        if self.rects.iter().any(|r| (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y)) {
            return;
        }
        let outside = self.outside.clone();
        if outside(event, window, cx) == Outside::Close {
            self.close(window, cx);
        }
    }

    /// `icons`: a row of the level has an icon.
    fn row_view(
        &self,
        (level, row): Cursor,
        chosen: &MenuRow,
        icons: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let icon = icons.then(|| {
            let icon = chosen.icon.map(|icon| Icon::new(icon).w(px(ICON)).h(px(ICON)));
            div().flex_none().w(px(ICON)).h(px(ICON)).children(icon)
        });
        let highlighted = self.cursor == Some((level, row));
        let open = self.path.get(level) == Some(&row);
        let children = !chosen.children.is_empty();
        let disabled = chosen.reason.is_some();
        h_flex()
            .id(SharedString::from(slug(&chosen.label)))
            .test_support()
            .h(px(ROW_HEIGHT))
            .mx(px(4.))
            .pl(px(10.))
            .pr(px(if children { 8. } else { 10. }))
            .gap(px(REASON_GAP))
            .items_center()
            .justify_between()
            .rounded(px(3.))
            .text_size(px(13.))
            .text_color(rgb(crate::FG))
            .when(open, |line| line.bg(rgb(crate::LIST_INACTIVE)))
            .when(highlighted, |line| line.bg(rgb(crate::PRIMARY_BUTTON)).text_color(rgb(crate::FG_STRONG)))
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(ICON_GAP))
                    .when(disabled, |label| label.opacity(0.5))
                    .children(icon)
                    .child(chosen.label.clone()),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(8.))
                    .items_center()
                    .children(chosen.reason.clone().map(|reason| div().text_color(rgb(crate::FG_MUTED)).child(reason)))
                    .when(children, |end| end.child(Icon::new(Lucide::ChevronRight).w(px(CHEVRON)).h(px(CHEVRON)))),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hover(level, row, cx);
                } else if this.rest.as_ref().is_some_and(|(owner, _)| *owner == (level, row)) {
                    this.rest = None;
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.click(level, row, cx)))
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = (self.rows)(cx);
        self.settle(&root);
        let size = window.viewport_size();
        let window_size = (f32::from(size.width), f32::from(size.height));
        let levels = level_rows(&root, &self.path);
        let mut placed: Vec<Level> = Vec::new();
        for (k, rows) in levels.iter().enumerate() {
            let size = (level_width(window, rows), level_height(rows.len()) + separators(rows));
            let level = match placed.last() {
                None => Level { rect: first_level((f32::from(self.at.x), f32::from(self.at.y)), size, window_size), flipped: false },
                Some(parent) => {
                    let row = self.path[k - 1];
                    let above = separators(&levels[k - 1][..=row]);
                    let parent_rect = Rect { y: parent.rect.y + above, ..parent.rect };
                    match self.sides.get(k - 1).filter(|(opened, _)| *opened == row) {
                        Some((_, flipped)) => place_child(parent_rect, *flipped, row, size, window_size),
                        None => child_level(parent_rect, parent.flipped, row, size, window_size),
                    }
                }
            };
            placed.push(level);
        }
        self.sides = placed.iter().skip(1).zip(&self.path).map(|(level, row)| (*row, level.flipped)).collect();
        self.rects = placed.iter().map(|level| level.rect).collect();
        let boxes: Vec<_> = levels
            .iter()
            .zip(&placed)
            .enumerate()
            .map(|(k, (rows, level))| {
                let icons = has_icons(rows);
                let rows: Vec<_> = rows
                    .iter()
                    .enumerate()
                    .flat_map(|(r, row)| {
                        let line = (r > 0 && row.starts_group).then(|| separator().into_any_element());
                        line.into_iter().chain([self.row_view((k, r), row, icons, cx).into_any_element()])
                    })
                    .collect();
                let id = if k == 0 { self.id.clone() } else { ElementId::from(("menu-level", k)) };
                let body = popup::frame(v_flex()).id(id.clone()).test_support()
                    // The pointer on the menu neither hovers nor presses what lies beneath it.
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .w(px(level.rect.w))
                    .py(px(4.))
                    .children(rows);
                let body = if k == 0 {
                    // Tab stays in the menu: with the focus elsewhere no key would reach it.
                    body.on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_key(event, window, cx)))
                        .focus_trap(id, &self.focus)
                        .into_any_element()
                } else {
                    body.into_any_element()
                };
                let at = point(px(level.rect.x), px(level.rect.y));
                deferred(anchored().position(at).snap_to_window_with_margin(px(WINDOW_MARGIN)).child(body))
            })
            .collect();
        // A window-wide listener: a press outside the work area counts too.
        let this = cx.entity();
        let watch = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        this.update(cx, |menu, cx| menu.press(event, window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0();
        div().absolute().size_full().child(watch).children(boxes)
    }
}

/// The element id of a row: its label in lower case, words joined by dashes.
fn slug(label: &str) -> String {
    let words: Vec<String> =
        label.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    words.join("-")
}

fn first_enabled(rows: &[MenuRow]) -> Option<usize> {
    rows.iter().position(|row| row.reason.is_none())
}

/// The rows of each open level along `path`, level 1 first.
fn level_rows<'a>(root: &'a [MenuRow], path: &[usize]) -> Vec<&'a [MenuRow]> {
    let mut levels = vec![root];
    for row in path {
        levels.push(&levels[levels.len() - 1][*row].children);
    }
    levels
}

/// `path` and `cursor` cut to what the rows given now still hold: a level stays while its row is there, enabled and
/// with children; the highlight stays while its row is there and enabled.
fn settled(root: &[MenuRow], path: &[usize], cursor: Option<Cursor>) -> (Vec<usize>, Option<Cursor>) {
    let mut kept = Vec::new();
    let mut rows = root;
    for row in path.iter().take(MAX_DEPTH - 1) {
        let Some(open) = rows.get(*row).filter(|open| open.reason.is_none() && !open.children.is_empty()) else { break };
        kept.push(*row);
        rows = &open.children;
    }
    let levels = level_rows(root, &kept);
    let cursor = cursor.filter(|(level, row)| {
        levels.get(*level).and_then(|rows| rows.get(*row)).is_some_and(|row| row.reason.is_none())
    });
    (kept, cursor)
}

fn has_icons(rows: &[MenuRow]) -> bool {
    rows.iter().any(|row| row.icon.is_some())
}

fn text_width(window: &Window, text: &str) -> f32 {
    let style = window.text_style();
    let run = style.to_run(text.len());
    f32::from(window.text_system().layout_line(text, px(13.), &[run], None).width)
}

/// A level fits its rows (never cut), at least 200 px.
fn level_width(window: &Window, rows: &[MenuRow]) -> f32 {
    let icon = if has_icons(rows) { ICON + ICON_GAP } else { 0. };
    let row_width = |row: &MenuRow| {
        let children = !row.children.is_empty();
        let reason = row.reason.as_ref().map_or(0., |reason| text_width(window, reason));
        let (chevron, right_padding) = match (children, row.reason.is_some()) {
            (false, _) => (0., 10.),
            (true, false) => (CHEVRON, 8.),
            (true, true) => (CHEVRON + 8., 8.),
        };
        10. + icon + text_width(window, &row.label) + REASON_GAP + reason + chevron + right_padding
    };
    // The rows' 4 px insets and the 1 px borders.
    (rows.iter().map(row_width).fold(0., f32::max) + 10.).max(MIN_WIDTH)
}

fn separator() -> impl IntoElement {
    div().h(px(1.)).my(px((SEPARATOR - 1.) / 2.)).bg(rgb(crate::WIDGET_BORDER))
}

/// The height the lines between the groups of `rows` add.
fn separators(rows: &[MenuRow]) -> f32 {
    rows.iter().skip(1).filter(|row| row.starts_group).count() as f32 * SEPARATOR
}

/// The height of a level of `rows` rows without lines: 28 px each, 4 px padding and a 1 px border round them.
pub fn level_height(rows: usize) -> f32 {
    rows as f32 * ROW_HEIGHT + 10.
}
