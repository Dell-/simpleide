//! The test owner: a view with a closure of rows, a focus of its own and the events it was given.

use std::cell::Cell;

use gpui_kit::{InteractiveElement as _, ParentElement as _, Styled as _};

use super::*;

pub(crate) struct Host {
    menu: Option<Entity<Menu>>,
    outer: gpui_kit::FocusHandle,
    events: Rc<RefCell<Vec<MenuEvent>>>,
    _sub: Option<gpui_kit::Subscription>,
}

impl gpui_kit::Render for Host {
    fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
        gpui_kit::div().size_full().track_focus(&self.outer).children(self.menu.clone())
    }
}

pub(crate) struct Fix {
    window: WindowHandle<Root>,
    host: Entity<Host>,
    rows: Rc<RefCell<Vec<MenuRow>>>,
    answer: Rc<Cell<Outside>>,
    asked: Rc<Cell<usize>>,
}

/// A 1280 x 800 window and the menu opened at `at` by the pointer.
pub(crate) fn menu_at(at: (f32, f32), rows: Vec<MenuRow>, cx: &mut TestAppContext) -> Fix {
    menu_with((1280., 800.), at, Opening::Pointer, rows, cx)
}

pub(crate) fn menu_with(
    window_size: (f32, f32),
    at: (f32, f32),
    opening: Opening,
    rows: Vec<MenuRow>,
    cx: &mut TestAppContext,
) -> Fix {
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut content = None;
    cx.update(theme::init);
    let window = cx.open_window(size(px(window_size.0), px(window_size.1)), |window, cx| {
        let host = cx.new(|cx| Host { menu: None, outer: cx.focus_handle().tab_stop(true), events: events.clone(), _sub: None });
        content = Some(host.clone());
        Root::new(host, window, cx)
    });
    let host = content.unwrap();
    let fix = Fix {
        window,
        host,
        rows: Rc::new(RefCell::new(rows)),
        answer: Rc::new(Cell::new(Outside::Close)),
        asked: Rc::new(Cell::new(0)),
    };
    cx.update_window(fix.window.into(), |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();
    let (rows, answer, asked) = (fix.rows.clone(), fix.answer.clone(), fix.asked.clone());
    cx.update_window(fix.window.into(), |_, window, cx| {
        fix.host.update(cx, |host, cx| {
            window.focus(&host.outer, cx);
            let menu = cx.new(|cx| {
                Menu::new(
                    move |_| rows.borrow().clone(),
                    point(px(at.0), px(at.1)),
                    opening,
                    move |_, _, _| {
                        asked.set(asked.get() + 1);
                        answer.get()
                    },
                    window,
                    cx,
                )
            });
            host._sub = Some(cx.subscribe(&menu, |host, _, event: &MenuEvent, cx| {
                host.events.borrow_mut().push(event.clone());
                host.menu = None;
                cx.notify();
            }));
            host.menu = Some(menu);
            cx.notify();
        })
    })
    .unwrap();
    fix.frame(cx);
    fix
}

impl Fix {
    pub(crate) fn frame(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update_window(self.window.into(), |_, window, cx| window.render_frame(cx)).unwrap();
        }
    }

    /// What each open level shows, level 1 first; empty once the owner dropped the menu.
    pub(crate) fn shown(&self, cx: &mut TestAppContext) -> Vec<Vec<ShownRow>> {
        cx.update(|cx| self.host.read(cx).menu.as_ref().map_or_else(Vec::new, |menu| menu.read(cx).shown(cx)))
    }

    pub(crate) fn labels(&self, level: usize, cx: &mut TestAppContext) -> Vec<String> {
        self.shown(cx)[level].iter().map(|row| row.label.clone()).collect()
    }

    /// The (level, row) of every highlighted row of the whole menu.
    pub(crate) fn highlighted(&self, cx: &mut TestAppContext) -> Vec<(usize, usize)> {
        let shown = self.shown(cx);
        let mut found = Vec::new();
        for (level, rows) in shown.iter().enumerate() {
            for (k, row) in rows.iter().enumerate() {
                if row.highlighted {
                    found.push((level, k));
                }
            }
        }
        found
    }

    pub(crate) fn is_open(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| self.host.read(cx).menu.is_some())
    }

    pub(crate) fn events(&self, cx: &mut TestAppContext) -> Vec<MenuEvent> {
        cx.update(|cx| self.host.read(cx).events.borrow().clone())
    }

    /// The `Used` events only (what else closing also emits is not this test's question).
    pub(crate) fn used(&self, cx: &mut TestAppContext) -> Vec<Vec<usize>> {
        self.events(cx)
            .into_iter()
            .filter_map(|event| match event {
                MenuEvent::Used(path) => Some(path),
                MenuEvent::Closed => None,
            })
            .collect()
    }

    /// How often the menu asked the owner about a press outside every level.
    pub(crate) fn asked(&self) -> usize {
        self.asked.get()
    }

    pub(crate) fn answer_outside(&self, answer: Outside) {
        self.answer.set(answer);
    }

    pub(crate) fn owner_has_focus(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.host.read(cx).outer.is_focused(window)).unwrap()
    }

    /// The owner's rows change between two draws.
    pub(crate) fn set_rows(&self, rows: Vec<MenuRow>, cx: &mut TestAppContext) {
        *self.rows.borrow_mut() = rows;
        cx.update_window(self.window.into(), |_, _, cx| {
            self.host.update(cx, |host, cx| {
                if let Some(menu) = &host.menu {
                    menu.update(cx, |_, cx| cx.notify());
                }
                cx.notify();
            })
        })
        .unwrap();
        self.frame(cx);
    }

    fn pointer(&self, cx: &mut TestAppContext) -> VisualTestContext {
        VisualTestContext::from_window(self.window.into(), cx)
    }

    pub(crate) fn move_to(&self, x: f32, y: f32, cx: &mut TestAppContext) {
        self.pointer(cx).simulate_mouse_move(point(px(x), px(y)), None, Modifiers::default());
        self.frame(cx);
    }

    pub(crate) fn click(&self, x: f32, y: f32, cx: &mut TestAppContext) {
        self.move_to(x, y, cx);
        let at = point(px(x), px(y));
        let mut pointer = self.pointer(cx);
        pointer.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        pointer.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        self.frame(cx);
    }

    /// A press only (the pointer is not moved first).
    pub(crate) fn press(&self, x: f32, y: f32, cx: &mut TestAppContext) {
        let at = point(px(x), px(y));
        self.pointer(cx).simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        self.frame(cx);
    }

    /// The test clock moves on and what it set off runs.
    pub(crate) fn rest(&self, millis: u64, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_millis(millis));
        self.frame(cx);
    }

    pub(crate) fn key(&self, key: &'static str, cx: &mut TestAppContext) {
        let keystroke = Keystroke::parse(key).unwrap();
        let mut pointer = self.pointer(cx);
        pointer.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        pointer.simulate_event(KeyUpEvent { keystroke });
        self.frame(cx);
    }

    pub(crate) fn keys(&self, keys: &[&'static str], cx: &mut TestAppContext) {
        for key in keys {
            self.key(key, cx);
        }
    }

    pub(crate) fn deactivate(&self, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.window.into(), cx).deactivate_window();
        self.frame(cx);
    }
}

/// "Terminal" > "New Window", "Claude" > "Continue", "New": the product's three levels.
pub(crate) fn terminal_rows() -> Vec<MenuRow> {
    vec![MenuRow::new("Terminal").with_children(vec![
        MenuRow::new("New Window"),
        MenuRow::new("Claude").with_children(vec![MenuRow::new("Continue"), MenuRow::new("New")]),
    ])]
}

/// The level-1 click the measured points start from.
pub(crate) const CLICK_AT: (f32, f32) = (70., 116.);
