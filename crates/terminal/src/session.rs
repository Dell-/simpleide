//! One running shell: PTY thread, grid, input queue.

use std::cell::Cell;
#[cfg(feature = "test-support")]
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use alacritty_terminal::event::OnResize;
use alacritty_terminal::event::WindowSize;
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::tty::{self, EventedPty};

use crate::cut_line::CutLine;
use crate::event::SessionEvent;
use crate::file_link::FileName;
use crate::input::{
    Key, Modifiers, MouseAction, MouseEvent, MouseTracking, PointerButton, encode_key, encode_mouse, encode_paste,
};
use crate::link::{HostLink, HostedShell, OPEN_LIMIT};
use crate::opener::Gone;
use crate::os::Process;
use crate::replay;
use crate::screen::{Frame, Listener, Palette, Screen, Scroll};
use crate::values::{Foreground, Running, Size};

pub struct SessionConfig {
    /// The shell program (`default_shell()` unless the owner chose another).
    pub shell: String,
    /// The shell starts here.
    pub folder: PathBuf,
    pub size: Size,
    pub palette: Palette,
    /// The window's host: `Some` runs the shell in the host and relays; `None` runs it in this process.
    /// One link serves every session of a window.
    pub host: Option<Arc<HostLink>>,
    /// More variables for the shell, applied after the terminal's own, on both paths. Production passes none.
    pub env: Vec<(String, String)>,
    /// When a hosted start gives up; `None`: `OPEN_LIMIT` from the call.
    pub deadline: Option<Instant>,
}

#[derive(Debug)]
pub enum StartError {
    /// The shell could not be started: `program` is what was asked for.
    Shell { program: String, kind: io::ErrorKind },
    /// The window's host has as many terminals as it takes.
    Limit,
    /// The window's host did not answer; `kind` is for the log alone.
    Host { kind: io::ErrorKind },
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::Shell { program, kind } => write!(f, "cannot start the shell {program}: {kind}"),
            StartError::Limit => f.write_str("this window has too many terminals"),
            StartError::Host { kind } => write!(f, "the terminal host did not answer: {kind}"),
        }
    }
}

impl std::error::Error for StartError {}

/// A running shell. Dropping it ends the shell.
pub struct Session {
    screen: Screen,
    input: EventLoopSender,
    shell: Backend,
    ended: Cell<bool>,
    size: Cell<Size>,
    log_cut: bool,
    cut_line: CutLine,
    replayed_bytes: usize,
    title: String,
}

/// Where the shell runs: here, or in the window's host.
#[derive(Clone)]
enum Backend {
    Local(Arc<Process>),
    Hosted(Arc<HostedShell>),
}

impl Backend {
    fn end(&self) {
        match self {
            Backend::Local(process) => process.end(),
            Backend::Hosted(hosted) => hosted.end(),
        }
    }

    fn is_gone(&self) -> bool {
        match self {
            Backend::Local(process) => process.is_gone(),
            Backend::Hosted(hosted) => hosted.is_gone(),
        }
    }

    fn foreground(&self) -> Foreground {
        match self {
            Backend::Local(process) => process.foreground(),
            Backend::Hosted(hosted) => hosted.foreground(),
        }
    }

    fn running(&self) -> Running {
        match self {
            Backend::Local(process) => process.running(),
            Backend::Hosted(hosted) => hosted.running(),
        }
    }

    /// The host kills what is left of its shells by itself, so there is nothing to do for a hosted one.
    fn kill(&self) {
        if let Backend::Local(process) = self {
            process.kill();
        }
    }
}

impl Size {
    /// The cells that fit a view of `width` x `height` pixels; none while the view has no area yet, so the shell is
    /// never told a size that only exists before the first layout (it would redraw its prompt for it).
    pub fn fitting(width: f32, height: f32, cell_width: f32, cell_height: f32) -> Option<Size> {
        if width <= 0. || height <= 0. {
            return None;
        }
        Some(Size {
            cols: ((width / cell_width).floor() as u16).max(2),
            lines: ((height / cell_height).floor() as u16).max(1),
            cell_width: cell_width as u16,
            cell_height: cell_height as u16,
        })
    }

