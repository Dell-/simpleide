//! Which open file the user works with, and what is selected in it, for the parts that listen (`ShownFile`).

use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use contract::{Ports, WindowParts};
use editor_points::{Listener, Shown, ShownFile, ShownState, TextMenu, TextMenuEntry};
use gpui_kit::{App, EntityId, FocusHandle, Task, WeakEntity, Window};

use crate::image_item::ImageView;
use crate::text_item::TextView;

/// How long a selection rests before it is told: a drag changes it with every frame.
const REST: Duration = Duration::from_millis(100);

#[derive(Clone)]
pub(crate) enum Source {
    Text(WeakEntity<TextView>),
    Image(WeakEntity<ImageView>),
}

impl Source {
    fn id(&self) -> EntityId {
        match self {
            Self::Text(view) => view.entity_id(),
            Self::Image(view) => view.entity_id(),
        }
    }

    fn look(&self, cx: &App) -> Option<(PathBuf, Option<Range<usize>>)> {
        match self {
            Self::Text(view) => view.upgrade().map(|view| (view.read(cx).path(), view.read(cx).selected(cx))),
            Self::Image(view) => view.upgrade().map(|view| (view.read(cx).path(), None)),
        }
    }

    fn shown(&self, focused: bool, cx: &App) -> Option<Shown> {
        let (path, _) = self.look(cx)?;
        let selection = match self {
            Self::Text(view) => view.upgrade()?.read(cx).selection(cx),
            Self::Image(_) => None,
        };
        Some(Shown { path, selection, focused })
    }
}

/// What tells one `ShownState` from the next without a copy of the selected text.
#[derive(Default, PartialEq)]
enum Look {
    #[default]
    Nothing,
    /// The path, the selected range and whether the view holds the focus.
    OnScreen(PathBuf, Option<Range<usize>>, bool),
    Hidden(PathBuf),
}

/// Lives while its view is drawn in every frame: a hidden view is not drawn, so nothing else tells that it has gone.
struct OnScreen;

/// One per window. The views report each draw of theirs; after the draw the one the user works with is known.
#[derive(Default)]
pub(crate) struct Showing {
    listeners: OnceCell<Vec<Listener>>,
    /// What other parts add to the menu of a text.
    entries: OnceCell<Vec<TextMenuEntry>>,
    /// The views drawn since the last `settle`, and whether each holds the focus.
    drawn: RefCell<Vec<(Source, bool, WeakEntity<OnScreen>)>>,
    settling: Cell<bool>,
    /// The views of the last draw.
    before: RefCell<Vec<EntityId>>,
    current: RefCell<Option<Source>>,
    told: RefCell<Look>,
    /// The current view was drawn in the last draw that had it to choose; `current` outlives the hiding.
    on_screen: Cell<bool>,
    /// The current view held the focus in the last draw.
    focused: Cell<bool>,
    resting: RefCell<Option<Task<()>>>,
}

impl Showing {
    pub(crate) fn listen(&self, parts: &WindowParts, ports: &Ports) {
        self.listeners
            .get_or_init(|| ports.contributions.of::<ShownFile>().iter().map(|make| make(parts, ports)).collect());
        self.entries.get_or_init(|| ports.contributions.of::<TextMenu>().iter().map(|make| make(parts)).collect());
    }

    pub(crate) fn entries(&self) -> &[TextMenuEntry] {
        self.entries.get().map_or(&[], Vec::as_slice)
    }

    /// The keyboard is in a file on screen: nothing may come in its place unasked.
    pub(crate) fn has_keys(&self) -> bool {
        self.on_screen.get() && self.focused.get()
    }

    fn is_idle(&self) -> bool {
        self.listeners.get().is_none_or(Vec::is_empty)
    }

