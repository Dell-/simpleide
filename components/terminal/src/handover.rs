//! The state line: what a restarting window tells the next one about the host and its living shells. A text stands
//! after its length in bytes, so it may hold any character and nothing is escaped.

use std::cell::Cell;
use std::collections::HashSet;
use std::fmt::Write;
use std::ptr;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use contract::{
    ATTACH_GIVE_UP, AddMode, Adopted, Contributions, Impact, ItemEnded, Keeps, KeptState, Over, Placement, Ports, Process,
    RestartImpactPart, TAKE_LIMIT, WindowParts, WindowStatePart,
};
use futures::channel::oneshot;
use futures::future::select;
use gpui_kit::{App, SharedString, Task};
use terminal::{HostLink, Ticket};
use terminal::protocol::PROTOCOL;
use terminal_points::ShellHost;
use workbench::{LONGEST_LABEL, label_of};

use crate::item::TerminalItem;
use crate::restore::{Restore, Restored, Take};
use crate::service::KIND;
use crate::tab::TerminalTab;
use crate::window_state::TerminalWindow;

const FORMAT: &str = "1";
const MOST_SESSIONS: usize = 128;
const TAKE_ANSWERED: Duration = Duration::from_secs(1);
/// In characters: what `agent_link` lets an agent's name be.
const LONGEST_AGENT_NAME: usize = 64;
pub(crate) const OTHER_HOST: &str = "This update changes the terminal host, so the terminals restart:";

pub const WINDOW_STATE: WindowStatePart = WindowStatePart {
    component: crate::COMPONENT.id,
    kind: KIND,
    save,
    takes,
    adopt,
    taken,
    over,
    state,
    left: Some(crate::left::left),
    unowned: None,
    waits: Some(|parts, cx| parts.get::<TerminalWindow>().waited_for(cx).into_iter().collect()),
    kept_running,
};

fn kept_running(count: Option<usize>) -> SharedString {
    match count {
        Some(1) => "1 terminal kept running".into(),
        Some(count) => format!("{count} terminals kept running").into(),
        None => "terminals kept running".into(),
    }
}

pub(crate) const RESTART_IMPACT: RestartImpactPart = RestartImpactPart { kind: KIND, impact };

fn impact(keeps: &[Keeps], parts: &WindowParts, cx: &App) -> Impact {
    kept_state(keeps, parts, cx).map_or_else(|ends| ends, |_| Impact::Kept)
}

fn save(keeps: &[Keeps], parts: &WindowParts, cx: &App) -> Option<KeptState> {
    let window = parts.get::<TerminalWindow>();
    window.set_handing_over(true);
    window.late.saving();
    let state = kept_state(keeps, parts, cx).ok()?;
    window.fall_silent();
    window.late.saved(state.host_pid);
    Some(KeptState { text: state.encode(), processes: vec![state.host_pid] })
}

/// Unlike `save` it notes no host given away: the close would spare a host that nobody took.
fn state(parts: &WindowParts, cx: &App) -> Option<KeptState> {
    let window = parts.get::<TerminalWindow>();
    let (adopted, listed) = (window.adopted(), window.listed());
    let mut held = Vec::new();
    for (tab, opened_by) in window.tabs_and_openers() {
        let tab = tab.read(cx);
        if let Shell::On { link, id, pid } = shell_of(tab, adopted.as_deref(), listed.as_deref(), cx)
            && !link.is_lost()
            && !link.is_taken()
        {
            held.push((link, kept_session(tab, opened_by, id, pid)));
        }
    }
    // The line names one host: that of the window's link, else of the last terminal opened.
    let current = window.current_link();
    let on_current = |link: &&HostLink| current.as_deref().is_some_and(|current| ptr::eq(current, *link));
    let link = held.iter().map(|(link, _)| *link).find(on_current).or_else(|| Some(held.last()?.0))?;
    let mut processes: Vec<u32> = held.iter().map(|(link, _)| link.host_pid()).collect();
    processes.sort_unstable();
    processes.dedup();
    let sessions = held.into_iter().filter(|(of, _)| ptr::eq(*of, link)).map(|(_, session)| session).collect();
    Some(KeptState { text: state_line(link, sessions)?.encode(), processes })
}