    /// Windows's pseudoconsole takes its size as two `i16` and refuses one that is not above zero, which ends the
    /// thread that asked.
    pub(crate) fn window_size(self) -> WindowSize {
        let inside = |cells: u16| cells.clamp(1, i16::MAX as u16);
        WindowSize {
            num_lines: inside(self.lines),
            num_cols: inside(self.cols),
            cell_width: self.cell_width,
            cell_height: self.cell_height,
        }
    }
}

#[cfg(feature = "test-support")]
thread_local! {
    static TEST_ARGUMENTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The shells this thread starts from now on get `arguments` after their own.
#[cfg(feature = "test-support")]
pub fn set_test_shell_arguments(arguments: Vec<String>) {
    TEST_ARGUMENTS.set(arguments);
}

fn test_arguments() -> Vec<String> {
    #[cfg(feature = "test-support")]
    return TEST_ARGUMENTS.with_borrow(Clone::clone);
    #[cfg(not(feature = "test-support"))]
    Vec::new()
}

/// The shell in a pseudo terminal, started in `folder` with the terminal's own variables and then `env`; shared by
/// `Session` and the host.
pub(crate) fn open_pty(shell: &str, folder: &Path, env: HashMap<String, String>, size: Size) -> io::Result<tty::Pty> {
    let mut variables: HashMap<_, _> =
        crate::lookup::shell_start(shell, &env.into_iter().collect::<Vec<_>>()).env.into_iter().collect();
    if let Some(lang) = crate::os::missing_lang(|name| std::env::var_os(name)) {
        variables.entry("LANG".into()).or_insert_with(|| lang.into());
    }
    let options = tty::Options {
        working_directory: Some(crate::os::shell_folder(crate::os::running_system(), folder)),
        env: variables,
        ..crate::os::shell_options(shell, test_arguments())?
    };
    crate::os::restrict_library_search()?;
    crate::os::heed_ctrl_c();
    tty::new(&options, size.window_size(), 0)
}

/// Runs alacritty's loop over `pty` on its own thread; the loop's sender is how input and size changes reach it.
fn run_loop(
    screen: &Screen,
    listener: &Listener,
    pty: impl EventedPty + OnResize + Send + 'static,
    drain_on_exit: bool,
) -> io::Result<EventLoopSender> {
    let event_loop = EventLoop::new(screen.term.clone(), listener.clone(), pty, drain_on_exit, false)?;
    let input = event_loop.channel();
    // Before the loop runs, so that no reply the terminal asks for finds it missing.
    let _ = listener.pty.set(input.clone());
    event_loop.spawn();
    Ok(input)
}

impl Session {
    /// Starts the shell in `config.folder`. `on_event` is called on the PTY thread.
    pub fn start(
        config: SessionConfig,
        on_event: impl Fn(SessionEvent) + Send + Sync + 'static,
    ) -> Result<Session, StartError> {
        let failed = |e: io::Error| StartError::Shell { program: config.shell.clone(), kind: e.kind() };
        let local = Arc::new(OnceLock::<Arc<Process>>::new());
        let ended = local.clone();
        let on_event = move |event| {
            if let (SessionEvent::Exited, Some(process)) = (&event, ended.get()) {
                process.shell_exited();
            }
            on_event(event);
        };
        let listener =
            Listener { on_event: Arc::new(on_event), pty: Arc::new(OnceLock::new()), palette: config.palette.clone() };
        let screen = Screen::new(usize::from(config.size.cols), usize::from(config.size.lines), listener.clone());
        let (shell, input) = match &config.host {
            None => {
                // What the window's starter left open must not reach the shell.
                crate::os::keep_inherited_descriptors_from_children();
                let pty = open_pty(&config.shell, &config.folder, config.env.iter().cloned().collect(), config.size)
                    .map_err(failed)?;
                let process = Arc::new(Process::capture(&pty).map_err(failed)?);
                let process = Backend::Local(local.get_or_init(|| process).clone());
                (process, run_loop(&screen, &listener, pty, false).map_err(failed)?)
            }
            Some(link) => {
                let deadline = config.deadline.unwrap_or_else(|| Instant::now() + OPEN_LIMIT);
                let (pty, hosted) = link.open(&config.shell, &config.folder, &config.env, config.size, deadline)?;
                // The shell's last output is read before its exit is reported.
                let input = run_loop(&screen, &listener, pty, true).map_err(|error| {
                    hosted.end();
                    StartError::Host { kind: error.kind() }
                })?;
                (Backend::Hosted(Arc::new(hosted)), input)
            }
        };
        Ok(Session {
            screen,
            input,
            shell,
            ended: Cell::new(false),
            size: Cell::new(config.size),
            log_cut: false,
            cut_line: CutLine::new(false),
            replayed_bytes: 0,
            title: String::new(),
        })
    }

    /// A terminal for a shell the host already has (`HostLink::adopt` listed it): its kept output is on the screen
    /// when this returns, with no answer and no event for it (its last title is `title()`), and what follows is live.
    /// The whole call ends by `deadline`; after a failure the link still knows the session and it can be attached
    /// again. It reads and shows megabytes, so it belongs off the UI thread. `on_event` is called on the PTY thread.
    pub fn attach(
        link: &Arc<HostLink>,
        session: u32,
        palette: Palette,
        deadline: Instant,
        on_event: impl Fn(SessionEvent) + Send + Sync + 'static,
    ) -> io::Result<Session> {
        let (data, listed, pid) = link.open_listed(session, deadline)?;
        let pty = Arc::new(OnceLock::new());
        let live = pty.clone();
        let title = Arc::new(Mutex::new(String::new()));
        let named = title.clone();
        // During replay the grid sets its title and other state, but only the live loop may notify the window.
        let listener = Listener {
            on_event: Arc::new(move |event| {
                if live.get().is_some() {
                    on_event(event);
                } else if let SessionEvent::Title(title) = event {
                    *named.lock().unwrap_or_else(PoisonError::into_inner) = title;
                }
            }),
            pty,
            palette,
        };
        let screen = Screen::new(usize::from(listed.size.cols), usize::from(listed.size.lines), listener.clone());
        let unfinished = replay::show(&screen, &data, &listed.parts, listed.size, deadline)?;
        let title = std::mem::take(&mut *title.lock().unwrap_or_else(PoisonError::into_inner));
        let mut pty = link.terminal(session, data)?;
        pty.read_first(unfinished);
        // From here a shorter scrollback is a cleared one.
        let cut_line = CutLine::new(listed.log_cut);
        cut_line.follow(&screen);
        let input = run_loop(&screen, &listener, pty, true)?;
        Ok(Session {
            screen,
            input,
            shell: Backend::Hosted(Arc::new(link.hosted(session, pid))),
            ended: Cell::new(false),
            size: Cell::new(listed.size),
            log_cut: listed.log_cut,
            cut_line,
            replayed_bytes: listed.parts.iter().map(|part| part.length as usize).sum(),
            title,
        })
    }

    /// The host no longer had the oldest output of this session when it was attached.
    pub fn log_cut(&self) -> bool {
        self.log_cut
    }

    /// The bytes of kept output that `attach` showed.
    pub fn replayed_bytes(&self) -> usize {
        self.replayed_bytes
    }

    /// The view stands above the first kept line of a scrollback that lost older output: the row there says so.
    pub fn cut_line_shown(&self) -> bool {
        self.cut_line.shown(&self.screen)
    }

    /// Looks at the scrollback, so that a clearing of it is seen before new output makes it long again.
    pub fn follow_scrollback(&self) {
        self.cut_line.follow(&self.screen);
    }

    /// The name the program had given the terminal in the kept output; empty when it gave none or took it back.
    /// A title event heard since `attach` is newer and wins.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn size(&self) -> Size {
        self.size.get()
    }

    /// Queues bytes for the shell; never blocks on the PTY.
    pub fn write(&self, bytes: Vec<u8>) {
        // An error means the shell has ended; the exit event reports it.
        let _ = self.input.send(Msg::Input(bytes.into()));
    }

    /// Encodes the key for the program's current modes and queues it; the view jumps to the bottom.
    /// `false` when the key sends nothing.
    pub fn send_key(&self, key: &Key, mods: Modifiers) -> bool {
        let Some(bytes) = encode_key(key, mods, self.screen.app_cursor()) else {
            return false;
        };
        self.scroll(Scroll::Bottom);
        self.write(bytes);
        true
    }

    pub fn paste(&self, text: &str) {
        self.scroll(Scroll::Bottom);
        self.write(encode_paste(text, self.screen.bracketed_paste()));
    }

    pub fn resize(&self, size: Size) {
        self.size.set(size);
        self.screen.resize(usize::from(size.cols), usize::from(size.lines));
        self.cut_line.resized(&self.screen);
        // An error means the shell has ended.
        let _ = self.input.send(Msg::Resize(size.window_size()));
    }

    pub fn scroll(&self, scroll: Scroll) {
        self.cut_line.scroll(&self.screen, scroll);
    }

    pub fn alt_screen(&self) -> bool {
        self.screen.alt_screen()
    }

    pub fn mouse_tracking(&self) -> Option<MouseTracking> {
        self.screen.mouse_tracking()
    }

    pub fn alternate_scroll(&self) -> bool {
        self.screen.alternate_scroll()
    }

    /// Sends the event to the program as a mouse report when it asked for the mouse (and for this kind of event);
    /// the view jumps to the bottom, where the program's own screen is.
    pub fn report_mouse(&self, event: &MouseEvent) {
        let Some(tracking) = self.screen.mouse_tracking() else {
            return;
        };
        let reported = match event.action {
            MouseAction::Motion => match tracking {
                MouseTracking::Click => false,
                MouseTracking::Drag => event.button != PointerButton::None,
                MouseTracking::Motion => true,
            },
            MouseAction::Press | MouseAction::Release => true,
        };
        let bytes = encode_mouse(event, self.screen.mouse_encoding());
        // An empty report is a cell the encoding cannot say.
        if reported && !bytes.is_empty() {
            self.scroll(Scroll::Bottom);
            self.write(bytes);
        }
    }

    pub fn frame(&self) -> Frame {
        self.screen.frame()
    }

    /// The file name written at a cell of the visible screen; whether there is such a file, `ForegroundProbe::file` tells.
    pub fn file_name_at(&self, row: usize, col: usize) -> Option<FileName> {
        self.screen.file_name_at(row, col)
    }

    pub fn select_start(&self, row: usize, col: usize) {
        self.screen.select_start(row, col);
    }

    pub fn select_to(&self, row: usize, col: usize) {
        self.screen.select_to(row, col);
    }

    /// Whether there was a selection to clear.
    pub fn select_clear(&self) -> bool {
        self.screen.select_clear()
    }

    /// The view shows older output than the bottom of the screen.
    pub fn scrolled_back(&self) -> bool {
        self.screen.scrolled_back() || self.cut_line_shown()
    }

    pub fn selection_text(&self) -> Option<String> {
        self.screen.selection_text()
    }

    /// Reads the text, from any thread.
    pub fn reader(&self) -> TextReader {
        TextReader(self.screen.clone())
    }

    /// Ends the shell and its foreground programs without blocking.
    pub fn end(&self) {
        if self.ended.replace(true) {
            return;
        }
        // A panic is a crash, after which the host's shells are to run on.
        if !(matches!(self.shell, Backend::Hosted(_)) && std::thread::panicking()) {
            self.shell.end();
        }
        // An error means the PTY thread has already ended.
        let _ = self.input.send(Msg::Shutdown);
    }

    pub fn is_gone(&self) -> bool {
        self.shell.is_gone()
    }

    /// Ends a shell that nothing will show; the answer asks whether it is gone. Dropping the answer kills what is left
    /// of a shell that runs here: at a window's close no later kill would come.
    pub fn into_gone(self) -> Gone {
        struct KillOnDrop(Session);
        impl Drop for KillOnDrop {
            fn drop(&mut self) {
                self.0.shell.kill();
            }
        }
        self.end();
        let ended = KillOnDrop(self);
        Box::new(move || ended.0.is_gone())
    }

    /// The shell's pid.
    pub fn shell_pid(&self) -> Option<u32> {
        match &self.shell {
            Backend::Local(process) => Some(process.pid()),
            Backend::Hosted(hosted) => Some(hosted.pid()),
        }
    }

    /// Waits for the end of a shell that runs here and gives its exit code.
    #[cfg(feature = "test-support")]
    pub fn wait_shell_exit(&self) -> Option<i32> {
        match &self.shell {
            Backend::Local(process) => Some(process.wait_exit()),
            Backend::Hosted(_) => None,
        }
    }

    /// The session's number in its host and the link to it; none for a shell that runs here.
    pub fn hosted(&self) -> Option<(u32, &HostLink)> {
        match &self.shell {
            Backend::Local(_) => None,
            Backend::Hosted(hosted) => Some((hosted.id(), hosted.link())),
        }
    }

    /// The session's host is gone: its link's control connection ended without `Taken`.
    pub fn host_lost(&self) -> bool {
        matches!(&self.shell, Backend::Hosted(hosted) if hosted.link().is_lost())
    }

    /// Another window has taken the session's shell.
    pub fn taken(&self) -> bool {
        matches!(&self.shell, Backend::Hosted(hosted) if hosted.link().is_taken())
    }

    /// A handle that asks which program holds the terminal, from any thread.
    pub fn foreground_probe(&self) -> ForegroundProbe {
        ForegroundProbe { shell: self.shell.clone() }
    }

    /// Ends the shell and waits up to `limit` for it to go, then kills what is left. Only for the window close,
    /// which has nothing else to do; every other end uses `end`.
    pub fn end_blocking(&self, limit: Duration) {
        self.end();
        let started = Instant::now();
        while !self.is_gone() && started.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(10));
        }
        self.shell.kill();
    }
}

