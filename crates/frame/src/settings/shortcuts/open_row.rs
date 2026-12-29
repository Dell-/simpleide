//! The row open in place: its boxes, the press it waits for and what ends the waiting.

use std::cell::{Cell as Drawn, RefCell};
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, IconName, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use workbench::shortcuts::{Key, Level};

use super::super::controls::unless;
use super::super::recorder::{self, Press};
use super::super::{caps, is_compact, is_narrow};
use super::Page;
use super::model::{self, Cell, Entry};
use super::side;
use super::view::{changed_bar, columns, muted, named};
use super::words::{self, Sentence};
use crate::shortcuts::Shortcuts;
use crate::window::outlined_button;

const WAITING: &str = "Press the new keys…";

const MAX_KEYS: usize = 8;

type Noted = Rc<RefCell<Option<(FocusHandle, Bounds<Pixels>)>>>;

pub(super) struct OpenRow {
    pub(super) row: &'static str,
    /// The keys the row would have.
    boxes: Vec<Key>,
    /// Each pressed key with the one it was pressed over.
    replaced: Vec<(Key, Key)>,
    waiting: Option<Waiting>,
    pressed: Option<usize>,
    /// Why the last press was not taken.
    refused: Option<String>,
    focus: FocusHandle,
    /// The height of the row as last drawn.
    height: Rc<Drawn<Pixels>>,
    /// The control that has the focus, where the last frame drew it.
    focused: Noted,
    /// The control last brought into view; the wheel may take it out again.
    brought: Rc<RefCell<Option<FocusHandle>>>,
    /// The box in each place and its x.
    keys: [[FocusHandle; 2]; MAX_KEYS],
    add: FocusHandle,
    save: FocusHandle,
    again: FocusHandle,
    cancel: FocusHandle,
    reset: FocusHandle,
    /// The focus leaving the row stops the waiting; a window that is no longer the active one counts as that.
    _left: Subscription,
}

struct Off {
    add: Option<&'static str>,
    save: Option<&'static str>,
    reset: Option<&'static str>,
}

struct Waiting {
    /// The box a press fills; one past the last is a new one.
    at: usize,
    _press: Subscription,
}

impl OpenRow {
    pub(super) fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// `None` stands for the field that waits.
    fn fields(&self) -> impl Iterator<Item = Option<&Key>> {
        let awaited = self.waiting.as_ref().map(|waiting| waiting.at);
        let count = self.boxes.len() + usize::from(awaited == Some(self.boxes.len()));
        (0..count).map(move |at| self.boxes.get(at).filter(|_| awaited != Some(at)))
    }

    /// The keys of the boxes that show one: nothing is said or asked about the box that waits.
    fn drawn_keys(&self) -> Vec<Key> {
        self.fields().flatten().cloned().collect()
    }
}

