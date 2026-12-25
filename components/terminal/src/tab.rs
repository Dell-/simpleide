//! What one terminal tab shows: the wait for its shell, the shell's view, or why it has none.

pub(crate) mod control;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use contract::points::{BusyProbe, Running};
use contract::{BoundDispatch, TerminalReader};
use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use terminal::{Key, Modifiers, Ticket};

use crate::held::{Held, Input};
use crate::names::Names;
use crate::start_failed::Failure;
use crate::view::{
    self, CopySelection, Ended, Files, PasteClipboard, Pressed, SendBackTab, SendTab, Started, TerminalView, Titled,
};
use crate::window_host::HostStarts;

/// A shell that is there sooner than this shows no spinner.
const SPINNER_AFTER: Duration = Duration::from_millis(200);
const SPINNER_SIZE: f32 = 24.;

pub(crate) type Label = Rc<RefCell<Names>>;
pub(crate) type Answer = Ticket<Result<Started, Failure>>;

pub(crate) struct Asked {
    pub(crate) answer: Answer,
    /// What bounds the tab's wait; none for a shell that needs no host.
    pub(crate) limit: Option<HostStarts>,
    pub(crate) files: Files,
}

pub(crate) enum TabEvent {
    Started(Entity<TerminalView>),
    Failed(Failure),
    /// The session in it has another name now, or none.
    Named,
    /// The user made an agent's terminal their own.
    Kept,
    /// The shell ended by itself.
    Ended,
    /// The shell went with its host or was taken over: the tab stays without it.
    Left(Entity<TerminalView>),
}

pub struct TerminalTab {
    /// The tab's names; the user's comes from the item, without a context.
    label: Label,
    /// One for the tab's whole life, so the focus stays when the content changes.
    focus: FocusHandle,
    state: State,
    /// None for a terminal the user has for themselves.
    control: Option<control::Control>,
    /// Has the focus after the user gave the terminal back to the agent: keys go nowhere.
    beside: FocusHandle,
}

enum State {
    Starting(Starting),
    Shell { view: Entity<TerminalView>, _events: [Subscription; 3] },
    NoShell(Without),
}

#[derive(Clone, Copy)]
enum Without {
    NotStarted,
    HostLost,
    Taken,
}

struct Starting {
    held: Held,
    spins: bool,
    /// Dropping it drops the ticket, which cancels the request.
    _answer: Task<()>,
    _spinner: Task<()>,
    /// The tab keeps the limit itself: a start that hangs outside the link's waits never answers. It does not run while
    /// the window's host is being started.
    _limit: Option<Task<()>>,
}

impl TerminalTab {
    pub(crate) fn new(label: Label, asked: Asked, cx: &mut Context<Self>) -> Self {
        let state = Self::starting(asked, cx);
        Self { label, focus: cx.focus_handle(), state, control: None, beside: cx.focus_handle() }
    }

    /// Ends what the tab has and waits for another shell, which is the user's; what was held is dropped.
    pub(crate) fn restart(&mut self, asked: Asked, cx: &mut Context<Self>) {
        self.close(cx);
        self.control = None;
        self.state = Self::starting(asked, cx);
        cx.emit(TabEvent::Named);
        cx.notify();
    }

