//! The window's agents: the user's paths, what the search found, and what the user's shell answered.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::sync::Arc;

use contract::LaunchFacts;
use gpui_kit::base::async_util::{Receiver, unbounded};
use gpui_kit::{AppContext as _, Context, Subscription, Task, Window};
use terminal::lookup::{self, AskedPath, Env, Fault, Found, System};
use workbench::places::Places;

use super::paths::Written;
use super::{KNOWN, Known, paths};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    NotFound,
    Found(Found),
    /// The user's path, in place of whatever `default` the search finds without it.
    Given {
        /// As the user wrote it.
        text: String,
        file: PathBuf,
        command: String,
        default: Option<Found>,
    },
    /// The user's path cannot start a program; `default` is not started in its place.
    GivenUnusable {
        text: String,
        fault: Fault,
        default: Option<Found>,
    },
}

/// What brings back the line an agent had in the user's file.
#[derive(Clone)]
pub(crate) struct Undo {
    pub(crate) id: &'static str,
    line: Option<Vec<u8>>,
    /// The line the change left.
    wrote: Option<Vec<u8>>,
}

pub(crate) enum Done {
    Changed(Undo),
    Same,
    /// Of an Undo: the line is no longer the one its change left.
    ChangedSince,
}

pub(crate) enum GiveError {
    Fault(Fault),
    CannotSave { path: PathBuf, reason: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shell {
    NotAskedYet,
    Asking,
    Answered,
    NoAnswer,
    NotAsked,
}

pub(crate) struct Agents {
    launch: Arc<dyn LaunchFacts>,
    /// One for each of `KNOWN`, in its order.
    rows: Vec<Row>,
    /// The file of the user's paths and why it could not be read.
    cannot_read: Option<(PathBuf, String)>,
    shell: Shell,
    /// The shell's last answer.
    shell_path: Option<OsString>,
    /// Where the question ended, held until the look that uses the answer has its rows.
    answered: Option<Shell>,
    /// A later look drops an earlier one, so an older result never replaces a newer one.
    looking: Option<Task<()>>,
    activation: Option<Subscription>,
    /// Closes when the latest change of the file has ended.
    last_change: Option<Receiver<()>>,
}

impl Agents {
    /// Starts nothing and reads nothing.
    pub(crate) fn new(launch: Arc<dyn LaunchFacts>) -> Agents {
        Agents {
            launch,
            rows: vec![Row::NotFound; KNOWN.len()],
            cannot_read: None,
            shell: Shell::NotAskedYet,
            shell_path: None,
            answered: None,
            looking: None,
            activation: None,
            last_change: None,
        }
    }

    /// Reads the user's paths and searches again with the shell's last answer, on the background executor; notifies
    /// when what it shows differs.
    pub(crate) fn look(&mut self, cx: &mut Context<Self>) {
        let (launch, shell_path) = (self.launch.clone(), self.shell_path.clone());
        let found = cx.background_spawn(async move { look_up(&*launch, shell_path.as_deref()) });
        self.looking = Some(cx.spawn(async move |this, cx| {
            let (rows, cannot_read) = found.await;
            let _ = this.update(cx, |this, cx| {
                let differs = this.rows != rows || this.cannot_read != cannot_read || this.answered.is_some();
                (this.rows, this.cannot_read) = (rows, cannot_read);
                this.shell = this.answered.take().unwrap_or(this.shell);
                if differs {
                    cx.notify();
                }
            });
        }));
    }

    /// Saves `text` as the agent's path after `lookup::given` accepted it; `None` goes back to the default. The rows
    /// have the change when the task ends.
    pub(crate) fn give(&mut self, id: &'static str, text: Option<String>, cx: &mut Context<Self>) -> Task<Result<Done, GiveError>> {
        self.write_then_look(
            move |launch| {
                if let Some(text) = &text {
                    let home = home_of(launch);
                    lookup::given(System::running(), text, home.as_deref()).map_err(GiveError::Fault)?;
                }
                write(launch, id, text.map(String::into_bytes), None)
            },
            cx,
        )
    }

    /// Puts the earlier line back as it was, without a check: the file had it.
    pub(crate) fn undo(&mut self, undo: Undo, cx: &mut Context<Self>) -> Task<Result<Done, GiveError>> {
        self.write_then_look(move |launch| write(launch, undo.id, undo.line, Some(undo.wrote)), cx)
    }

    /// One change at a time, in the order they were made.
    fn write_then_look(
        &mut self,
        write: impl FnOnce(&dyn LaunchFacts) -> Result<Done, GiveError> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<Done, GiveError>> {
        let (launch, shell_path) = (self.launch.clone(), self.shell_path.clone());
        let (ends, ended) = unbounded::<()>();
        let before = self.last_change.replace(ended);
        cx.spawn(async move |this, cx| {
            // Nothing is sent: it closes when this change ends.
            let _ends = ends;
            if let Some(before) = before {
                let _ = before.recv().await;
            }
            let done = cx.background_spawn(async move {
                let done = write(&*launch)?;
                Ok((done, look_up(&*launch, shell_path.as_deref())))
            });
            let (done, (rows, cannot_read)) = done.await?;
            let _ = this.update(cx, |this, cx| {
                (this.rows, this.cannot_read) = (rows, cannot_read);
                cx.notify();
                // An older look still in flight would put the earlier rows back.
                this.look(cx);
            });
            Ok(done)
        })
    }

    /// Asks the shell once more, then looks; nothing while a question runs.
    pub(crate) fn ask_shell(&mut self, cx: &mut Context<Self>) {
        if self.shell == Shell::Asking {
            return;
        }
        let home = self.launch.var("HOME");
        if lookup::shell_home(System::running(), home.as_deref()).is_none() {
            self.shell = Shell::NotAsked;
            cx.notify();
            self.look(cx);
            return;
        }
        self.shell = Shell::Asking;
        cx.notify();
        let launch = self.launch.clone();
        let (answer, answered) = unbounded();
        // The question blocks, so it gets no worker of the executor.
        // A thread that does not start, or ends early, drops `answer`: that is no answer too.
        let _ = std::thread::Builder::new().name("shell-path".into()).spawn(move || {
            let shell = lookup::shell_of(&|name| launch.var(name));
            let _ = answer.try_send(lookup::path_of_shell(&shell, &launch.vars(), lookup::BOUND));
        });
        cx.spawn(async move |this, cx| {
            let asked = answered.recv().await.unwrap_or(AskedPath::NoAnswer);
            let _ = this.update(cx, |this, cx| {
                this.answered = Some(match asked {
                    AskedPath::Answered(path) => {
                        this.shell_path = Some(path);
                        Shell::Answered
                    }
                    AskedPath::NoAnswer => Shell::NoAnswer,
                    AskedPath::NotAsked => Shell::NotAsked,
                });
                this.look(cx);
            });
        })
        .detach();
    }

    /// Looks each time `window` becomes active again; one observer, whoever calls first.
    pub(crate) fn look_when_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.activation.is_none() {
            self.activation = Some(cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.look(cx);
                }
            }));
        }
    }

    pub(crate) fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The file of the user's paths and the reason, when it could not be read.
    pub(crate) fn cannot_read(&self) -> Option<(PathBuf, String)> {
        self.cannot_read.clone()
    }

    /// What a drawn path shows as `~`.
    pub(crate) fn home(&self) -> Option<PathBuf> {
        home_of(&*self.launch)
    }

    /// A variable of the environment the agents are looked for in.
    pub(crate) fn var(&self, name: &str) -> Option<OsString> {
        self.launch.var(name)
    }

    pub(crate) fn has_earlier_answer(&self) -> bool {
        self.shell_path.is_some()
    }

    pub(crate) fn shell(&self) -> Shell {
        self.shell
    }
}

