//! What one terminal tab shows: the wait for its shell, the shell's view, or why it has none.

pub(crate) mod control;
mod without;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use contract::points::{BusyProbe, Running};
use contract::{BoundDispatch, TerminalReader};
use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::FluentBuilder as _;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
use futures::future::LocalBoxFuture;
use gpui_kit::*;
use terminal::{Key, Modifiers, Session};

use crate::held::{Held, Input};
use crate::names::Names;
use crate::start_failed::Failure;
use crate::view::{
    self, CopySelection, Ended, Files, PasteClipboard, Pressed, SendBackTab, SendTab, Started, TerminalView, Titled,
};
use crate::window_host::HostStarts;
use without::Without;

/// A shell that is there sooner than this shows no spinner.
const SPINNER_AFTER: Duration = Duration::from_millis(200);
/// A kept shell that is back sooner than this shows no words.
const LINES_AFTER: Duration = Duration::from_secs(1);
const SPINNER_SIZE: f32 = 24.;

pub(crate) type Label = Rc<RefCell<Names>>;
/// Dropping it cancels the request.
pub(crate) type Answer = LocalBoxFuture<'static, Result<Started, Failure>>;
/// Ends another window's shell that the tab still waits for.
pub(crate) type EndKept = Box<dyn FnOnce()>;

/// Another window's shell that the tab waits for.
pub(crate) struct Kept {
    pub(crate) session: u32,
    pub(crate) shell_pid: u32,
    pub(crate) end: EndKept,
    pub(crate) again: UnboundedSender<()>,
}

/// The tab's side of the wait for another window's shell.
pub(crate) struct Restores {
    pub(crate) kept: Kept,
    /// The wait has lasted too long.
    pub(crate) given_up: UnboundedReceiver<()>,
}

pub(crate) struct Asked {
    pub(crate) answer: Answer,
    /// What bounds the tab's wait; none for a shell that needs no host.
    pub(crate) limit: Option<HostStarts>,
    /// Set for a shell that is another window's and may run a program already.
    pub(crate) restores: Option<Restores>,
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
    /// The shell it waited for does not come: its host ended, or the old window keeps it.
    NotComing,
    /// The shell it waits for is told of as not back.
    GivenUp,
    /// The user pressed the tab's Try Again: it waits again.
    TriedAgain,
    /// The user pressed the Try Again of a tab that waits for the old window.
    TakeAsked,
    /// The user pressed the tab's Restart Terminal.
    Restart,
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
    /// While set, a tab whose shell was taken keeps its last frame.
    silent: Rc<Cell<bool>>,
    /// The window's: the one that had the kept shells had ended.
    writer_gone: Rc<Cell<bool>>,
}

enum State {
    Starting(Starting),
    /// `brought_back` is set for a shell that was another window's.
    Shell { view: Entity<TerminalView>, brought_back: bool, _events: [Subscription; 3] },
    NoShell(Without),
}

struct Starting {
    held: Held,
    restores: Option<Kept>,
    /// The tab says that the shell is not back; it still takes the shell when it comes.
    given_up: bool,
    _given_up: Option<Task<()>>,
    spins: bool,
    /// The wait for a kept shell has lasted long enough for words.
    says: bool,
    /// The kept terminals that have their screen, and those that have it or wait for it.
    back: (usize, usize),
    /// Another program took the shells while the window was handing them over.
    taken: bool,
    /// Dropping it drops the ticket, which cancels the request.
    _answer: Task<()>,
    _spinner: Task<()>,
    /// The tab keeps the limit itself: a start that hangs outside the link's waits never answers. It does not run while
    /// the window's host is being started.
    _limit: Option<Task<()>>,
}

impl TerminalTab {
    pub(crate) fn new(
        label: Label,
        silent: Rc<Cell<bool>>,
        writer_gone: Rc<Cell<bool>>,
        asked: Asked,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = Self::starting(asked, cx);
        Self { label, focus: cx.focus_handle(), state, control: None, beside: cx.focus_handle(), silent, writer_gone }
    }

    /// Ends what the tab has and waits for another shell, which is the user's; what was held is dropped.
    pub(crate) fn restart(&mut self, asked: Asked, cx: &mut Context<Self>) {
        self.close(cx);
        self.control = None;
        self.state = Self::starting(asked, cx);
        cx.emit(TabEvent::Named);
        cx.notify();
    }