    fn starting(Asked { answer, limit, files }: Asked, cx: &mut Context<Self>) -> State {
        let _answer = cx.spawn(async move |this, cx| {
            let answer = answer.await;
            // The tab may be gone: the answer is dropped, which ends its shell.
            let _ = this.update(cx, |this, cx| this.answered(answer, files, cx));
        });
        let _spinner = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SPINNER_AFTER).await;
            let _ = this.update(cx, |this, cx| {
                if let State::Starting(starting) = &mut this.state {
                    starting.spins = true;
                    cx.notify();
                }
            });
        });
        let _limit = limit.map(|starts| {
            cx.spawn(async move |this, cx| {
                starts.limit_passed(cx.background_executor()).await;
                let _ = this.update(cx, |this, cx| this.failed(Failure::NotStarted, cx));
            })
        });
        State::Starting(Starting { held: Held::default(), spins: false, _answer, _spinner, _limit })
    }

    fn answered(&mut self, answer: Result<Started, Failure>, files: Files, cx: &mut Context<Self>) {
        let started = match answer {
            Ok(started) => started,
            Err(failure) => return self.failed(failure, cx),
        };
        let waiting = std::mem::replace(&mut self.state, State::NoShell(Without::NotStarted));
        let State::Starting(starting) = waiting else { return };
        let focus = self.focus.clone();
        let view = cx.new(|cx| TerminalView::new(started, files, focus, starting.held, cx));
        let _events = [
            cx.subscribe(&view, |this, view, ended: &Ended, cx| match ended {
                Ended::ByItself => cx.emit(TabEvent::Ended),
                Ended::HostLost => this.left(view, Without::HostLost, cx),
                Ended::Taken => this.left(view, Without::Taken, cx),
            }),
            cx.subscribe(&view, |this, _, _: &Pressed, cx| this.take(cx)),
            cx.subscribe(&view, |this, _, Titled(title), cx| this.name_session(terminal::session_name(title), cx)),
        ];
        cx.emit(TabEvent::Started(view.clone()));
        self.state = State::Shell { view, _events };
        cx.notify();
    }

    /// Gives up the wait: the ticket goes with it, so a shell that still comes is ended.
    fn failed(&mut self, failure: Failure, cx: &mut Context<Self>) {
        if !self.is_starting() {
            return;
        }
        self.state = State::NoShell(Without::NotStarted);
        cx.emit(TabEvent::Failed(failure));
        cx.notify();
    }

    fn name_session(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        // Claude Code writes its title again and again while it works.
        if self.label.borrow().session != name {
            self.label.borrow_mut().session = name;
            cx.emit(TabEvent::Named);
            cx.notify();
        }
    }

    fn left(&mut self, view: Entity<TerminalView>, why: Without, cx: &mut Context<Self>) {
        self.name_session(None, cx);
        self.state = State::NoShell(why);
        cx.emit(TabEvent::Left(view));
        cx.notify();
    }

    /// Ends the shell, or gives up the one that is waited for.
    pub(crate) fn close(&mut self, cx: &mut App) {
        if let State::Shell { view, .. } = &self.state {
            view.read(cx).end();
        }
        self.state = State::NoShell(Without::NotStarted);
        self.label.borrow_mut().session = None;
    }

    pub(crate) fn is_starting(&self) -> bool {
        matches!(self.state, State::Starting(_))
    }

    pub(crate) fn has_no_shell(&self) -> bool {
        matches!(self.state, State::NoShell(_))
    }

    pub(crate) fn spins(&self) -> bool {
        matches!(&self.state, State::Starting(starting) if starting.spins)
    }

    /// `line` and Enter go to the shell that is waited for, before what is typed meanwhile.
    pub(crate) fn type_first(&mut self, line: String, grant: BoundDispatch) {
        if let State::Starting(starting) = &mut self.state {
            starting.held.first = Some((line, grant));
        }
    }

    /// Another part pastes, as the user would; false when nothing more is taken.
    pub(crate) fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        match &mut self.state {
            State::Starting(starting) => starting.held.push(Input::Paste(text.into())),
            State::Shell { view, .. } => view.update(cx, |view, cx| view.paste_text(text, cx)),
            State::NoShell(_) => false,
        }
    }

    pub(crate) fn press_enter(&mut self, cx: &mut Context<Self>) -> bool {
        match &mut self.state {
            State::Starting(starting) => starting.held.push(Input::Key(Key::Enter, Modifiers::default())),
            State::Shell { view, .. } => view.update(cx, |view, cx| view.press_enter(cx)),
            State::NoShell(_) => false,
        }
    }

    /// The last `lines` of the screen, none of a shell that is not there yet.
    pub(crate) fn reader(&self, lines: usize, cx: &App) -> Option<TerminalReader> {
        match &self.state {
            State::Starting(_) => Some(Box::new(String::new)),
            State::Shell { view, .. } => {
                let reader = view.read(cx).reader();
                Some(Box::new(move || reader.last_lines(lines)))
            }
            State::NoShell(_) => None,
        }
    }

    /// What runs in the terminal. A shell that is not there yet is not idle: a wait for it would end at once.
    pub(crate) fn running(&self, cx: &App) -> Option<BusyProbe> {
        match &self.state {
            State::Starting(_) => Some(Box::new(|| Running::Unknown)),
            _ => self.busy_probe(cx),
        }
    }

    pub(crate) fn shell_pid(&self, cx: &App) -> Option<u32> {
        let State::Shell { view, .. } = &self.state else { return None };
        view.read(cx).shell_pid()
    }

    /// Only a shell holds programs.
    pub(crate) fn busy_probe(&self, cx: &App) -> Option<BusyProbe> {
        let State::Shell { view, .. } = &self.state else { return None };
        let probe = view.read(cx).foreground_probe();
        Some(Box::new(move || running_of(probe.running())))
    }

    fn hold(&mut self, input: Input) {
        if let State::Starting(starting) = &mut self.state {
            starting.held.push(input);
        }
    }

    fn waiting(&self, spins: bool, cx: &mut Context<Self>) -> AnyElement {
        let spinner = || {
            let spinner = Spinner::new()
                .icon(IconName::LoaderCircle)
                .color(rgb(theme::FG_MUTED).into())
                .ease(linear)
                .with_size(px(SPINNER_SIZE));
            div().id("terminal-spinner").test_support().child(spinner)
        };
        div()
            .id("terminal-waiting")
            .test_support()
            .key_context("Terminal")
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(theme::BG_MAIN))
            .flex()
            .items_center()
            .justify_center()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if let Some(input) = view::typed(&event.keystroke) {
                    this.hold(input);
                    cx.stop_propagation();
                }
            }))
            // Unhandled, the copy key would fall to `on_key_down` and reach the shell as Ctrl+C.
            .on_action(|_: &CopySelection, _, _| {})
            .on_action(cx.listener(|this, _: &SendTab, _, _| this.hold(Input::Key(Key::Tab, Modifiers::default()))))
            .on_action(cx.listener(|this, _: &SendBackTab, _, _| {
                this.hold(Input::Key(Key::Tab, Modifiers { shift: true, ..Modifiers::default() }))
            }))
            .on_action(cx.listener(|this, _: &PasteClipboard, _, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    this.hold(Input::Paste(text));
                }
            }))
            .when(spins, |area| area.child(spinner()))
            .into_any_element()
    }

    fn lines(&self, why: Without) -> [String; 2] {
        let names = self.label.borrow();
        let label = names.shown();
        let (first, second) = match why {
            Without::NotStarted => (
                format!("{label} did not start."),
                "Restart Terminal tries again and says why if it fails; Close Terminal closes this tab.",
            ),
            Without::HostLost => (
                format!("{label} ended because the terminal host stopped."),
                "Its programs have ended. Restart Terminal starts a new shell in this tab; Close Terminal closes it.",
            ),
            Without::Taken => (
                format!("{label} was taken over by another program."),
                "Its programs keep running there. Restart Terminal starts a new shell in this tab; Close Terminal \
                 closes it.",
            ),
        };
        [first, second.into()]
    }

    fn without_shell(&self, why: Without) -> AnyElement {
        let [first, second] = self.lines(why);
        let line = |id: &'static str, color: u32, text: String| {
            div().id(id).test_support().mx(px(20.)).text_color(rgb(color)).child(text)
        };
        div()
            .id("terminal-not-started")
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(theme::BG_MAIN))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_size(px(13.))
            .text_center()
            .child(line("terminal-not-started-state", theme::FG, first))
            .child(line("terminal-not-started-ways", theme::FG_MUTED, second))
            .into_any_element()
    }
}

