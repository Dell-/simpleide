//! The Claude IDE link component: `claude` in the window's terminals connects to the window at its start,
//! elsewhere `/ide` finds it, the file and the selection the Editor shows go into the chat's context, and the changes
//! the chat asks about are shown in the Editor. The protocol is the crate `ide_link`. Only `COMPONENT` is public.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use contract::points::{FolderOpened, WindowClose};
use contract::{
    Component, Contributes, LaunchFacts, Lucide, Notice, NoticeKey, OpenFile, Point, Ports, PostNotice, RestartInput,
    Start, TerminalTarget, Terminals, Tone, WindowParts,
};
use editor_points::{Answer, Change, Changes, Listener, ShownFile, TextMenu, TextMenuEntry, Withdraw};
use file_tree_points::{EntryState, FileMenu, FolderMenu, FolderMenuPart, MenuContent, MenuEntry, MenuKey};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::component::IconName;
use gpui_kit::{App, AppContext as _, Task};
use ide_link::{
    ChatRequest, DIFF_DETAIL, DIFF_TITLE, HOME_VARIABLE, Held, Link, PORT_VARIABLE, Place, Reserved, Selection, Shown,
};
use terminal_points::{ShellVariables, Variables};

/// The descriptor the composition list names.
pub const COMPONENT: Component = Component {
    id: "claude-ide",
    name: "Claude Code /ide",
    icon: IconName::FolderOpen,
    written_for: 14,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[
        Contributes { point: FolderOpened::ID, what: "Open folder: Claude Code finds it with /ide" },
        Contributes { point: ShownFile::ID, what: "Editor: Claude Code sees the open file and the selection" },
        Contributes { point: TextMenu::ID, what: "Editor menu: Add to Chat" },
        Contributes { point: FileMenu::ID, what: "File tree file menu: Add to Chat" },
        Contributes { point: FolderMenu::ID, what: "File tree folder menu: Add to Chat" },
        Contributes { point: ShellVariables::ID, what: "Terminal: claude connects to this window when it starts" },
        Contributes { point: WindowClose::ID, what: "Window close: ends the link with Claude Code" },
    ],
    start,
};

fn start(start: &mut Start) {
    let claude_dir = claude_dir(start.facts());
    start.contribute::<FolderOpened>(Rc::new(move |folder, parts, ports, cx| {
        let handed = handed_port(folder, parts);
        offer_port(parts);
        if let Some(claude_dir) = &claude_dir {
            open(claude_dir.clone(), folder.to_path_buf(), handed, parts, ports, cx);
        }
    }));
    start.contribute::<ShownFile>(listen);
    start.contribute::<ShellVariables>(variables);
    start.contribute::<TextMenu>(text_entry);
    start.contribute::<FileMenu>(TREE_ENTRY);
    start.contribute::<FolderMenu>(TREE_ENTRY);
    start.contribute::<WindowClose>(close);
}

