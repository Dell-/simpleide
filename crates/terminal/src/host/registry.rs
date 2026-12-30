//! What the host knows of its shells and of who owns them, and the rules that change it. Each rule that looks at the
//! sender of a command and acts on it is one step under the registry's lock, and none takes a shell's relay lock
//! there: a window that stopped reading holds that one, and the whole host would stand still behind it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::net::Shutdown;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use super::StopHandle;
use super::mark;
use super::shell::Shell;
use crate::os::{Stream, inheritance_lock, path_from_bytes, peer_closed};
use crate::protocol::{Message, NotStartedReason, Role, SessionInfo, write_message};
use crate::values::{Running, Size};

/// How many shells a host holds, the ended ones it still keeps included.
const MAX_SESSIONS: usize = 128;
/// How long `Taken` may take to reach the former owner, the wait for its writer included.
const TAKEN_LIMIT: Duration = Duration::from_millis(200);

/// The window that owns the shells: the control connection whose loss ends them (or leaves them, when orphaned).
pub(super) struct Owner {
    connection: u64,
    writer: Arc<Writer>,
}

/// The sending side of a control connection: one message at a time.
pub(super) type Writer = Mutex<Arc<Stream>>;

struct DataRecord {
    connection: u64,
    /// `Attached` and its part are out.
    served: bool,
}

struct Entry {
    shell: Arc<Shell>,
    data: Option<DataRecord>,
    /// `Spawned` is out, so `Exited` may follow.
    announced: bool,
    /// Told to end, by `End`, `EndAll` or the host's own end.
    ending: bool,
    /// The exit status of a shell that has ended and is still here.
    ended: Option<i32>,
    /// From a `Take` until an attach has its replay out: an end with no attach under way is reported, not held. The
    /// new window would take the replay of a held shell for its success and close the tab at the end that follows.
    taken: bool,
}

impl Entry {
    fn is_attached(&self) -> bool {
        self.data.as_ref().is_some_and(|data| data.served)
    }

    /// An ended shell of a window that has not seen its output yet is kept for the attach that shows it.
    fn keeps(&self, owned: bool) -> bool {
        owned && !self.ending && !(self.taken && self.data.is_none()) && !self.is_attached()
    }
}

#[derive(Default)]
pub(super) struct Registry {
    shells: BTreeMap<u32, Entry>,
    owner: Option<Owner>,
    /// Some connection has owned the shells: `Open` makes no other one the owner.
    had_owner: bool,
    /// When the owner was lost, while nobody has taken the shells since.
    lost: Option<Instant>,
    /// The connections that lost the shells to a `Take`.
    former: HashSet<u64>,
    /// The host is going: it takes no owner and starts no shell.
    ending: bool,
}

impl Registry {
    /// How long until the host is to be looked at again: zero ends it, none waits for a stop or the host's end.
    /// `orphan` is also the longest sleep under an owner: a loss during it falls due no sooner, so `lose` wakes nobody.
    pub fn time_left(&self, first_owner: Instant, orphan: Option<Duration>) -> Option<Duration> {
        let for_first_owner = (!self.had_owner).then(|| first_owner.saturating_duration_since(Instant::now()));
        let for_next_owner = orphan.map(|limit| self.lost.map_or(limit, |lost| limit.saturating_sub(lost.elapsed())));
        for_first_owner.into_iter().chain(for_next_owner).min()
    }

    pub fn is_empty(&self) -> bool {
        self.shells.is_empty()
    }

    pub fn mark_ending(&mut self) {
        self.ending = true;
    }

    fn is_owner(&self, connection: u64) -> bool {
        self.owner.as_ref().is_some_and(|owner| owner.connection == connection)
    }

    fn infos<'a>(entries: impl Iterator<Item = (&'a u32, &'a Entry)>) -> Vec<SessionInfo> {
        entries.map(|(id, entry)| entry.shell.info(*id)).collect()
    }
}

/// An open connection, to shut it from outside its thread. Its socket is shared, not duplicated: a full host must
/// stay within the open files a process is allowed.
pub(super) struct Connection {
    pub stream: Arc<Stream>,
    /// A data connection, and its mark of having been shut by a `Take`.
    pub data: Option<Arc<AtomicBool>>,
}