/// Where a tab's shell is.
enum Shell<'a> {
    /// It has none, or one that its host no longer has: the tab is about to say so.
    None,
    /// On no link of this window.
    Unreached,
    On { link: &'a HostLink, id: u32, pid: u32 },
}

fn shell_of<'a>(
    tab: &'a TerminalTab,
    adopted: Option<&'a HostLink>,
    listed: Option<&[(u32, u32)]>,
    cx: &'a App,
) -> Shell<'a> {
    if let Some(session) = tab.session(cx) {
        if session.is_gone() {
            return Shell::None;
        }
        return match (session.hosted(), session.shell_pid()) {
            (Some((id, link)), Some(pid)) => Shell::On { link, id, pid },
            _ => Shell::Unreached,
        };
    }
    let Some((id, pid)) = tab.waits_for() else { return Shell::None };
    // Until the take is answered its shell is on no link of this window.
    let Some(listed) = listed else { return Shell::Unreached };
    if !listed.contains(&(id, pid)) {
        return Shell::None;
    }
    adopted.map_or(Shell::Unreached, |link| Shell::On { link, id, pid })
}

fn kept_session(tab: &TerminalTab, opened_by: Option<String>, id: u32, shell_pid: u32) -> KeptSession {
    let hand = if tab.is_still_the_users() { Hand::User } else { Hand::Agent };
    let agent = opened_by.unwrap_or_default();
    KeptSession { id, shell_pid, label: tab.kept_label(), agent, hand, given: tab.is_given() }
}

fn state_line(link: &HostLink, sessions: Vec<KeptSession>) -> Option<StateLine> {
    let socket = link.socket_name()?.into();
    StateLine { protocol: PROTOCOL, host_pid: link.host_pid(), socket, sessions }.bounded()
}

fn takes(contributions: &Contributions) -> bool {
    !contributions.of::<ShellHost>().is_empty()
}

/// Takes the host of a state that can be read and is of a process that may still run; else no host is touched.
/// The sessions of a process that is gone are remembered, for their tabs to say so.
fn adopt(adopted: Adopted, parts: &WindowParts, ports: &Ports, placement: Placement, cx: &mut App) -> Task<()> {
    let state = StateLine::decode(&adopted.text).filter(|state| {
        state.protocol == PROTOCOL
            && HostLink::is_socket_name(&state.socket, state.host_pid)
    });
    let Some(StateLine { host_pid, socket, sessions, .. }) = state else { return Task::ready(()) };
    let window = parts.get::<TerminalWindow>();
    window.hear(parts, ports);
    // Left to the old window: a window without a host cannot hold its shells.
    if !window.has_host() {
        return Task::ready(());
    }
    window.writer_gone().set(adopted.writer_gone);
    let Some(&host) = adopted.alive.iter().find(|process| process.pid == host_pid) else {
        window.keep_of_gone_host(sessions);
        return Task::ready(());
    };
    let other = OtherWindow { socket, host, writer: adopted.writer, sessions, ports: ports.clone(), placement };
    let take = other.take(adopted.until);
    // No tab says that its shell is not back before the take could be answered.
    let take_by = adopted.give_up.max(adopted.until.max(Instant::now()) + TAKE_ANSWERED);
    let taken = window.take_host(take, take_by, other.sessions.clone());
    // Nothing is sent: the answer is the sender's drop.
    let (attaching, attached) = oneshot::channel::<()>();
    // Not a part of the wait below: a take answered after `give_up` still gives every session its tab.
    give_tabs_when(taken, &window, &other, attaching, cx);
    window.hand_over_of(other);
    cx.spawn(async move |cx| {
        let left = adopted.give_up.saturating_duration_since(Instant::now());
        select(attached, cx.background_executor().timer(left)).await;
    })
}

/// What the state line names, for the take the restart asked and for those the user asks.
pub(crate) struct OtherWindow {
    socket: String,
    host: Process,
    /// The window that wrote the line.
    writer: Process,
    sessions: Vec<KeptSession>,
    ports: Ports,
    placement: Placement,
}