fn running_of(running: terminal::Running) -> Running {
    match running {
        terminal::Running::Idle => Running::Idle,
        terminal::Running::Front(name) => Running::Front(name),
        terminal::Running::Background(name) => Running::Background(name),
        terminal::Running::Unknown => Running::Unknown,
    }
}

#[cfg(feature = "test-support")]
impl TerminalTab {
    pub fn shell(&self) -> Option<Entity<TerminalView>> {
        match &self.state {
            State::Shell { view, .. } => Some(view.clone()),
            _ => None,
        }
    }

    pub fn lines_shown(&self) -> Option<[String; 2]> {
        match self.state {
            State::NoShell(why) => Some(self.lines(why)),
            _ => None,
        }
    }
}

impl EventEmitter<TabEvent> for TerminalTab {}

impl Focusable for TerminalTab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus.is_focused(window) {
            self.take(cx);
        }
        let shown = match &self.state {
            State::Starting(starting) => self.waiting(starting.spins, cx),
            State::Shell { view, .. } => view.clone().into_any_element(),
            State::NoShell(why) => self.without_shell(*why),
        };
        // The badge stands beside the terminal, not inside it: its clicks never pass the terminal's handlers.
        let badge = self.badge(window, cx);
        let whole = div().relative().size_full().when(self.control.is_some(), |whole| whole.track_focus(&self.beside));
        whole.child(shown).children(self.frame()).children(badge)
    }
}