    /// `source`, whose handle is `focus`, is being drawn.
    pub(crate) fn drawn(self: &Rc<Self>, source: Source, focus: &FocusHandle, window: &mut Window, cx: &mut App) {
        if self.is_idle() {
            return;
        }
        let (this, id) = (Rc::downgrade(self), source.id());
        let on_screen = window.use_keyed_state(("on-screen", id), cx, |_, cx| {
            let gone = move |_: &mut OnScreen, cx: &mut App| {
                if let Some(this) = this.upgrade() {
                    this.left(id, cx);
                }
            };
            cx.on_release(gone).detach();
            OnScreen
        });
        self.drawn.borrow_mut().push((source, focus.contains_focused(window, cx), on_screen.downgrade()));
        if !self.settling.replace(true) {
            let this = self.clone();
            cx.defer(move |cx| this.settle(cx));
        }
    }

    /// The draw ended. The view with the focus is the current one; else one that came to the screen just now (a preview,
    /// which takes no focus); else the current one stays while it is on screen.
    fn settle(self: &Rc<Self>, cx: &mut App) {
        self.settling.set(false);
        let mut drawn = self.drawn.take();
        // Two draws can come before this, and the second one may have left the view out.
        drawn.retain(|(.., on_screen)| on_screen.upgrade().is_some());
        let before = self.before.replace(drawn.iter().map(|(source, ..)| source.id()).collect());
        let current = self.current.borrow().as_ref().map(Source::id);
        let chosen = drawn
            .iter()
            .find(|(_, focused, _)| *focused)
            .or_else(|| drawn.iter().find(|(source, ..)| !before.contains(&source.id())))
            .or_else(|| drawn.iter().find(|(source, ..)| Some(source.id()) == current))
            .or(drawn.first());
        if let Some((source, focused, _)) = chosen {
            self.on_screen.set(true);
            self.focused.set(*focused);
            *self.current.borrow_mut() = Some(source.clone());
        }
        self.follow(cx);
    }

    fn is_current(&self, id: EntityId) -> bool {
        self.current.borrow().as_ref().is_some_and(|source| source.id() == id)
    }

    /// The view `id` is on screen no more: closed, hidden or behind another tab. It comes before the `settle` of the draw
    /// that left the view out.
    fn left(self: &Rc<Self>, id: EntityId, cx: &mut App) {
        if self.is_current(id) {
            self.on_screen.set(false);
            self.focused.set(false);
            self.follow(cx);
        }
    }

    /// The view `id` is no more. A tab closed while its panel is hidden has no `left` to come.
    pub(crate) fn gone(self: &Rc<Self>, id: EntityId, cx: &mut App) {
        if self.is_current(id) {
            self.current.take();
            self.on_screen.set(false);
            self.focused.set(false);
            self.follow(cx);
        }
    }

    /// A view moved to another path: with none of them drawn, no draw would tell it.
    pub(crate) fn moved(self: &Rc<Self>, cx: &mut App) {
        // Deferred: telling reads the view, which the caller holds.
        let this = self.clone();
        cx.defer(move |cx| this.follow(cx));
    }

    fn look(&self, cx: &App) -> Look {
        let Some((path, selected)) = self.current.borrow().as_ref().and_then(|source| source.look(cx)) else {
            return Look::Nothing;
        };
        if self.on_screen.get() { Look::OnScreen(path, selected, self.focused.get()) } else { Look::Hidden(path) }
    }

    fn state(&self, cx: &App) -> ShownState {
        let current = self.current.borrow();
        let Some(source) = current.as_ref() else { return ShownState::Nothing };
        let state = if self.on_screen.get() {
            source.shown(self.focused.get(), cx).map(ShownState::OnScreen)
        } else {
            source.look(cx).map(|(path, _)| ShownState::Hidden(path))
        };
        state.unwrap_or(ShownState::Nothing)
    }

    /// Tells the listeners once a change has come to rest.
    fn follow(self: &Rc<Self>, cx: &mut App) {
        let look = self.look(cx);
        if self.is_idle() || *self.told.borrow() == look {
            return;
        }
        *self.told.borrow_mut() = look;
        let this = Rc::downgrade(self);
        let resting = cx.spawn(async move |cx| {
            cx.background_executor().timer(REST).await;
            cx.update(|cx| {
                let Some(this) = this.upgrade() else { return };
                let state = this.state(cx);
                for listener in this.listeners.get().into_iter().flatten() {
                    listener(&state, cx);
                }
            });
        });
        self.resting.replace(Some(resting));
    }
}