impl Page {
    /// Opens `row`, when its key can be changed, and waits for the key of the box at `at`. A row that was open is
    /// left unchanged.
    pub(super) fn open_row(&mut self, row: &'static str, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((shown_at, entry)) = self.shown_rows().enumerate().find(|(_, entry)| entry.row.id == row) else {
            return;
        };
        let Cell::Changeable(keys) = &entry.cell else { return };
        let boxes = keys.clone();
        let focus = cx.focus_handle();
        let left = cx.on_focus_out(&focus, window, |this, _, _, cx| this.stop_waiting(cx));
        let stop = || cx.focus_handle().tab_stop(true);
        let keys = std::array::from_fn(|_| [stop(), stop()]);
        let [add, save, again, cancel, reset] = std::array::from_fn(|_| stop());
        let (waiting, pressed, refused) = (None, None, None);
        self.open = Some(OpenRow {
            row,
            boxes,
            replaced: Vec::new(),
            waiting,
            pressed,
            refused,
            focus,
            height: Rc::default(),
            focused: Rc::default(),
            brought: Rc::default(),
            keys,
            add,
            save,
            again,
            cancel,
            reset,
            _left: left,
        });
        self.row = shown_at;
        self.said = None;
        self.wait_for_key(at, window, cx);
    }

    /// Scrolls the open row into view in each frame that finds its height changed, else the control that the focus
    /// moved to: a row higher than the list does not show all of them.
    fn kept_in_view(&self, open: &OpenRow, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (scroll, height, page) = (self.scroll.clone(), open.height.clone(), cx.weak_entity());
        let (focused, brought) = (open.focused.clone(), open.brought.clone());
        let prepaint = move |row: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let focused = focused.borrow_mut().take();
            let scrolled = if height.replace(row.size.height) != row.size.height {
                reveal(&scroll, row)
            } else {
                focused.is_some_and(|(focus, control)| {
                    brought.replace(Some(focus.clone())) != Some(focus) && reveal(&scroll, control)
                })
            };
            if scrolled {
                cx.defer(move |cx| _ = page.update(cx, |_, cx| cx.notify()));
            }
        };
        // Over the border too.
        canvas(prepaint, |_, _, _, _| {}).absolute().left_0().right_0().top(px(-1.)).bottom(px(-1.))
    }

    fn wait_for_key(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        window.focus(&open.focus, cx);
        open.pressed = None;
        open.refused = None;
        let press = recorder::listen(&open.focus, window, cx, Self::heard);
        open.waiting = Some(Waiting { at, _press: press });
        cx.notify();
    }

    fn add_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.open.as_ref().map(|open| open.boxes.len()) else { return };
        self.wait_for_key(at, window, cx);
    }

    fn remove_key(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        open.boxes.remove(at);
        (open.waiting, open.pressed, open.refused) = (None, None, None);
        window.focus(&open.focus, cx);
        cx.notify();
    }

    fn off(&self, open: &OpenRow, cx: &App) -> Off {
        let waiting = open.waiting.is_some();
        let unchanged = open.boxes == words::in_force(Shortcuts::of(cx).read(cx), open.row, self.side);
        let save =
            if waiting { Some("Save: press a key first") } else { unchanged.then_some("Save: nothing is changed") };
        let add = if open.boxes.len() == MAX_KEYS {
            Some("Add Key: 8 keys are the most")
        } else {
            waiting.then_some("Add Key: press a key first")
        };
        let changed = self.shown_rows().any(|entry| entry.row.id == open.row && entry.below.is_some());
        let unchanged_reset = match self.side {
            Level::Project => "Reset to Global: nothing is changed",
            _ => "Reset to Default: nothing is changed",
        };
        Off { add, save, reset: (!changed).then_some(unchanged_reset) }
    }

    fn stop_waiting(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open
            && open.waiting.take().is_some()
        {
            open.refused = None;
            cx.notify();
        }
    }

    /// A refused press enters no box, and the row goes on waiting.
    fn heard(&mut self, press: Press, window: &mut Window, cx: &mut Context<Self>) {
        let Press::Key(key) = press else { return self.stop_waiting(cx) };
        let shortcuts = Shortcuts::of(cx);
        let shortcuts = shortcuts.read(cx);
        let Some(open) = &mut self.open else { return };
        let Some(at) = open.waiting.as_ref().map(|waiting| waiting.at) else { return };
        match words::taken(shortcuts, open.row, &open.boxes, key) {
            Ok(key) => {
                match open.boxes.get_mut(at) {
                    Some(held) => {
                        let was = std::mem::replace(held, key.clone());
                        open.replaced.push((key, was));
                    }
                    None => open.boxes.push(key),
                }
                open.pressed = Some(at);
                open.waiting = None;
                open.refused = None;
                window.focus(&open.save, cx);
            }
            Err(why) => open.refused = Some(why),
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        let (row, keys) = (open.row, open.boxes.clone());
        self.save_keys(row, keys, false, cx);
        self.close_row(window, cx);
        self.focus_near(row, window, cx);
    }

    /// Waits again in the place of the key that another row has; the key that was there comes back.
    fn press_another(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shortcuts = Shortcuts::of(cx);
        let shortcuts = shortcuts.read(cx);
        let Some(open) = &mut self.open else { return };
        let keys = open.drawn_keys();
        let Some(asked) = words::first_taken(shortcuts, open.row, &keys, self.side) else { return };
        let Some(mut at) = open.boxes.iter().position(|key| *key == keys[asked]) else { return };
        open.boxes.remove(at);
        match open.replaced.iter().rev().find(|(pressed, _)| *pressed == keys[asked]) {
            Some((_, was)) if !open.boxes.contains(was) => open.boxes.insert(at, was.clone()),
            _ => at = open.boxes.len(),
        }
        self.wait_for_key(at, window, cx);
    }

    /// Brings back the keys `row` has without the user's file, taking them from a row they were moved to. A row that
    /// is open on them closes.
    pub(super) fn reset(&mut self, row: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let keys = model::keys_under(Shortcuts::of(cx).read(cx), row, self.side);
        self.save_keys(row, keys, true, cx);
        if self.open.as_ref().is_some_and(|open| open.row == row) {
            self.close_row(window, cx);
        }
        // Another row that is open keeps the focus.
        if self.open.is_none() {
            self.focus_near(row, window, cx);
        }
    }

    fn save_keys(&mut self, row: &'static str, keys: Vec<Key>, reset: bool, cx: &mut Context<Self>) {
        let side = self.side;
        let text = Shortcuts::of(cx).update(cx, |shortcuts, cx| {
            let table = shortcuts.table(shortcuts.system());
            let edits = table.edits(row, keys.clone(), shortcuts.levels(), side);
            let text = words::of_side(shortcuts, side, words::changed(shortcuts, row, &keys, &edits, reset, side));
            shortcuts.change(side, edits, cx);
            text
        });
        self.say_changed(text, row, cx);
    }

    /// Whether there was a row to close.
    pub(super) fn close_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.open.take().is_none() {
            return false;
        }
        window.focus(&self.rows_focus, cx);
        cx.notify();
        true
    }

    pub(super) fn draw_open(
        &self,
        open: &OpenRow,
        entry: &Entry,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let narrow = is_narrow(window);
        let fields: Vec<AnyElement> = open
            .fields()
            .enumerate()
            .map(|(at, key)| match key {
                Some(key) => self.key_field(open, at, key, window, cx),
                None => field("settings-waiting", theme::ACCENT)
                    .min_w(px(170.))
                    .text_color(rgb(theme::FG_MUTED))
                    .child(WAITING)
                    .test_support()
                    .into_any_element(),
            })
            .collect();
        let off = self.off(open, cx);
        let add = Button::new("settings-add")
            .ghost()
            .icon(Icon::new(Lucide::Plus).size(px(14.)))
            .label("Add Key")
            .h(px(28.))
            .on_click(cx.listener(|this, _, window, cx| this.add_key(window, cx)));
        let add = outlined_button("settings-add", &open.add, unless(off.add, add), theme::OUTLINE_OUTSIDE, window, cx)
            .child(noted(open, &open.add));
        let keys = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .child(div().flex().flex_wrap().gap(px(6.)).children(fields).child(add))
            // A narrow window says it in the bottom line.
            .children((open.waiting.is_some() && !narrow).then(|| muted(self.stops())))
            .children(sentences(open, self.side, cx).into_iter().map(drawn))
            .child(self.buttons(open, off, window, cx));
        // As wide inside as a row, so the field stands where the row's first key was.
        let body = if narrow {
            let name = named(entry).id("settings-name").test_support();
            v_flex().gap(px(6.)).child(name).child(keys)
        } else {
            columns(named(entry), keys, false)
        };
        div()
            .mx(px(-10.))
            .px(px(9.))
            .py(px(4.))
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(theme::ACCENT))
            .bg(rgb(theme::LIST_HOVER))
            .relative()
            .children(entry.below.is_some().then(changed_bar))
            .child(body)
            // A key still held from the press that was recorded would act on the button that has the focus now.
            .capture_key_down(|event, _, cx| {
                if event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                }
            })
            .child(self.kept_in_view(open, cx))
            .focus_trap(SharedString::from(format!("settings-row-{}", open.row)), &open.focus)
            .test_support()
            .into_any_element()
    }

    fn key_field(&self, open: &OpenRow, at: usize, key: &Key, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let system = self.model.system;
        let [own, remove] = &open.keys[at];
        let border = if open.pressed == Some(at) { theme::ACCENT } else { theme::WIDGET_BORDER };
        let words = format!("Remove {}", caps::drawn(key.as_str(), system));
        let x = Button::new(("settings-remove", at))
            .ghost()
            .icon(Icon::new(IconName::Close).size(px(14.)))
            .tooltip(words)
            .size(px(20.))
            .on_click(cx.listener(move |this, _, window, cx| {
                // The box under it would start to wait.
                cx.stop_propagation();
                this.remove_key(at, window, cx);
            }));
        let x =
            outlined_button("settings-remove", remove, x, theme::OUTLINE_INSIDE, window, cx).child(noted(open, remove));
        field(("settings-key", at), border)
            .role(Role::Button)
            .aria_label(caps::words(key.as_str(), system))
            .track_focus(own)
            .relative()
            .gap(px(6.))
            .pr(px(3.))
            .bg(rgb(theme::WIDGET_BG))
            .child(caps::drawn(key.as_str(), system))
            .child(x)
            .child(noted(open, own))
            .when(theme::focus_visible(own, window, cx), |field| {
                field.child(theme::focus_outline("settings-key-focus"))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.wait_for_key(at, window, cx)))
            .test_support()
            .into_any_element()
    }

    fn buttons(&self, open: &OpenRow, off: Off, window: &Window, cx: &mut Context<Self>) -> Div {
        let button = |id: &'static str, focus: &FocusHandle, button: Button| {
            outlined_button(id, focus, button.h(px(28.)), theme::OUTLINE_OUTSIDE, window, cx).child(noted(open, focus))
        };
        let row = open.row;
        let shortcuts = Shortcuts::of(cx);
        let taken = words::taken_count(shortcuts.read(cx), row, &open.drawn_keys(), self.side);
        let asks = taken > 0;
        let (id, label) = match taken {
            0 => ("settings-save", "Save".to_owned()),
            1 => ("settings-move", "Move Key Here".to_owned()),
            count => ("settings-move", format!("Move {count} Keys Here")),
        };
        let save =
            Button::new(id).primary().label(label).on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        let save = unless(off.save, save);
        let again = asks.then(|| {
            let again = Button::new("settings-again")
                .label(if is_compact(window) { "Another Key" } else { "Press Another Key" })
                .on_click(cx.listener(|this, _, window, cx| this.press_another(window, cx)));
            button("settings-again", &open.again, again)
        });
        let cancel = Button::new("settings-cancel").label("Cancel").on_click(cx.listener(|this, _, window, cx| {
            this.close_row(window, cx);
        }));
        let reset = Button::new("settings-reset-link")
            .link()
            .label(format!("Reset to {}", side::target(self.side)))
            .on_click(cx.listener(move |this, _, window, cx| this.reset(row, window, cx)));
        let usable = off.reset.is_none();
        let reset = unless(off.reset, reset);
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .mt(px(2.))
            .child(button(id, &open.save, save))
            .children(again)
            .child(button("settings-cancel", &open.cancel, cancel))
            // Alone on a line of its own it would be in the way while it is off.
            .children(usable.then(|| button("settings-reset-link", &open.reset, reset).ml_auto()))
    }

    fn stops(&self) -> String {
        let system = model::system_name(self.model.system);
        format!("Esc stops. A key that {system} keeps for itself does not arrive here.")
    }

    /// The reasons of `test_support::open_row_disabled`, in the drawn order.
    #[cfg(feature = "test-support")]
    pub(in super::super) fn open_disabled(&self, cx: &App) -> Vec<String> {
        let Some(open) = &self.open else { return Vec::new() };
        let off = self.off(open, cx);
        [off.add, off.save, off.reset].into_iter().flatten().map(str::to_owned).collect()
    }

    /// The name of `test_support::open_row_focus`.
    #[cfg(feature = "test-support")]
    pub(in super::super) fn open_focus(&self, window: &Window) -> Option<String> {
        let open = self.open.as_ref()?;
        let system = self.model.system;
        let written = |key: &Key| caps::drawn(key.as_str(), system);
        let boxes = open
            .boxes
            .iter()
            .zip(&open.keys)
            .flat_map(|(key, [own, remove])| [(own, written(key)), (remove, format!("Remove {}", written(key)))]);
        let buttons = [
            (&open.add, "Add Key"),
            (&open.save, "Save"),
            (&open.again, "Press Another Key"),
            (&open.cancel, "Cancel"),
            (&open.reset, "Reset"),
        ];
        boxes
            .chain(buttons.map(|(stop, name)| (stop, name.to_owned())))
            .find_map(|(stop, name)| stop.is_focused(window).then_some(name))
    }

    /// The lines of `test_support::open_row_lines`.
    #[cfg(feature = "test-support")]
    pub(in super::super) fn open_lines(&self, window: &Window, cx: &App) -> Option<Vec<String>> {
        let open = self.open.as_ref()?;
        let entry = self.shown_rows().find(|entry| entry.row.id == open.row)?;
        let system = self.model.system;
        let fields: Vec<String> = open
            .fields()
            .map(|key| key.map_or_else(|| WAITING.to_owned(), |key| caps::drawn(key.as_str(), system)))
            .collect();
        let mut lines = vec![entry.row.name.to_owned(), fields.join(" | ")];
        lines.extend((open.waiting.is_some() && !is_narrow(window)).then(|| self.stops()));
        lines.extend(sentences(open, self.side, cx).into_iter().map(|sentence| sentence.text));
        Some(lines)
    }
}

