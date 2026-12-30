//! The terminal: session owner, key adapter and the canvas that paints a `terminal::Frame`.

use std::cell::{Cell, OnceCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use terminal::{HostLink, Key, Modifiers, Palette, Rgb, Session, SessionConfig, SessionEvent, Size, StartError};

mod files;
mod ime;
mod input;
mod menu;
mod mouse;
mod paint;

pub(crate) use files::Files;
pub(crate) use input::typed;
use paint::paint;
#[cfg(feature = "test-support")]
pub use paint::{CursorLook, cursor_look};

use crate::held::{Held, Input};
use crate::window_state::LET_GO_AFTER;

actions!(terminal, [SendTab, SendBackTab, CopySelection, CopyOrInterrupt, PasteClipboard]);

/// The terminal's colours: the dark palette of VS Code's terminal on the window's main colours.
fn terminal_palette() -> Palette {
    const ANSI: [u32; 16] = [
        0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666, 0xf14c4c, 0x23d18b,
        0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xe5e5e5,
    ];
    Palette { ansi: ANSI.map(Rgb::hex), foreground: Rgb::hex(theme::FG), background: Rgb::hex(theme::BG_MAIN) }
}

const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 17.0;
const CUT_LINE_FONT_SIZE: f32 = 13.0;
const FIRST_OUTPUT: Duration = Duration::from_secs(1);

/// Where a key to paint measurement is.
#[derive(Clone, Copy, PartialEq)]
enum Echo {
    Idle,
    WaitingForOutput,
    WaitingForPaint,
}

/// What the last paint learnt, for turning mouse positions into cells.
#[derive(Clone, Copy, Default)]
struct Grid {
    origin: Point<Pixels>,
    cell_width: Pixels,
    cols: usize,
    lines: usize,
    /// Row and column of the cell where the next text goes.
    caret: Option<(usize, usize)>,
}

impl Grid {
    /// The cell under a window position, clamped to the grid.
    fn cell_at(&self, position: Point<Pixels>) -> (usize, usize) {
        let col = ((position.x - self.origin.x) / self.cell_width.max(px(1.))).max(0.) as usize;
        let row = ((position.y - self.origin.y) / px(LINE_HEIGHT)).max(0.) as usize;
        (row.min(self.lines.saturating_sub(1)), col.min(self.cols.saturating_sub(1)))
    }
}

pub enum Ended {
    /// `exit`, Ctrl+D, a kill.
    ByItself,
    HostLost,
    Taken,
}

/// A program named the terminal's window.
pub(crate) struct Titled(pub(crate) String);

/// The user pressed into the terminal. The focus alone does not tell it: a menu can have it before the next draw.
pub(crate) struct Pressed;

pub struct TerminalView {
    session: Rc<Session>,
    hosted: bool,
    told_to_end: Cell<bool>,
    waited_since: Cell<Option<Instant>>,
    focus: FocusHandle,
    grid: Rc<Cell<Grid>>,
    font: Rc<OnceCell<Font>>,
    echo: Rc<Cell<Echo>>,
    /// The cell a mouse drag started in, while the left button is down.
    drag_from: Option<(usize, usize)>,
    /// The cell the last mouse motion was reported for: a program hears of motion only when the cell changes.
    last_motion: Option<(usize, usize)>,
    /// The button whose press went to the program: only that button's release is reported, wherever it comes up.
    reported_press: Option<MouseButton>,
    /// The part of a line the wheel or touchpad has moved but not yet scrolled.
    scroll_carry: f32,
    files: Files,
    /// The file name under the pointer.
    pointed: Option<files::Pointed>,
    /// The disk is asked for a file name.
    looking: bool,
    /// The questions to the disk nobody waits for any more.
    unanswered: terminal::Unanswered,
    /// The left press on a file name, until it is a click or a drag.
    held: Option<files::Held>,
    menu: Option<menu::OpenMenu>,
    /// Text that is not complete yet: the shell gets nothing of it before it is.
    composed: SharedString,
    /// What waits for the shell's first output.
    typeahead: Held,
    /// Ends the drag when the window loses the focus: the release may go to another program.
    _deactivation: Option<Subscription>,
    _events: Task<()>,
}

/// A started shell and its events, before the view that shows it exists.
pub(crate) struct Started {
    session: Session,
    hosted: bool,
    /// The shell ran before: it is not to be waited for.
    attached: bool,
    events: UnboundedReceiver<SessionEvent>,
}

impl Started {
    /// The bytes of kept output that were replayed, and whether the host had dropped older ones.
    pub(crate) fn replayed(&self) -> (usize, bool) {
        (self.session.replayed_bytes(), self.session.log_cut())
    }

    /// Ends a shell that no tab will show; the answer asks whether it is gone.
    pub(crate) fn end(self) -> terminal::Gone {
        let let_go_at = self.hosted.then(|| Instant::now() + LET_GO_AFTER);
        let gone = self.session.into_gone();
        Box::new(move || gone() || let_go_at.is_some_and(|at| Instant::now() >= at))
    }
}

/// Starts `shell` in `folder`: in `host` by `deadline`, else as the app's own child.
pub(crate) fn start(
    shell: String,
    folder: PathBuf,
    env: Vec<(String, String)>,
    host: Option<Arc<HostLink>>,
    deadline: Option<Instant>,
) -> Result<Started, StartError> {
    let hosted = host.is_some();
    let (tx, events) = unbounded();
    let config = SessionConfig {
        shell,
        folder,
        size: Size { cols: 80, lines: 24, cell_width: 8, cell_height: LINE_HEIGHT as u16 },
        palette: terminal_palette(),
        host,
        env,
        deadline,
    };
    let session = Session::start(config, move |event| {
        // The receiver is gone only when the view is.
        let _ = tx.unbounded_send(event);
    })?;
    Ok(Started { session, hosted, attached: false, events })
}

/// The shell that `link` lists as `session`, with its screen and its titles, by `deadline`.
pub(crate) fn attach(link: &Arc<HostLink>, session: u32, deadline: Instant) -> std::io::Result<Started> {
    let (tx, events) = unbounded();
    let session = Session::attach(link, session, terminal_palette(), deadline, move |event| {
        // The receiver is gone only when the view is.
        let _ = tx.unbounded_send(event);
    })?;
    Ok(Started { session, hosted: true, attached: true, events })
}

impl TerminalView {
    /// `held` is sent to an attached shell at once. A new one gets it once it has written something, or after
    /// `FIRST_OUTPUT` without it: typed before the prompt, it would be shown twice.
    pub(crate) fn new(started: Started, files: Files, focus: FocusHandle, held: Held, cx: &mut Context<Self>) -> Self {
        let Started { session, hosted, attached, events: mut rx } = started;
        // The kept output's name makes no event. Read before the task runs, so that a newer one from the shell wins.
        let kept_title = attached.then(|| SessionEvent::Title(session.title().to_owned()));
        let task = cx.spawn(async move |this, cx| {
            if let Some(kept) = kept_title {
                // The view may be gone.
                let _ = this.update(cx, |this, cx| this.on_events(&[kept], cx));
            }
            while let Some(first) = rx.next().await {
                // Everything queued so far is one update, one repaint.
                let mut batch = vec![first];
                while let Ok(event) = rx.try_recv() {
                    batch.push(event);
                }
                let alive = this.update(cx, |this, cx| this.on_events(&batch, cx));
                if alive.is_err() {
                    break;
                }
            }
        });
        if held.holds() && !attached {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FIRST_OUTPUT).await;
                // The view may be gone.
                let _ = this.update(cx, |this, _| this.send_held());
            })
            .detach();
        }
        let mut view = Self {
            session: Rc::new(session),
            hosted,
            told_to_end: Cell::new(false),
            waited_since: Cell::new(None),
            focus,
            grid: Rc::default(),
            font: Rc::default(),
            echo: Rc::new(Cell::new(Echo::Idle)),
            drag_from: None,
            scroll_carry: 0.,
            last_motion: None,
            reported_press: None,
            files,
            pointed: None,
            looking: false,
            unanswered: terminal::Unanswered::default(),
            held: None,
            menu: None,
            composed: SharedString::default(),
            typeahead: held,
            _deactivation: None,
            _events: task,
        };
        if attached {
            view.send_held();
        }
        view
    }

    #[cfg(feature = "test-support")]
    pub fn selection(&self) -> Option<String> {
        self.session.selection_text()
    }

    /// The rows of the open context menu, none while it is closed.
    #[cfg(feature = "test-support")]
    pub fn menu_shown(&self, cx: &App) -> Option<Vec<theme::menu::ShownRow>> {
        self.menu.as_ref().map(|open| open.menu.read(cx).shown(cx).swap_remove(0))
    }

    /// The visible screen as text, one run per line.
    #[cfg(feature = "test-support")]
    pub fn text(&self) -> String {
        let frame = self.session.frame();
        frame.text.iter().map(|run| run.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    pub(crate) fn session(&self) -> &Session {
        &self.session
    }

    /// Ends the shell and its programs without waiting.
    pub fn end(&self) {
        self.told_to_end.set(true);
        self.session.end();
    }

    /// A shell of the host that was told to end: it may still hold the link to the host. Whether it has gone is not
    /// asked here.
    pub(crate) fn awaits_release(&self) -> bool {
        self.hosted && self.told_to_end.get()
    }

    /// How long ago the first call was.
    pub(crate) fn time_since_first_look(&self, now: Instant) -> Duration {
        let since = self.waited_since.get().unwrap_or(now);
        self.waited_since.set(Some(since));
        now - since
    }

    pub(crate) fn shell_pid(&self) -> Option<u32> {
        self.session.shell_pid()
    }

    /// Asks which program holds the terminal, from any thread.
    pub fn foreground_probe(&self) -> terminal::ForegroundProbe {
        self.session.foreground_probe()
    }

    /// The shell and its programs are gone.
    pub fn is_gone(&self) -> bool {
        self.session.is_gone()
    }

    /// Waits up to `limit` for the ended shell to go, then kills what is left.
    pub fn end_blocking(&self, limit: Duration) {
        self.session.end_blocking(limit);
    }

    pub(crate) fn reader(&self) -> terminal::TextReader {
        self.session.reader()
    }

    fn on_events(&mut self, events: &[SessionEvent], cx: &mut Context<Self>) {
        if events.contains(&SessionEvent::Output) {
            self.session.follow_scrollback();
            self.send_held();
        }
        // Only the last of a batch is still true.
        let title = events.iter().rev().find_map(|event| match event {
            SessionEvent::Title(title) => Some(title.clone()),
            _ => None,
        });
        if let Some(title) = title {
            cx.emit(Titled(title));
        }
        if events.contains(&SessionEvent::Exited) {
            // The host stays while the window is attached, so a shell that ends by itself leaves the link whole.
            cx.emit(if self.session.taken() {
                Ended::Taken
            } else if self.session.host_lost() {
                Ended::HostLost
            } else {
                Ended::ByItself
            });
        }
        if self.echo.get() == Echo::WaitingForOutput {
            contract::probe::stamp("echo", cx);
            self.echo.set(Echo::WaitingForPaint);
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(scroll) = input::scroll_of(&event.keystroke) {
            self.session.scroll(scroll);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let Some(Input::Key(key, mods)) = typed(&event.keystroke) else { return };
        cx.stop_propagation();
        let scrolled_back = self.session.scrolled_back();
        if self.send(key, mods) {
            contract::probe::stamp("key", cx);
            self.echo.set(Echo::WaitingForOutput);
            // The shell's output repaints; only the jump back to the bottom is a change of its own.
            if scrolled_back {
                self.scroll_carry = 0.;
                cx.notify();
            }
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.session.selection_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// The selection goes with the copy, so the same key then interrupts. With none the key goes on to `on_key`.
    fn copy_or_interrupt(&mut self, cx: &mut Context<Self>) {
        if self.session.selection_text().is_none_or(|text| text.is_empty()) {
            return cx.propagate();
        }
        self.copy(cx);
        self.session.select_clear();
        cx.notify();
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.paste_text(&text, cx);
        }
    }
}

/// A key press as `terminal::Key`; `None` for keys that send nothing (modifiers alone).
fn to_key(keystroke: &Keystroke) -> Option<Key> {
    let m = keystroke.modifiers;
    let key = match keystroke.key.as_str() {
        "enter" => Key::Enter,
        "backspace" => Key::Backspace,
        "tab" => Key::Tab,
        "escape" => Key::Escape,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "insert" => Key::Insert,
        "delete" => Key::Delete,
        "space" if m.control => Key::Char(' '),
        name if name.len() > 1 && name.starts_with('f') => Key::F(name[1..].parse().ok()?),
        name if m.control => Key::Char(name.chars().next().filter(|_| name.chars().count() == 1)?),
        _ => Key::Text(keystroke.key_char.clone()?),
    };
    Some(key)
}

/// The row above the first kept line of a scrollback that lost older output.
fn cut_line() -> impl IntoElement {
    div()
        .id("terminal-cut-line")
        .test_support()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(px(LINE_HEIGHT))
        .whitespace_nowrap()
        .overflow_hidden()
        .text_size(px(CUT_LINE_FONT_SIZE))
        .line_height(px(LINE_HEIGHT))
        .text_color(rgb(theme::FG_MUTED))
        .child("Earlier output was not kept.")
}

impl EventEmitter<Ended> for TerminalView {}

impl EventEmitter<Pressed> for TerminalView {}
impl EventEmitter<Titled> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.session.clone();
        let grid = self.grid.clone();
        let echo = self.echo.clone();
        let focused = self.focus.is_focused(window);
        let font = self.font.clone();
        let (view, focus, composed) = (cx.entity(), self.focus.clone(), self.composed.clone());
        // Painted by an element of its own: the canvas moves its rows down by it.
        let cut_line = self.session.cut_line_shown().then(cut_line);
        let held = (self.reported_press.is_some() || self.held.is_some()).then(|| cx.entity().downgrade());
        let terminal = div()
            .id("terminal")
            .key_context("Terminal")
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(theme::BG_MAIN))
            .when(self.points_at_a_file(), |terminal| terminal.cursor_pointer())
            .on_key_down(cx.listener(Self::on_key))
            .on_action(cx.listener(|this, _: &SendTab, _, _| {
                this.send(Key::Tab, Modifiers::default());
            }))
            .on_action(cx.listener(|this, _: &SendBackTab, _, _| {
                this.send(Key::Tab, Modifiers { shift: true, ..Modifiers::default() });
            }))
            .on_action(cx.listener(|this, _: &CopySelection, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &CopyOrInterrupt, _, cx| this.copy_or_interrupt(cx)))
            .on_action(cx.listener(|this, _: &PasteClipboard, _, cx| this.paste(cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_mouse_up))
            // The drag belongs to the press's terminal: a release elsewhere or a press elsewhere ends it.
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_down_out(cx.listener(|this, _, _, _| this.drag_from = None))
            .on_scroll(cx.listener(|this, event, _, cx| this.on_scroll(event, cx)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        // A drag the program has the mouse for goes on outside the terminal (xterm, VTE).
                        if let Some(held) = held {
                            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                                if phase == DispatchPhase::Bubble {
                                    held.update(cx, |this, cx| this.on_mouse_move(event, window, cx)).ok();
                                }
                            });
                        }
                        paint(bounds, &session, &grid, &font, focused, window, cx);
                        if let Some(font) = font.get() {
                            ime::paint_composed(composed, grid.get(), font.clone(), window, cx);
                        }
                        window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx);
                        if echo.get() == Echo::WaitingForPaint {
                            echo.set(Echo::Idle);
                            contract::probe::stamp("paint_end", cx);
                        }
                    },
                )
                .size_full(),
            )
            .children(cut_line);
        // The menu stands beside the terminal, not inside it: its keys and clicks never pass the terminal's handlers.
        div().size_full().child(terminal).children(self.menu.as_ref().map(|open| open.menu.clone()))
    }
}