pub(super) struct Shared {
    pub registry: Mutex<Registry>,
    /// Notified when the last shell leaves `registry`.
    pub emptied: Condvar,
    pub stop: StopHandle,
    pub uid: u32,
    pub orphan: Option<Duration>,
    /// The file that says, while it is there, that this host has no owner; none without `orphan`. Made and removed
    /// under the lock of `registry`, so that a loss and a take at once cannot leave it on an owned host.
    pub mark: Option<PathBuf>,
    /// Every open connection that counts. Locked after `registry`, never before it.
    pub connections: Mutex<HashMap<u64, Connection>>,
    pub next_connection: AtomicU64,
    #[cfg(feature = "test-support")]
    pub shell_arguments: Vec<String>,
}

fn write_to(mut stream: &Stream, message: &Message) -> io::Result<()> {
    write_message(&mut stream, message)
}

pub(super) fn send(writer: &Writer, message: &Message) -> io::Result<()> {
    write_to(&writer.lock().unwrap(), message)
}

impl Shared {
    pub fn registry(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap()
    }

    pub fn unmark(&self) {
        if let Some(mark) = &self.mark {
            mark::remove(mark);
        }
    }

    /// `Open`: the first owner of a host that is not ending; `false` for any other.
    pub fn open(&self, connection: u64, writer: &Arc<Writer>) -> bool {
        let mut registry = self.registry();
        if registry.ending || registry.had_owner {
            return false;
        }
        registry.had_owner = true;
        registry.owner = Some(Owner { connection, writer: writer.clone() });
        true
    }

    /// `Spawn`, `Resize`, `End` or `EndAll`; `false` closes the connection.
    pub fn command(self: &Arc<Self>, connection: u64, writer: &Writer, message: Message) -> bool {
        let registry = self.registry();
        if !registry.is_owner(connection) {
            // A former owner stays until its `Taken` is out; what it still says is ignored.
            return registry.former.contains(&connection);
        }
        match message {
            Message::Spawn { session, shell, folder, env, size } => {
                let reply = self.spawn(registry, session, &shell, folder, env, size);
                let started = matches!(reply, Message::Spawned { .. });
                let sent = send(writer, &reply).is_ok();
                if started {
                    self.announce(session);
                }
                return sent;
            }
            Message::Resize { session, size } => {
                if let Some(entry) = registry.shells.get(&session).filter(|entry| entry.ended.is_none()) {
                    entry.shell.resize(size);
                }
            }
            Message::End { session } => self.end_shells(registry, Some(session)),
            Message::EndAll => self.end_shells(registry, None),
            _ => return false,
        }
        true
    }

    /// The registry stays locked until the shell is listed, so that a shell that ends at once finds its entry.
    fn spawn(
        self: &Arc<Self>,
        mut registry: MutexGuard<'_, Registry>,
        session: u32,
        shell: &str,
        folder: Vec<u8>,
        env: Vec<(String, String)>,
        size: Size,
    ) -> Message {
        let not_started = |reason| Message::NotStarted { session, reason };
        if registry.ending || self.stop.is_requested() || registry.shells.contains_key(&session) {
            return not_started(NotStartedReason::Other);
        }
        if registry.shells.len() >= MAX_SESSIONS {
            return not_started(NotStartedReason::Limit);
        }
        let shared = self.clone();
        let env = env.into_iter().collect();
        let folder = path_from_bytes(folder);
        let no_accept = inheritance_lock();
        let started = Shell::start(shell, &folder, env, size, move |status| shared.ended(session, status));
        drop(no_accept);
        match started {
            Ok(shell) => {
                let shell_pid = shell.info(session).shell_pid;
                let entry = Entry { shell, data: None, announced: false, ending: false, ended: None, taken: false };
                registry.shells.insert(session, entry);
                Message::Spawned { session, shell_pid }
            }
            Err(error) => not_started(match error.kind() {
                io::ErrorKind::NotFound => NotStartedReason::NotFound,
                io::ErrorKind::PermissionDenied => NotStartedReason::Denied,
                _ => NotStartedReason::Other,
            }),
        }
    }

    /// `Spawned` is out: a shell that ended before it may be reported now.
    fn announce(&self, session: u32) {
        let mut registry = self.registry();
        let owned = registry.owner.is_some();
        let Some(entry) = registry.shells.get_mut(&session) else {
            return;
        };
        entry.announced = true;
        if let Some(status) = entry.ended.filter(|_| !entry.keeps(owned)) {
            self.report(registry, session, status);
        }
    }

