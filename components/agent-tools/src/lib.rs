//! The Agent tools component: agents use the window through the Model Context Protocol. The server and the
//! protocol are the crate `agent_link`; here are the switch, who is connected, and what the tools do. Only `COMPONENT` is
//! public.

mod permission;
mod terminals;
mod tools;
mod view;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use agent_link::{Choice, ClientId, Event, Server, switch};
use contract::points::{FolderOpened, TitleBarElement, WindowClose};
use contract::{
    Component, Contributes, Notice, NoticeAction, NoticeKey, NoticeRun, Point, Ports, Start, TerminalTarget, Tone,
    WindowParts,
};
use editor_points::{Shown, ShownFile};
use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::component::IconName;
use gpui_kit::{App, AppContext as _, Task, WeakEntity};

use permission::Permissions;
use view::AgentsView;

/// The descriptor the composition list names.
pub const COMPONENT: Component = Component {
    id: "agent-tools",
    name: "Agent tools",
    icon: IconName::FolderOpen,
    written_for: 13,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[
        Contributes { point: FolderOpened::ID, what: "Open folder: agents find its window" },
        Contributes { point: ShownFile::ID, what: "Editor: agents can ask for the open file and the selection" },
        Contributes { point: TitleBarElement::ID, what: "Title bar: the Agent tools switch and who is connected" },
        Contributes { point: WindowClose::ID, what: "Window close: ends the connections of agents" },
    ],
    start,
};

fn start(start: &mut Start) {
    let dir = start.facts().app_home().ok().map(|home| home.join(agent_link::FOLDER));
    start.contribute::<FolderOpened>(Rc::new(move |folder, parts, ports, cx| {
        let window = parts.get::<AgentsWindow>();
        *window.place.borrow_mut() =
            dir.clone().map(|dir| Place { dir, folder: folder.to_path_buf(), ports: ports.clone() });
        window.run(None, cx);
    }));
    start.contribute::<ShownFile>(|parts, _| {
        let window = parts.get::<AgentsWindow>();
        Rc::new(move |state, _| drop(window.shown.replace(state.on_screen().cloned())))
    });
    start.contribute::<TitleBarElement>(|parts, _, _, cx| view::make(&parts.get::<AgentsWindow>(), cx));
    start.contribute::<WindowClose>(close);
}

/// What the tools work on.
#[derive(Clone)]
struct Place {
    /// Where the servers are announced and the switch is kept.
    dir: PathBuf,
    folder: PathBuf,
    ports: Ports,
}

enum Heard {
    Agent(Event),
    SwitchedOff,
}

/// The tools of one window.
#[derive(Default)]
struct AgentsWindow {
    place: RefCell<Option<Place>>,
    shown: RefCell<Option<Shown>>,
    server: RefCell<Option<Server>>,
    clients: RefCell<BTreeMap<ClientId, String>>,
    /// The agents that wait for the user to choose a window, each with its question.
    asking: RefCell<BTreeMap<ClientId, NoticeKey>>,
    /// Starts the server, then handles what the agents ask.
    running: RefCell<Option<Task<()>>>,
    /// The numbers the agents know the terminals by.
    terminals: RefCell<Vec<(u64, TerminalTarget)>>,
    last_terminal: Cell<u64>,
    permissions: RefCell<Permissions>,
    view: RefCell<Option<WeakEntity<AgentsView>>>,
}

impl AgentsWindow {
    fn is_on(&self) -> bool {
        self.server.borrow().is_some()
    }

    /// Another window may have switched the tools on or off.
    fn refresh(self: &Rc<Self>, cx: &mut App) {
        let Some(dir) = self.place.borrow().as_ref().map(|place| place.dir.clone()) else { return };
        let this = Rc::downgrade(self);
        cx.spawn(async move |cx| {
            let on = cx.background_spawn(async move { switch::is_on(&dir) }).await;
            if let Some(this) = this.upgrade().filter(|this| this.is_on() != on) {
                cx.update(|cx| this.run(None, cx));
            }
        })
        .detach();
    }