/// The text of a terminal, detached from the session so that it can be copied off the UI thread.
#[derive(Clone)]
pub struct TextReader(Screen);

impl TextReader {
    /// The last lines of the grid, at most `most`, without the empty ones under them. A line the program wrote over the
    /// edge is one line of the text.
    pub fn last_lines(&self, most: usize) -> String {
        self.0.last_lines(most)
    }
}

/// The question "is a program running in this terminal?", detached from the session so it can run off the UI thread.
#[derive(Clone)]
pub struct ForegroundProbe {
    shell: Backend,
}

impl ForegroundProbe {
    /// The file `name` stands for: a relative one counts from the folder of the program in front, then from the shell's,
    /// then from `folder`. Asks the disk.
    pub fn file(&self, name: &FileName, folder: PathBuf) -> Option<PathBuf> {
        let mut folders = match &self.shell {
            Backend::Local(process) => process.folders(),
            Backend::Hosted(hosted) => hosted.folders(),
        };
        folders.push(folder);
        name.resolve(&folders, std::env::home_dir().as_deref())
    }

    pub fn foreground(&self) -> Foreground {
        self.shell.foreground()
    }

    /// What runs in the terminal: a program in front, a program behind the shell, nothing, or not known (never
    /// `Idle` on a doubt).
    pub fn running(&self) -> Running {
        self.shell.running()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Bug: a size the pseudoconsole of Windows refuses, which ends the thread that asked.
    #[test]
    fn the_pseudo_terminal_gets_no_size_outside_1_to_32767() {
        let sent = |cols, lines| {
            let size = Size { cols, lines, cell_width: 8, cell_height: 17 }.window_size();
            (size.num_cols, size.num_lines)
        };
        assert_eq!(sent(0, 40000), (1, 32767));
        assert_eq!(sent(40000, 0), (32767, 1));
        assert_eq!(sent(32767, 1), (32767, 1));
    }

    #[test]
    fn a_view_gets_as_many_whole_cells_as_fit() {
        let size = Size::fitting(992., 701., 8.43, 17.).unwrap();
        assert_eq!(size, Size { cols: 117, lines: 41, cell_width: 8, cell_height: 17 });
    }

    #[test]
    fn a_view_without_an_area_has_no_size() {
        assert_eq!(Size::fitting(0., 701., 8.43, 17.), None);
        assert_eq!(Size::fitting(992., 0., 8.43, 17.), None);
        assert_eq!(Size::fitting(0., 0., 8.43, 17.), None);
    }

    #[test]
    fn a_view_smaller_than_a_cell_keeps_two_columns_and_one_line() {
        let size = Size::fitting(5., 10., 8.43, 17.).unwrap();
        assert_eq!((size.cols, size.lines), (2, 1));
    }
}