    /// The shell has ended and its output is relayed.
    fn ended(&self, session: u32, status: i32) {
        let mut registry = self.registry();
        let owned = registry.owner.is_some();
        let Some(entry) = registry.shells.get_mut(&session) else {
            return;
        };
        entry.ended = Some(status);
        if entry.announced && !entry.keeps(owned) {
            self.report(registry, session, status);
        }
    }

    /// Frees an ended shell and tells the owner; the host stops if nothing keeps it.
    fn report(&self, mut registry: MutexGuard<'_, Registry>, session: u32, status: i32) {
        if registry.shells.get(&session).is_none_or(|entry| entry.ended.is_none()) {
            return;
        }
        registry.shells.remove(&session);
        let done = registry.shells.is_empty() && registry.owner.is_none();
        // With the host itself going, the end of the connection says it: an `Exited` would read as the shell's own end.
        let owner = registry.owner.as_ref().filter(|_| !registry.ending).map(|owner| owner.writer.clone());
        if done {
            registry.mark_ending();
        }
        if registry.shells.is_empty() {
            self.emptied.notify_all();
        }
        drop(registry);
        if let Some(writer) = owner {
            // An error means the window is gone; its connection's end is handled by its own thread.
            let _ = send(&writer, &Message::Exited { session, status });
        }
        if done {
            self.stop.finish();
        }
    }

    /// Tells the shell `only`, or every shell, to end; one that had ended already is reported and freed.
    pub fn end_shells(&self, mut registry: MutexGuard<'_, Registry>, only: Option<u32>) {
        let mut kept = Vec::new();
        let mut told = Vec::new();
        for (&session, entry) in &mut registry.shells {
            if only.is_some_and(|only| only != session) {
                continue;
            }
            match entry.ended {
                // Its pid is never signalled again.
                Some(status) if entry.announced => kept.push((session, status)),
                Some(_) => {}
                None if !entry.ending => told.push(entry.shell.clone()),
                None => {}
            }
            entry.ending = true;
        }
        drop(registry);
        // Outside the lock: ending a shell starts a thread, and a failure under the lock would poison it.
        told.iter().for_each(|shell| shell.end());
        for (session, status) in kept {
            self.report(self.registry(), session, status);
        }
    }

    /// The control connection `connection` has gone; if it was the owner's, the shells end unless orphaned.
    pub fn lose(&self, connection: u64) {
        let mut registry = self.registry();
        if !registry.is_owner(connection) {
            return;
        }
        registry.owner = None;
        // Nobody is left to show an ended shell to.
        registry.shells.retain(|_, entry| entry.ended.is_none());
        if registry.shells.is_empty() {
            self.emptied.notify_all();
        } else if self.orphan.is_some() {
            registry.lost = Some(Instant::now());
            // A host that is ending has removed its mark, or is about to.
            if let Some(mark) = self.mark.as_ref().filter(|_| !registry.ending) {
                mark::make(mark);
            }
            return;
        }
        registry.mark_ending();
        self.end_shells(registry, None);
        self.stop.finish();
    }

    /// `Take`: the sender becomes the owner and gets `Sessions`; `false` closes its connection.
    pub fn take(&self, connection: u64, role: Role, stream: &Stream, writer: &Arc<Writer>) -> bool {
        if role == Role::Inspect {
            return false;
        }
        let mut registry = self.registry();
        if registry.former.contains(&connection) {
            return true;
        }
        if registry.ending {
            return false;
        }
        if registry.is_owner(connection) {
            let sessions = Registry::infos(registry.shells.iter().filter(|(_, entry)| !entry.ending));
            drop(registry);
            return send(writer, &Message::Sessions(sessions)).is_ok();
        }
        if peer_closed(stream) {
            return false;
        }
        self.shut_data_connections();
        let former = registry.owner.replace(Owner { connection, writer: writer.clone() });
        if let Some(former) = &former {
            registry.former.insert(former.connection);
        }
        registry.had_owner = true;
        registry.lost = None;
        self.unmark();
        // Held for the former owner, which will not show them now.
        registry.shells.retain(|_, entry| entry.ended.is_none());
        for entry in registry.shells.values_mut() {
            entry.taken = true;
            // The former owner's connection, shut above, is no attach under way.
            entry.data = None;
        }
        let sessions = Registry::infos(registry.shells.iter().filter(|(_, entry)| !entry.ending));
        // Locked before the registry is let go, so that no `Exited` overtakes `Sessions`; nobody else writes to a
        // connection that was not the owner, so this never waits.
        let out = writer.lock().unwrap();
        drop(registry);
        let sent = write_to(&out, &Message::Sessions(sessions)).is_ok();
        drop(out);
        if let Some(former) = former {
            self.say_taken(former);
        }
        sent
    }