impl OtherWindow {
    pub(crate) fn host(&self) -> Process {
        self.host
    }

    pub(crate) fn writer(&self) -> Process {
        self.writer
    }

    fn take(&self, until: Instant) -> Take {
        Take { socket: self.socket.clone(), host_pid: self.host.pid, recorded_start: self.host.start, until }
    }
}

/// Asks one take for all the tabs that wait for the old window, and none without such a tab: while one is under way
/// they wait for their shells. A session that no tab waits for gets one when the take has answered.
pub(crate) fn take_again(window: &Rc<TerminalWindow>, cx: &mut App) {
    let tabs = window.tabs_in_old_window(cx);
    let Some(other) = window.other_window().filter(|_| !tabs.is_empty()) else { return };
    let waiting: HashSet<(u32, u32)> = tabs.iter().map(|(_, session, ..)| *session).collect();
    let without_tab = other.sessions.iter().filter(|session| !waiting.contains(&(session.id, session.shell_pid)));
    let without_tab = without_tab.cloned().collect();
    let pressed = Instant::now();
    let take = other.take(pressed + TAKE_LIMIT);
    let taken = window.take_host(take, pressed + ATTACH_GIVE_UP, without_tab);
    for (tab, (session, shell_pid), folder, open_file) in tabs {
        let asked = window.ask_attach(session, shell_pid, &folder, open_file, cx);
        tab.update(cx, |tab, cx| tab.wait_again(asked, cx));
    }
    window.kept_are_the_users(cx);
    window.tell_not_back(cx);
    give_tabs_when(taken, window, &other, (), cx);
}

/// Gives the tabs when `taken` is answered; `done` is dropped once every attach asked by then is answered.
fn give_tabs_when(
    taken: Ticket<Restored>,
    window: &Rc<TerminalWindow>,
    other: &OtherWindow,
    done: impl Sized + 'static,
    cx: &mut App,
) {
    let named = other.sessions.iter().map(|session| (session.id, session.shell_pid)).collect();
    let (window, ports, placement) = (Rc::downgrade(window), other.ports.clone(), other.placement.clone());
    cx.spawn(async move |cx| {
        let _done = done;
        taken.await;
        // The kept layout was brought back in the update that asked for the take: its tabs have asked by now.
        cx.update(|cx| {
            if let Some(window) = window.upgrade().filter(|window| window.is_taken_late()) {
                window.kept_are_the_users(cx);
            }
            give_tabs(&window, &named, &ports, &placement, cx);
        });
        // The restore thread answers in the order asked: this is behind every attach asked by now.
        let Some(settled) = window.upgrade().map(|window| window.restore(Restore::Settled)) else { return };
        settled.await;
    })
    .detach();
}

/// Gives a tab to every session of the other window that no tab has asked for, so that the restore ends no shell.
/// Without a folder there is nothing to give it in: opening one would end the tabs, so the sessions wait for theirs.
fn give_tabs(
    window: &Weak<TerminalWindow>,
    named: &HashSet<(u32, u32)>,
    ports: &Ports,
    placement: &Placement,
    cx: &mut App,
) {
    let Some(window) = window.upgrade() else { return };
    let (Some(folder), Some(listed)) = (window.folder(), window.listed()) else { return };
    let unasked = window.take_unasked();
    let labels: Vec<String> = unasked.iter().map(|session| session.label.clone()).collect();
    for (at, session) in unasked.into_iter().enumerate() {
        let later = &labels[at + 1..];
        add_tab(placement, cx, |ended, cx| {
            let ports = ports.clone();
            crate::kept_item(&session.label, later, Some(&session), &folder, window.clone(), ports, ended, cx)
        });
    }
    for (id, shell_pid) in listed.into_iter().filter(|listed| !named.contains(listed)) {
        add_tab(placement, cx, |ended, cx| {
            let title = window.take_name(&[], cx);
            let asked = window.ask_attach(id, shell_pid, &folder, ports.open_file.clone(), cx);
            TerminalItem::new(title, window.clone(), ports.clone(), ended, None, asked, cx)
        });
    }
}