/// Claude Code's own folder; none when the launch does not tell the user's home.
fn claude_dir(facts: &dyn LaunchFacts) -> Option<PathBuf> {
    let var = |name| facts.var(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let home = || var(HOME_VARIABLE).map(|home| home.join(".claude"));
    var("CLAUDE_CONFIG_DIR").or_else(home).filter(|dir| dir.is_absolute())
}

#[derive(Default)]
struct LinkWindow {
    link: RefCell<Option<Link>>,
    /// The port of the folder's link, from before the link runs; none when there is no link.
    port: Cell<Option<u16>>,
    shown: RefCell<Option<Shown>>,
    /// Takes the port that the window before a restart handed over, until this window ends.
    held: RefCell<Option<Held>>,
    /// Starts the link, then waits for what Claude Code asks of the window.
    running: RefCell<Option<Task<()>>>,
    /// The changes the chats have asked about, until they say that the question is over.
    changes: RefCell<Vec<Waiting>>,
    /// The notice about a change that nobody sees.
    told: Cell<Option<NoticeKey>>,
    /// The open folder.
    folder: RefCell<PathBuf>,
    terminals: RefCell<Terminals>,
}

/// A change with a tab, open or answered.
struct Waiting {
    chat: usize,
    tab: String,
    withdraw: Withdraw,
}

const ASKER: &str = "Claude Code";
const ADD: &str = "Add to Chat";
const NO_CHAT: &str = "no Claude Code chat is connected";

impl LinkWindow {
    fn has_chat(&self) -> bool {
        self.link.borrow().as_ref().is_some_and(Link::has_chat)
    }

    /// Into the chat of the terminal the user looks at, else of the one they used last.
    fn mention(self: Rc<Self>, path: PathBuf, lines: Option<(u32, u32)>, cx: &mut App) {
        // Not in the menu's own update: the window is asked for its terminals.
        cx.defer(move |cx| {
            let terminals = self.terminals.borrow();
            let shells = shells_by_use(&terminals, cx).into_iter().map(|(_, shell)| shell).collect();
            if let Some(link) = &*self.link.borrow() {
                link.mention(&path, lines, shells);
            }
        });
    }

    /// The user goes on typing there, so it has to be seen.
    fn show_terminal(&self, shell: u32, cx: &mut App) {
        let terminals = self.terminals.borrow().clone();
        let found = shells_by_use(&terminals, cx).into_iter().find(|(_, one)| *one == shell);
        if let Some((target, _)) = found
            && let Err(error) = terminals.show(&target, cx)
        {
            log::debug!("the terminal of the chat is not shown: {error:?}");
        }
    }

    /// Closes the tabs of these changes, those the user has not answered too, unless a tab holds typed edits. That answers
    /// nothing.
    fn withdraw(&self, over: impl Fn(&Waiting) -> bool, cx: &mut App) {
        let gone: Vec<Waiting> = self.changes.borrow_mut().extract_if(.., |waiting| over(waiting)).collect();
        gone.into_iter().for_each(|waiting| (waiting.withdraw)(cx));
    }
}

/// The window's terminals that run a shell, with its process number.
fn shells_by_use(terminals: &Terminals, cx: &App) -> Vec<(TerminalTarget, u32)> {
    // Without a terminal service there is none.
    let (targets, facts) = (terminals.by_use(cx).unwrap_or_default(), terminals.list(cx).unwrap_or_default());
    let shell = |target: &TerminalTarget| facts.iter().find(|one| one.target == *target).and_then(|one| one.shell_pid);
    targets.into_iter().filter_map(|target| shell(&target).map(|shell| (target, shell))).collect()
}

fn text_entry(parts: &WindowParts) -> TextMenuEntry {
    let window = parts.get::<LinkWindow>();
    let asked = window.clone();
    TextMenuEntry {
        label: ADD,
        icon: Some(Lucide::Bot),
        disabled: Rc::new(move || (!asked.has_chat()).then_some(NO_CHAT)),
        used: Rc::new(move |place, cx| window.clone().mention(place.path.clone(), place.lines, cx)),
    }
}

const TREE_ENTRY: FolderMenuPart = FolderMenuPart {
    opened: |_, _, _, _| {},
    entries: |path, parts, _, _| {
        let window = parts.get::<LinkWindow>();
        // Claude Code writes a bare `@` for the open folder itself.
        if *window.folder.borrow() == path {
            return Vec::new();
        }
        let state = if window.has_chat() { EntryState::Enabled } else { EntryState::Disabled(NO_CHAT) };
        vec![MenuEntry { label: ADD, icon: Some(Lucide::Bot), state, content: MenuContent::Act(MenuKey(0)) }]
    },
    used: |path, _, parts, _, cx| parts.get::<LinkWindow>().mention(path.to_path_buf(), None, cx),
};

/// The port of the window that this one replaces; `Some` once, in a launch that a restart started, for the folder of
/// that window: the old one may still serve it, so the shells of another folder are not told it.
fn handed_port(folder: &Path, parts: &WindowParts) -> Option<Reserved> {
    let input = parts.get::<RestartInput>().take()?;
    let (held, reserved) = Reserved::handed(input.into());
    parts.get::<LinkWindow>().held.replace(Some(held));
    let reserved =
        reserved.inspect_err(|error| log::warn!("the port of the window before is not taken over: {error}")).ok();
    reserved.filter(|reserved| reserved.is_for(folder))
}

/// What a restart gives the new program, so that the chats of the shells it keeps find no one else at their port.
fn offer_port(parts: &WindowParts) {
    let window = Rc::downgrade(&parts.get::<LinkWindow>());
    parts.get::<RestartInput>().offer(move || {
        let Some(window) = window.upgrade() else { return Ok(None) };
        let input = match &*window.link.borrow() {
            Some(link) => link.hand()?,
            None => window.held.borrow_mut().as_mut().map(Held::hand).transpose()?.flatten(),
        };
        Ok(input.map(Into::into))
    });
}

/// Replaces the link of the folder before by one of `folder`. Without Claude Code's folder there is no Claude Code to
/// link with, and nothing is made.
fn open(
    claude_dir: PathBuf,
    folder: PathBuf,
    handed: Option<Reserved>,
    parts: &WindowParts,
    ports: &Ports,
    cx: &mut App,
) {
    let window = &parts.get::<LinkWindow>();
    let desk = Desk {
        folder: folder.clone(),
        changes: parts.get::<Changes>(),
        open_file: ports.open_file.clone(),
        notices: ports.notices.clone(),
    };
    // Their tabs go with the folder before.
    window.changes.take();
    let old = window.link.take();
    window.folder.replace(folder.clone());
    window.terminals.replace(ports.terminals.clone());
    // At once: the folder's first shell starts before the link does.
    let reserved = handed.map_or_else(Reserved::new, Ok);
    window.port.set(reserved.as_ref().ok().map(Reserved::port));
    let (report, mut requests) = unbounded();
    let not_shown = report.clone();
    let this = Rc::downgrade(window);
    let running = cx.spawn(async move |cx| {
        let started = cx.background_spawn(async move {
            drop(old);
            claude_dir.is_dir().then(|| {
                Link::start(reserved?, &claude_dir, &folder, move |request| drop(report.unbounded_send(request)))
            })
        });
        let link = match started.await {
            Some(Ok(link)) => link,
            failed => {
                if let Some(Err(error)) = failed {
                    log::warn!("Claude Code does not find this window: {error}");
                }
                if let Some(this) = this.upgrade() {
                    this.port.set(None);
                }
                return;
            }
        };
        {
            let Some(this) = this.upgrade() else { return };
            link.show(this.shown.borrow().as_ref());
            this.link.replace(Some(link));
        }
        while let Some(request) = requests.next().await {
            let Some(this) = this.upgrade() else { return };
            cx.update(|cx| match request {
                ChatRequest::Show(change) => desk.show(change, &this, &not_shown, cx),
                ChatRequest::Close { chat, tab } => this.withdraw(|one| one.chat == chat && one.tab == tab, cx),
                ChatRequest::CloseAll { chat } => this.withdraw(|one| one.chat == chat, cx),
                ChatRequest::Mentioned { shell } => this.show_terminal(shell, cx),
                ChatRequest::NotShown => desk.tell_not_shown(&this, cx),
            });
        }
    });
    window.running.replace(Some(running));
}

/// Where the changes of the window's chats go.
struct Desk {
    folder: PathBuf,
    changes: Rc<Changes>,
    open_file: OpenFile,
    notices: PostNotice,
}

impl Desk {
    fn show(
        &self,
        change: ide_link::Change,
        window: &LinkWindow,
        not_shown: &UnboundedSender<ChatRequest>,
        cx: &mut App,
    ) {
        let ide_link::Change { chat, tab, path, text, reply } = change;
        let failed = not_shown.clone();
        let asked = Change {
            shown_path: shown_path(&path, &self.folder),
            path,
            text,
            asker: ASKER,
            // Dropped without a call, `reply` leaves the question in the terminal.
            answer: Box::new(move |answer| match answer {
                Answer::Accept(text) => reply.accept(text),
                Answer::Reject => reply.reject(),
                Answer::NotShown => drop(failed.unbounded_send(ChatRequest::NotShown)),
            }),
        };
        match self.changes.ask(asked, &self.open_file, cx) {
            Some(withdraw) => window.changes.borrow_mut().push(Waiting { chat, tab, withdraw }),
            None => self.tell_not_shown(window, cx),
        }
    }

    /// Claude Code does not say that nothing shows the change it asks about.
    fn tell_not_shown(&self, window: &LinkWindow, cx: &mut App) {
        if let Some(before) = window.told.take() {
            self.notices.dismiss(before, cx);
        }
        window.told.set(Some(self.notices.post(diff_notice(), cx)));
    }
}

/// The path as the user reads it, whole when it is not in the open folder.
fn shown_path(path: &Path, folder: &Path) -> String {
    let inside = path.strip_prefix(folder).ok().filter(|rest| !rest.as_os_str().is_empty());
    inside.unwrap_or(path).display().to_string()
}

fn listen(parts: &WindowParts, _: &Ports) -> Listener {
    let window = parts.get::<LinkWindow>();
    let place = |place: editor_points::Place| Place { line: place.line, character: place.character };
    Rc::new(move |state, _| {
        let shown = state.on_screen().map(|shown| Shown {
            path: shown.path.clone(),
            selection: shown.selection.as_ref().map(|selection| Selection {
                start: place(selection.start),
                end: place(selection.end),
                text: selection.text.clone(),
            }),
        });
        // The focus alone moved: the chat has heard the rest.
        if *window.shown.borrow() == shown {
            return;
        }
        if let Some(link) = &*window.link.borrow() {
            link.show(shown.as_ref());
        }
        window.shown.replace(shown);
    })
}

/// Without a link the value is empty: the program may have been started from a terminal of another editor.
fn variables(parts: &WindowParts) -> Variables {
    let window = parts.get::<LinkWindow>();
    Rc::new(move || vec![(PORT_VARIABLE, window.port.get().map(|port| port.to_string()).unwrap_or_default())])
}

/// Waits for the end of the link, which touches files and the network, so that its lock file is gone before the program.
fn close(limit: Duration, parts: &WindowParts, _: &mut App) {
    let window = parts.get::<LinkWindow>();
    window.running.take();
    window.changes.take();
    let Some(link) = window.link.take() else { return };
    let (done, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(link);
        let _ = done.send(());
    });
    if ended.recv_timeout(limit).is_err() {
        log::warn!("the link with Claude Code did not end in {limit:?}");
    }
}

fn diff_notice() -> Notice {
    Notice {
        title: DIFF_TITLE.into(),
        detail: DIFF_DETAIL.into(),
        path: None,
        detail_path: None,
        tone: Tone::Warning,
        actions: Vec::new(),
    }
}
