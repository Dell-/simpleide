//! The button at the title bar's right end and the box under it: the switch, how an agent is connected, who is.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::OnceLock;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::AgentsWindow;

const WIDTH: f32 = 380.;
const BELOW_BUTTON: f32 = 4.;

pub(crate) struct AgentsView {
    window: Weak<AgentsWindow>,
    open: bool,
    focus: FocusHandle,
    /// The focus before the box opened, given back when it closes.
    before: Option<FocusHandle>,
    button: Rc<Cell<Bounds<Pixels>>>,
}

pub(crate) fn make(window: &Rc<AgentsWindow>, cx: &mut App) -> AnyView {
    program();
    let view = cx.new(|cx| AgentsView {
        window: Rc::downgrade(window),
        open: false,
        focus: cx.focus_handle(),
        before: None,
        button: Rc::default(),
    });
    window.view.replace(Some(view.downgrade()));
    view.into()
}

/// The running program, by a path that an update leaves valid: read before one can replace the file and change its
/// name.
fn program() -> &'static PathBuf {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        std::env::current_exe().map_or_else(|_| "simple-ide".into(), |program| update::lasting_path(&program))
    })
}

/// The commands that connect an agent, once for all projects.
fn commands() -> [(&'static str, &'static str, String); 2] {
    let program = agent_link::quoted(&program().to_string_lossy());
    [
        ("copy-claude", "Claude Code", format!("claude mcp add --scope user simple-ide -- {program} mcp")),
        ("copy-codex", "Codex", format!("codex mcp add simple-ide -- {program} mcp")),
    ]
}

impl AgentsView {
    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            return self.close(window, cx);
        }
        self.open = true;
        let close = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.close(window, cx);
            true
        };
        theme::menu::closes_with_the_menus(cx.weak_entity(), close, window, cx);
        if let Some(agents) = self.window.upgrade() {
            agents.refresh(cx);
        }
        self.before = window.focused(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        if let Some(before) = self.before.take() {
            window.focus(&before, cx);
        }
        cx.notify();
    }

    fn overlay(&self, on: bool, names: &[String], window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let muted = |text: String| div().text_color(rgb(theme::FG_MUTED)).child(text);
        let connected =
            if names.is_empty() { "No agent is connected.".into() } else { format!("Connected: {}", names.join(", ")) };
        let head = h_flex()
            .justify_between()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Agent tools"))
            .child(Switch::new("agent-tools-switch").checked(on).accessibility_label("Agent tools").on_change(
                cx.listener(|this, on: &bool, _, cx| {
                    if let Some(window) = this.window.upgrade() {
                        window.run(Some(*on), cx);
                    }
                }),
            ));
        let connect = commands().map(|(id, agent, command)| {
            let copied = command.clone();
            let copy = Button::new(id).secondary().label("Copy").h(px(24.)).on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
            });
            let line = div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap();
            let line = line.font(theme::mono_font(window)).text_size(px(12.)).child(command);
            v_flex().gap(px(2.)).child(agent).child(h_flex().gap(px(8.)).child(line).child(copy))
        });
        let body = v_flex()
            .id("agent-tools-box")
            .test_support()
            .track_focus(&self.focus)
            .w(px(WIDTH))
            .p(px(12.))
            .gap(px(8.))
            .bg(rgb(theme::WIDGET_BG))
            .border_1()
            .border_color(rgb(theme::WIDGET_BORDER))
            .rounded(px(4.))
            .shadow_lg()
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(rgb(theme::FG))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close(window, cx);
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close(window, cx)))
            .child(head)
            .child(muted(
                "Claude Code, Codex and other agents can see the open file and show you files in this window.".into(),
            ))
            .when(on, |body| {
                body.child(muted("Connect an agent once, then start it in this folder:".into()))
                    .children(connect)
                    .child(muted(connected))
            });
        let button = self.button.get();
        let viewport = window.viewport_size();
        // A click beside the box only closes it.
        let backdrop = anchored()
            .position(point(px(0.), px(0.)))
            .anchor(Anchor::TopLeft)
            .child(div().w(viewport.width).h(viewport.height).occlude());
        let popup = anchored()
            .position(point(button.right(), button.bottom() + px(BELOW_BUTTON)))
            .anchor(Anchor::TopRight)
            .snap_to_window_with_margin(px(8.))
            .child(body);
        div().absolute().top_0().left_0().child(deferred(backdrop)).child(deferred(popup))
    }
}

impl Render for AgentsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let agents = self.window.upgrade();
        let on = agents.as_ref().is_some_and(|agents| agents.is_on());
        let names: Vec<String> =
            agents.map(|agents| agents.clients.borrow().values().cloned().collect()).unwrap_or_default();
        let has_folder = self.window.upgrade().is_some_and(|agents| agents.place.borrow().is_some());
        let colour = if on { theme::ICON } else { theme::ICON_INACTIVE };
        let tooltip = match (on, names.is_empty()) {
            (false, _) => "Agent tools: off".to_string(),
            (true, true) => "Agent tools: on".to_string(),
            (true, false) => format!("Agent tools: {}", names.join(", ")),
        };
        let bounds = self.button.clone();
        let button = div()
            .relative()
            .child(
                Button::new("agent-tools")
                    .ghost()
                    .icon(Icon::new(IconName::Bot).text_color(rgb(colour)))
                    .tooltip(tooltip)
                    .h(px(22.))
                    .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx))),
            )
            .when(!names.is_empty(), |button| {
                let dot = div().id("agent-connected").test_support().absolute().top(px(2.)).right(px(2.));
                button.child(dot.size(px(6.)).rounded_full().bg(rgb(theme::ACCENT)))
            })
            .child(canvas(move |at, _, _| bounds.set(at), |_, _, _, _| {}).absolute().top_0().left_0().size_full());
        let overlay = (self.open && has_folder).then(|| self.overlay(on, &names, window, cx));
        h_flex()
            .h_full()
            .flex_none()
            .px(px(4.))
            // The title bar would take the press for a drag.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .when(has_folder, |row| row.child(button))
            .children(overlay)
    }
}