fn add_tab(placement: &Placement, cx: &mut App, make: impl FnOnce(ItemEnded, &mut App) -> TerminalItem) {
    let key = Rc::new(Cell::new(None));
    let ended = ItemEnded::new({
        let (key, placement) = (key.clone(), placement.clone());
        move |cx| {
            if let Some(key) = key.get() {
                placement.close(key, cx);
            }
        }
    });
    let item = make(ended, cx);
    let mode = AddMode { pinned: false, preview: false, focus: false };
    match placement.add(Box::new(item), mode, cx) {
        Ok(placed) => key.set(Some(placed)),
        Err(_) => log::warn!("terminal host: a kept terminal got no tab"),
    }
}

/// A window without a living shell has nothing left to hand over.
fn taken(parts: &WindowParts, cx: &App) -> bool {
    let window = parts.get::<TerminalWindow>();
    let link_taken = window.adopted().is_some_and(|link| link.is_taken());
    window.tabs_and_openers().iter().all(|(tab, _)| {
        let tab = tab.read(cx);
        match tab.session(cx) {
            Some(session) => session.taken(),
            None => link_taken || tab.waits_for().is_none(),
        }
    })
}

fn over(parts: &WindowParts, why: Over, cx: &mut App) {
    let window = parts.get::<TerminalWindow>();
    // Before the silence ends: a link taken during the hand-over is heard of by the tabs it ends.
    window.late.over(why);
    window.end_silence(cx);
    window.set_handing_over(false);
}

/// What a program that can take `keeps` gets of the window's living shells, or what a restart does to them instead.
fn kept_state(keeps: &[Keeps], parts: &WindowParts, cx: &App) -> Result<StateLine, Impact> {
    let row = |id: &str| keeps.iter().find(|kept| kept.component == id);
    // Before the shells: with this part off they end wherever they run.
    if row(crate::COMPONENT.id).is_none() {
        return Err(Impact::EndsWithout(crate::COMPONENT.id));
    }
    let window = parts.get::<TerminalWindow>();
    let (adopted, listed) = (window.adopted(), window.listed());
    let mut one_link: Option<&HostLink> = None;
    let mut sessions = Vec::new();
    for (tab, opened_by) in window.tabs_and_openers() {
        let tab = tab.read(cx);
        let (link, id, shell_pid) = match shell_of(tab, adopted.as_deref(), listed.as_deref(), cx) {
            Shell::None => continue,
            Shell::Unreached => return Err(Impact::Ends),
            Shell::On { link, id, pid } => (link, id, pid),
        };
        if one_link.is_some_and(|one| !ptr::eq(one, link)) {
            return Err(Impact::Ends);
        }
        one_link = Some(link);
        sessions.push(kept_session(tab, opened_by, id, shell_pid));
    }
    let link = one_link.filter(|link| !link.is_lost() && !link.is_taken()).ok_or(Impact::Ends)?;
    // Both rows: the next window needs this part and the one whose program holds the shells.
    let host = window.host_component().ok_or(Impact::Ends)?;
    // A missing row before another version: the part that goes off is then the reason.
    if row(host).is_none() {
        return Err(Impact::EndsWithout(host));
    }
    if [crate::COMPONENT.id, host].into_iter().filter_map(row).any(|kept| kept.version != PROTOCOL) {
        return Err(Impact::EndsBecause(OTHER_HOST));
    }
    state_line(link, sessions).ok_or(Impact::Ends)
}

/// Who has a terminal, as the next window is to treat it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    User,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptSession {
    pub id: u32,
    pub shell_pid: u32,
    pub label: String,
    /// Empty for a terminal of the user.
    pub agent: String,
    pub hand: Hand,
    /// The user opened it and gave it to the agents.
    pub given: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateLine {
    pub protocol: u32,
    pub host_pid: u32,
    /// The host's socket, a file name in the runtime folder.
    pub socket: String,
    pub sessions: Vec<KeptSession>,
}