/// Lies over a control and notes its place while it has the focus.
fn noted(open: &OpenRow, focus: &FocusHandle) -> impl IntoElement + use<> {
    let (focused, focus) = (open.focused.clone(), focus.clone());
    let prepaint = move |control: Bounds<Pixels>, window: &mut Window, _: &mut App| {
        if focus.is_focused(window) {
            *focused.borrow_mut() = Some((focus, control));
        }
    };
    // Over the control's border too.
    canvas(prepaint, |_, _, _, _| {}).absolute().left_0().right_0().top(px(-1.)).bottom(px(-1.))
}

/// A row higher than the list stands on its bottom edge, where its buttons are. Returns whether it scrolled.
fn reveal(scroll: &ScrollHandle, row: Bounds<Pixels>) -> bool {
    let view = scroll.bounds();
    let shift = if row.size.height > view.size.height || row.bottom() > view.bottom() {
        view.bottom() - row.bottom()
    } else {
        (view.top() - row.top()).max(px(0.))
    };
    scroll.set_offset(scroll.offset() + point(px(0.), shift));
    shift != px(0.)
}

fn sentences(open: &OpenRow, side: Level, cx: &App) -> Vec<Sentence> {
    let refused = open.refused.clone().map(|text| Sentence { warning: true, text });
    let shortcuts = Shortcuts::of(cx);
    refused.into_iter().chain(words::clashes(shortcuts.read(cx), open.row, &open.drawn_keys(), side)).collect()
}

fn drawn(sentence: Sentence) -> Div {
    if !sentence.warning {
        return muted(sentence.text);
    }
    let sign = Icon::new(Lucide::TriangleAlert).size(px(14.)).flex_none().text_color(rgb(theme::WARNING));
    div().flex().gap(px(8.)).child(sign).child(div().min_w_0().child(sentence.text))
}

/// A box of an open row, or the field that waits in one's place.
fn field(id: impl Into<ElementId>, border: u32) -> Stateful<Div> {
    div().id(id).h(px(28.)).flex().items_center().px(px(8.)).rounded(px(3.)).border_1().border_color(rgb(border))
}