    fn starting(Asked { answer, limit, restores, files }: Asked, cx: &mut Context<Self>) -> State {
        let _answer = cx.spawn(async move |this, cx| {
            let answer = answer.await;
            // The tab may be gone: the answer is dropped, which ends its shell.
            let _ = this.update(cx, |this, cx| this.answered(answer, files, cx));
        });
        // Both from the press: a later one made after the first would start late on a busy machine.
        let executor = cx.background_executor();
        let (spinner, words) = (executor.timer(SPINNER_AFTER), executor.timer(LINES_AFTER));
        let _spinner = cx.spawn(async move |this, cx| {
            spinner.await;
            let _ = this.update(cx, |this, cx| {
                if let State::Starting(starting) = &mut this.state {
                    starting.spins = true;
                    cx.notify();
                }
            });
            words.await;
            let _ = this.update(cx, |this, cx| {
                if let State::Starting(starting) = &mut this.state {
                    starting.says = true;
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
        let (restores, told) = restores.map(|Restores { kept, given_up }| (kept, given_up)).unzip();
        let _given_up = told.map(|mut told| {
            cx.spawn(async move |this, cx| {
                while told.next().await.is_some() {
                    let _ = this.update(cx, |this, cx| this.give_up(cx));
                }
            })
        });
        State::Starting(Starting {
            held: Held::default(),
            restores,
            given_up: false,
            _given_up,
            spins: false,
            says: false,
            back: (0, 0),
            taken: false,
            _answer,
            _spinner,
            _limit,
        })
    }

    /// The take is asked for again: the tab waits for its shell.
    pub(crate) fn wait_again(&mut self, asked: Asked, cx: &mut Context<Self>) {
        self.state = Self::starting(asked, cx);
        cx.notify();
    }

    fn give_up(&mut self, cx: &mut Context<Self>) {
        if let State::Starting(starting) = &mut self.state {
            starting.given_up = true;
            cx.emit(TabEvent::GivenUp);
            cx.notify();
        }
    }

    /// A given-up tab waits again, and its shell is asked for unless that is under way.
    pub(crate) fn try_again(&mut self, cx: &mut Context<Self>) {
        let State::Starting(starting) = &mut self.state else { return };
        if !std::mem::take(&mut starting.given_up) {
            return;
        }
        if let Some(kept) = &starting.restores {
            // The wait is gone only with an answer, which the tab has next.
            let _ = kept.again.unbounded_send(());
        }
        cx.notify();
    }

    /// The title of a tab that says that its shell is not back.
    pub(crate) fn not_back(&self) -> Option<String> {
        let given_up = matches!(&self.state, State::Starting(starting) if starting.given_up);
        given_up.then(|| self.title())
    }

    pub(crate) fn title(&self) -> String {
        self.label.borrow().shown().into()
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
                Ended::Taken if this.silent.get() => {}
                Ended::Taken => this.left(view, Without::Taken, cx),
            }),
            cx.subscribe(&view, |this, _, _: &Pressed, cx| this.take(cx)),
            cx.subscribe(&view, |this, _, Titled(title), cx| this.name_session(terminal::session_name(title), cx)),
        ];
        cx.emit(TabEvent::Started(view.clone()));
        self.state = State::Shell { view, brought_back: starting.restores.is_some(), _events };
        cx.notify();
    }

    /// Gives up the wait: the ticket goes with it, so a shell that still comes is ended.
    fn failed(&mut self, failure: Failure, cx: &mut Context<Self>) {
        let State::Starting(starting) = &mut self.state else { return };
        // While the shells are handed over the tab waits on: `tell_taken` ends the wait then.
        if matches!(failure, Failure::Taken) && self.silent.get() {
            starting.taken = true;
            return;
        }
        // No notice for a kept terminal that does not come back: the tab's lines say it.
        let (why, event) = match failure {
            Failure::HostGone => (Without::HostLost, TabEvent::NotComing),
            Failure::InOldWindow => {
                // Only an attach answers so.
                let Some(kept) = &starting.restores else { return };
                (Without::InOldWindow(kept.session, kept.shell_pid), TabEvent::NotComing)
            }
            Failure::NotKept => (Without::NotKept, TabEvent::NotComing),
            Failure::Taken => (Without::Taken, TabEvent::NotComing),
            failure => (Without::NotStarted, TabEvent::Failed(failure)),
        };
        self.state = State::NoShell(why);
        cx.emit(event);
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

    /// For a tab that waits for the old window.
    pub(crate) fn old_window_ended(&mut self, cx: &mut Context<Self>) {
        self.state = State::NoShell(Without::HostLost);
        cx.notify();
    }

    pub(crate) fn tell_taken(&mut self, cx: &mut Context<Self>) {
        match &self.state {
            State::Shell { view, .. } if view.read(cx).session().taken() => {
                self.left(view.clone(), Without::Taken, cx);
            }
            State::Starting(starting) if starting.taken => self.failed(Failure::Taken, cx),
            _ => {}
        }
    }

    /// Has the screen of a shell that was another window's.
    pub(crate) fn is_back(&self) -> bool {
        matches!(self.state, State::Shell { brought_back: true, .. })
    }

    pub(crate) fn tell_back(&mut self, back: usize, all: usize, cx: &mut Context<Self>) {
        let State::Starting(starting) = &mut self.state else { return };
        if std::mem::replace(&mut starting.back, (back, all)) != (back, all) {
            cx.notify();
        }
    }

    /// Ends the shell, or gives up the one that is waited for.
    pub(crate) fn close(&mut self, cx: &mut App) {
        match std::mem::replace(&mut self.state, State::NoShell(Without::NotStarted)) {
            State::Shell { view, .. } => view.read(cx).end(),
            State::Starting(Starting { restores: Some(kept), .. }) => (kept.end)(),
            _ => {}
        }
        self.label.borrow_mut().session = None;
    }

    pub(crate) fn session<'a>(&self, cx: &'a App) -> Option<&'a Session> {
        match &self.state {
            State::Shell { view, .. } => Some(view.read(cx).session()),
            _ => None,
        }
    }

    /// The session of another window's shell that the tab still waits for, and that shell's pid.
    pub(crate) fn waits_for(&self) -> Option<(u32, u32)> {
        let State::Starting(starting) = &self.state else { return None };
        starting.restores.as_ref().map(|kept| (kept.session, kept.shell_pid))
    }

    /// The name the tab comes back under.
    pub(crate) fn kept_label(&self) -> String {
        self.label.borrow().kept().into()
    }

    /// Waits for its shell and says no more than that.
    pub(crate) fn is_starting(&self) -> bool {
        matches!(&self.state, State::Starting(starting) if !starting.given_up)
    }

    pub(crate) fn has_no_shell(&self) -> bool {
        matches!(self.state, State::NoShell(_))
    }

    /// The session and the shell's pid of a tab that waits for the old window.
    pub(crate) fn in_old_window(&self) -> Option<(u32, u32)> {
        match self.state {
            State::NoShell(Without::InOldWindow(session, shell_pid)) => Some((session, shell_pid)),
            _ => None,
        }
    }

    pub(crate) fn spins(&self) -> bool {
        matches!(&self.state, State::Starting(starting) if starting.spins && !starting.given_up)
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

    /// Only a shell holds programs, and one that is being restored may hold them already.
    pub(crate) fn busy_probe(&self, cx: &App) -> Option<BusyProbe> {
        if matches!(&self.state, State::Starting(starting) if starting.restores.is_some()) {
            return Some(Box::new(|| Running::Unknown));
        }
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
            .flex_col()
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
            .children(self.waiting_words())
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

    pub fn bringing_back(&self) -> Option<[String; 2]> {
        self.waiting_lines()
    }

    pub fn lines_shown(&self) -> Option<[String; 2]> {
        match self.state {
            State::NoShell(why) => Some(self.lines(why)),
            State::Starting(Starting { given_up: true, .. }) => Some(self.lines(Without::NotBack)),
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
            State::Starting(starting) if starting.given_up => self.without_shell(Without::NotBack, window, cx),
            State::Starting(starting) => self.waiting(starting.spins, cx),
            State::Shell { view, .. } => view.clone().into_any_element(),
            State::NoShell(why) => self.without_shell(*why, window, cx),
        };
        // The badge stands beside the terminal, not inside it: its clicks never pass the terminal's handlers.
        let badge = self.badge(window, cx);
        let whole = div().relative().size_full().when(self.control.is_some(), |whole| whole.track_focus(&self.beside));
        whole.child(shown).children(self.frame()).children(badge)
    }
}