impl StateLine {
    /// The state with its texts cut to what `decode` reads; none for more sessions than it reads.
    pub fn bounded(mut self) -> Option<Self> {
        if self.sessions.len() > MOST_SESSIONS {
            return None;
        }
        for session in &mut self.sessions {
            session.label = label_of(&session.label);
            session.agent = session.agent.chars().filter(|c| !c.is_control()).take(LONGEST_AGENT_NAME).collect();
        }
        Some(self)
    }

    pub fn encode(&self) -> String {
        let mut line = head(self.protocol, self.host_pid, &self.socket);
        for KeptSession { id, shell_pid, label, agent, hand, given } in &self.sessions {
            let hand = match (hand, given) {
                (Hand::User, false) => "u",
                (Hand::Agent, false) => "a",
                (Hand::User, true) => "ug",
                (Hand::Agent, true) => "ag",
            };
            write_session(&mut line, *id, *shell_pid, label, agent, hand);
        }
        line
    }

    /// Only what `encode` writes is read, save that a damaged agent is none and a damaged hand is the user's and
    /// not given; anything else is no state at all.
    pub fn decode(line: &str) -> Option<Self> {
        let mut rest = line;
        if word(&mut rest) != FORMAT {
            return None;
        }
        let protocol = word(&mut rest).parse().ok()?;
        let host_pid = word(&mut rest).parse().ok()?;
        let socket = word(&mut rest);
        if socket.is_empty() || socket.contains(['/', '\\']) || socket.contains("..") {
            return None;
        }
        let mut written = head(protocol, host_pid, socket);
        let mut sessions = Vec::new();
        let mut ids = HashSet::new();
        while !rest.is_empty() {
            let session = KeptSession::read(&mut rest, &mut written)?;
            if sessions.len() == MOST_SESSIONS || !ids.insert(session.id) {
                return None;
            }
            sessions.push(session);
        }
        // One spelling of each value: no sign or leading zero in a number, one space between fields, none after.
        (written == line).then(|| Self { protocol, host_pid, socket: socket.into(), sessions })
    }
}

impl KeptSession {
    /// `written` gets the fields as they stood, so that a damaged one does not count against the line's spelling.
    fn read(rest: &mut &str, written: &mut String) -> Option<Self> {
        let id = word(rest).parse().ok()?;
        let shell_pid = word(rest).parse().ok()?;
        let label = text(rest)?;
        let agent = text(rest)?;
        let hand = word(rest);
        let shown = label_of(label);
        // Characters that turn the writing direction are left out, not refused: an older version wrote them.
        let refused = shown.is_empty() || label.contains(char::is_control) || label.chars().count() > LONGEST_LABEL;
        // A line end after the last field is damage to the line, not to its hand.
        if refused || hand.ends_with('\n') {
            return None;
        }
        write_session(written, id, shell_pid, label, agent, hand);
        let damaged = agent.chars().count() > LONGEST_AGENT_NAME || agent.contains(char::is_control);
        let agent = if damaged { String::new() } else { agent.into() };
        let (hand, given) = match hand {
            "a" => (Hand::Agent, false),
            "ag" => (Hand::Agent, true),
            "ug" => (Hand::User, true),
            _ => (Hand::User, false),
        };
        Some(Self { id, shell_pid, label: shown, agent, hand, given })
    }
}

fn head(protocol: u32, host_pid: u32, socket: &str) -> String {
    format!("{FORMAT} {protocol} {host_pid} {socket}")
}

fn write_session(line: &mut String, id: u32, shell_pid: u32, label: &str, agent: &str, hand: &str) {
    let (label_length, agent_length) = (label.len(), agent.len());
    // Writing to a `String` does not fail.
    let _ = write!(line, " {id} {shell_pid} {label_length}:{label} {agent_length}:{agent} {hand}");
}

fn word<'a>(rest: &mut &'a str) -> &'a str {
    let (word, after) = rest.split_once(' ').unwrap_or((rest, ""));
    *rest = after;
    word
}

/// The next `<length>:<text>` field; none when the text is shorter than its length or the length ends inside a letter.
fn text<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let (length, after) = rest.split_once(':')?;
    let (text, after) = after.split_at_checked(length.parse().ok()?)?;
    *rest = after.strip_prefix(' ').unwrap_or(after);
    Some(text)
}