    /// Shuts the former owner's data connections, which also ends a write that it does not take; they count no more.
    fn shut_data_connections(&self) {
        self.connections.lock().unwrap().retain(|_, connection| {
            let Some(shut) = &connection.data else {
                return true;
            };
            shut.store(true, Ordering::SeqCst);
            // An error means the connection is closed already.
            let _ = connection.stream.shutdown(Shutdown::Both);
            false
        });
    }

    /// `Taken` to the former owner, then the end of its connection, within `TAKEN_LIMIT` whatever it reads.
    fn say_taken(&self, former: Owner) {
        let deadline = Instant::now() + TAKEN_LIMIT;
        loop {
            match former.writer.try_lock() {
                Ok(writer) => {
                    let left = deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
                    // An error of either means the former owner reads "host lost" instead.
                    let _ = writer.set_write_timeout(Some(left));
                    let _ = write_to(&writer, &Message::Taken);
                    break;
                }
                // A reply blocked on this full connection holds the writer; the shutdown below frees it.
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
        if let Some(connection) = self.connections.lock().unwrap().get(&former.connection) {
            let _ = connection.stream.shutdown(Shutdown::Both);
        }
    }

    /// Records a data connection of `session` if `owner` is the owner now; the shell to attach it to.
    pub fn record_data(&self, connection: u64, session: u32, owner: u64, shut: &Arc<AtomicBool>) -> Option<Arc<Shell>> {
        let mut registry = self.registry();
        if !registry.is_owner(owner) {
            return None;
        }
        let entry = registry.shells.get_mut(&session)?;
        entry.data = Some(DataRecord { connection, served: false });
        if let Some(open) = self.connections.lock().unwrap().get_mut(&connection) {
            open.data = Some(shut.clone());
        }
        Some(entry.shell.clone())
    }

    /// The attach's reply is out. `Some(status)`: the shell ended before that, so its connection ends here.
    pub fn served(&self, connection: u64, session: u32) -> Option<i32> {
        let mut registry = self.registry();
        let entry = registry.shells.get_mut(&session)?;
        let data = entry.data.as_mut().filter(|data| data.connection == connection)?;
        data.served = true;
        entry.taken = false;
        entry.ended.filter(|_| entry.announced && entry.is_attached())
    }

    /// The connection is over; an end that was held for its attach is reported if that attach failed.
    pub fn forget_data(&self, connection: u64, session: u32) {
        let mut registry = self.registry();
        let owned = registry.owner.is_some();
        let Some(entry) = registry.shells.get_mut(&session) else {
            return;
        };
        if entry.data.as_ref().is_none_or(|data| data.connection != connection) {
            return;
        }
        entry.data = None;
        if let Some(status) = entry.ended.filter(|_| entry.announced && !entry.keeps(owned)) {
            self.report(registry, session, status);
        }
    }

    pub fn report_kept(&self, session: u32, status: i32) {
        self.report(self.registry(), session, status);
    }

    /// The shell of a session that has not ended; `Err` says whether the session is known at all.
    fn running_shell(&self, session: u32) -> Result<Arc<Shell>, bool> {
        match self.registry().shells.get(&session) {
            Some(entry) if entry.ended.is_none() => Ok(entry.shell.clone()),
            entry => Err(entry.is_some()),
        }
    }

    pub fn running(&self, session: u32) -> Running {
        match self.running_shell(session) {
            Ok(shell) => shell.running(),
            Err(true) => Running::Idle,
            Err(false) => Running::Unknown,
        }
    }

    pub fn folders(&self, session: u32) -> Vec<Vec<u8>> {
        self.running_shell(session).map(|shell| shell.folders()).unwrap_or_default()
    }

    pub fn sessions(&self) -> Vec<SessionInfo> {
        Registry::infos(self.registry().shells.iter())
    }
}