/// Writes to the disk, so not on the UI thread.
fn write(
    launch: &dyn LaunchFacts,
    id: &'static str,
    line: Option<Vec<u8>>,
    over: Option<Option<Vec<u8>>>,
) -> Result<Done, GiveError> {
    let home = launch.app_home().map_err(|reason| GiveError::CannotSave { path: paths::FILE.name.into(), reason })?;
    let written = paths::write(&Places::at(&home), id, line.clone(), over)
        .map_err(|error| GiveError::CannotSave { path: error.path().to_path_buf(), reason: error.reason() })?;
    Ok(match written {
        Written::Changed(earlier) => Done::Changed(Undo { id, line: earlier, wrote: line }),
        Written::Same => Done::Same,
        Written::ChangedSince => Done::ChangedSince,
    })
}

fn home_of(launch: &dyn LaunchFacts) -> Option<PathBuf> {
    lookup::home(System::running(), &|name| launch.var(name))
}

/// The rows and why the user's paths could not be read. Reads the disk, so not on the UI thread.
fn look_up(launch: &dyn LaunchFacts, shell_path: Option<&OsStr>) -> (Vec<Row>, Option<(PathBuf, String)>) {
    let (given, cannot_read) = match launch.app_home().map(|home| paths::read(&Places::at(&home))) {
        Ok(Ok(given)) => (given, None),
        Ok(Err(error)) => (Vec::new(), Some((error.path().to_path_buf(), error.reason()))),
        // Without the app's folder there is no file.
        Err(_) => (Vec::new(), None),
    };
    let system = System::running();
    let env = Env { system, var: &|name| launch.var(name), shell_path };
    let found = lookup::search(&KNOWN.map(|known| known.programs), &env);
    let home = home_of(launch);
    let row = |(known, default): (&Known, Option<Found>)| {
        let Some((_, text)) = given.iter().find(|(id, _)| id == known.id) else {
            return default.map_or(Row::NotFound, Row::Found);
        };
        match lookup::given(system, text, home.as_deref()) {
            Ok(file) => {
                Row::Given { text: text.clone(), command: lookup::command_of(system, &file), file, default }
            }
            Err(fault) => Row::GivenUnusable { text: text.clone(), fault, default },
        }
    };
    (KNOWN.iter().zip(found).map(row).collect(), cannot_read)
}