    /// Ends the server of the folder before and starts the one of this folder if the tools are on; `switched` is the
    /// user's new choice, kept for every window opened from now on.
    fn run(self: &Rc<Self>, switched: Option<bool>, cx: &mut App) {
        let old = self.server.take();
        self.clients.take();
        self.changed(cx);
        let Some(place) = self.place.borrow().clone() else { return };
        let asked = self.permissions.borrow_mut().end(cx.background_executor().now());
        for key in self.asking.take().into_values().chain(asked) {
            place.ports.notices.dismiss(key, cx);
        }
        let (report, mut events) = unbounded();
        let this = Rc::downgrade(self);
        let notices = place.ports.notices.clone();
        let running = cx.spawn(async move |cx| {
            let started = cx.background_spawn(async move {
                drop(old);
                if let Some(on) = switched {
                    switch::set(&place.dir, on)?;
                }
                if !switch::is_on(&place.dir) {
                    return Ok(None);
                }
                let dir = place.dir.clone();
                // On the connection's thread: another window may have switched the tools off meanwhile.
                let on_event = move |event| {
                    let heard = if switch::is_on(&dir) {
                        Heard::Agent(event)
                    } else {
                        if let Event::Call(call) = event {
                            call.answer(&Err("The user switched the agent tools off.".into()));
                        }
                        Heard::SwitchedOff
                    };
                    let _ = report.unbounded_send(heard);
                };
                Server::start(&place.dir, &place.folder, tools::list(), on_event).map(Some)
            });
            match started.await {
                Ok(Some(server)) => {
                    let Some(this) = this.upgrade() else { return };
                    this.server.replace(Some(server));
                    cx.update(|cx| this.changed(cx));
                }
                Ok(None) => return,
                Err(error) => {
                    cx.update(|cx| notices.post(failed(&error, switched), cx));
                    return;
                }
            }
            while let Some(heard) = events.next().await {
                let Some(this) = this.upgrade() else { return };
                match heard {
                    Heard::Agent(event) => cx.update(|cx| this.heard(event, cx)),
                    Heard::SwitchedOff => return cx.update(|cx| this.run(None, cx)),
                }
            }
        });
        self.running.replace(Some(running));
    }

    fn heard(self: &Rc<Self>, event: Event, cx: &mut App) {
        match event {
            Event::Joined(id, name) => {
                self.answered(id, cx);
                self.clients.borrow_mut().insert(id, name);
            }
            Event::Left(id) => {
                self.answered(id, cx);
                let asked = self.permissions.borrow_mut().forget(id, cx.background_executor().now());
                if let (Some(key), Some(place)) = (asked, &*self.place.borrow()) {
                    place.ports.notices.dismiss(key, cx);
                }
                self.clients.borrow_mut().remove(&id);
            }
            Event::Choose(choice) => return self.ask(choice, cx),
            Event::Call(call) => return tools::run(self, call, cx),
        }
        self.changed(cx);
    }

    /// Several windows hold the agent's folder: the user presses in the one it shall use, and the others stop asking.
    fn ask(&self, choice: Choice, cx: &mut App) {
        let Some(place) = self.place.borrow().clone() else { return };
        let (client, name) = (choice.client, choice.name.clone());
        self.answered(client, cx);
        let choice = RefCell::new(Some(choice));
        let run = NoticeRun::new(move |cx| {
            if let Some(choice) = choice.take() {
                cx.background_spawn(async move { choice.take() }).detach();
            }
        });
        let notice = Notice {
            title: format!("Use this window for {name}?"),
            detail: "Several windows have its folder open. Press in the one it shall work with.".into(),
            path: None,
            detail_path: None,
            tone: Tone::Warning,
            actions: vec![NoticeAction { label: "Use This Window".into(), primary: true, run }],
        };
        let key = place.ports.notices.post(notice, cx);
        self.asking.borrow_mut().insert(client, key);
    }

    fn answered(&self, client: ClientId, cx: &mut App) {
        let Some(key) = self.asking.borrow_mut().remove(&client) else { return };
        if let Some(place) = &*self.place.borrow() {
            place.ports.notices.dismiss(key, cx);
        }
    }

    /// The title bar shows the switch and the connections. Deferred: the view itself may be what asks.
    fn changed(&self, cx: &mut App) {
        let Some(view) = self.view.borrow().clone() else { return };
        cx.defer(move |cx| {
            let _ = view.update(cx, |_, cx| cx.notify());
        });
    }
}

/// Waits for the end of the server, which touches files and the network, so that its file is gone before the program.
fn close(limit: Duration, parts: &WindowParts, _: &mut App) {
    let window = parts.get::<AgentsWindow>();
    window.running.take();
    let Some(server) = window.server.take() else { return };
    let (done, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(server);
        let _ = done.send(());
    });
    if ended.recv_timeout(limit).is_err() {
        log::warn!("the agents' connections did not end in {limit:?}");
    }
}

fn failed(error: &std::io::Error, switched: Option<bool>) -> Notice {
    let (title, detail) = match switched {
        Some(false) => ("Agent tools are off in this window only", format!("They could not be switched off: {error}.")),
        _ => ("Agent tools are off", format!("They could not be switched on: {error}.")),
    };
    Notice { title: title.into(), detail, path: None, detail_path: None, tone: Tone::Error, actions: Vec::new() }
}
