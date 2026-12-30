//! A host's shell in a real Windows pseudoconsole: what the data connection types and reads, and the shell's end.
#![cfg(all(windows, feature = "test-support"))]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

mod windows_common;

use terminal::protocol::{Message, decode};
use terminal::test_transport::{Stream, TestShell};
use terminal::{Size, set_test_shell_arguments};
use windows_common::{ARROWS_BEFORE_AND_AFTER_MODE_1, cmd, powershell, temp_home_env};

#[path = "windows_common/access.rs"]
mod access;

const LIMIT: Duration = Duration::from_secs(20);

fn private_folder() -> PathBuf {
    static FOLDERS: AtomicU32 = AtomicU32::new(0);
    let home = std::env::temp_dir().join(format!("o{}", FOLDERS.fetch_add(1, Ordering::Relaxed)));
    access::private_folder(&home)
}

/// A started `cmd`, its exit status to come, and the client's end of its data connection.
struct Hosted {
    shell: Arc<TestShell>,
    exit: Receiver<i32>,
    client: Stream,
    /// All the client has read, the frame before the output included.
    got: Vec<u8>,
}

const SIZE: Size = Size { cols: 200, lines: 50, cell_width: 8, cell_height: 17 };

fn hosted() -> Hosted {
    started(&private_folder(), &cmd(), vec!["/d".into()])
}

/// A PowerShell that runs `script` and nothing else: it reads no line, so no history is written.
fn scripted(script: &str) -> Hosted {
    let arguments = ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", script].map(String::from);
    started(&private_folder(), powershell::windows_powershell().to_str().unwrap(), arguments.into())
}

fn started(folder: &Path, shell: &str, arguments: Vec<String>) -> Hosted {
    started_in(folder, folder, shell, arguments)
}

fn started_in(folder: &Path, cwd: &Path, shell: &str, arguments: Vec<String>) -> Hosted {
    let (ours, client) = Stream::pair_in(folder).unwrap();
    client.set_read_timeout(Some(LIMIT)).unwrap();
    set_test_shell_arguments(arguments);
    let (report, exit) = channel();
    let env = temp_home_env(folder).into_iter().collect();
    let shell = TestShell::start(shell, cwd, env, SIZE, move |status| report.send(status).unwrap())
        .expect("the host starts a shell");
    shell.attach(1, 1, &Arc::new(ours)).expect("the client is attached");
    Hosted { shell, exit, client, got: Vec::new() }
}

/// What came after the connection's first frame.
fn after_the_frame(got: &[u8]) -> &[u8] {
    decode(got).map_or(&[], |(_, used)| &got[used..])
}

impl Hosted {
    /// Reads the connection until what came after its first frame holds `needle`.
    fn read_until(&mut self, needle: &str) {
        let started = Instant::now();
        let mut buffer = [0; 4096];
        loop {
            let output = String::from_utf8_lossy(after_the_frame(&self.got));
            if output.contains(needle) {
                return;
            }
            assert!(started.elapsed() < LIMIT, "no {needle:?} in {output:?}");
            let read = self.client.read(&mut buffer);
            let count = read.unwrap_or_else(|error| panic!("{error} before {needle:?}: {output:?}"));
            assert!(count > 0, "ended before {needle:?}: {output:?}");
            self.got.extend_from_slice(&buffer[..count]);
        }
    }
}

impl Hosted {
    /// As `read_until`, for output too long to search again at every read.
    fn read_until_end_of(&mut self, needle: &str) {
        let started = Instant::now();
        let mut buffer = [0; 64 * 1024];
        let mut searched: usize = 0;
        while !holds(&self.got[searched.saturating_sub(needle.len())..], needle) {
            searched = self.got.len();
            assert!(started.elapsed() < LIMIT, "no {needle:?} in {searched} bytes");
            let count = self.client.read(&mut buffer).unwrap_or_else(|error| panic!("{error}: {searched} bytes"));
            assert!(count > 0, "ended before {needle:?}");
            self.got.extend_from_slice(&buffer[..count]);
        }
    }

    /// Reads the first frame and the replay it announces; the replay's length.
    fn read_replay(&mut self) -> usize {
        let mut buffer = [0; 64 * 1024];
        loop {
            if let Ok((Message::Attached { parts, .. }, used)) = decode(&self.got) {
                let replay = parts.iter().map(|part| part.length as usize).sum();
                if self.got.len() >= used + replay {
                    return replay;
                }
            }
            let count = self.client.read(&mut buffer).expect("the replay");
            assert!(count > 0, "ended in the replay");
            self.got.extend_from_slice(&buffer[..count]);
        }
    }

    /// Reads until what came after the replay holds `needle`.
    fn read_until_live(&mut self, replay: usize, needle: &str) {
        let mut buffer = [0; 4096];
        while !holds(&after_the_frame(&self.got)[replay..], needle) {
            let count = self.client.read(&mut buffer).unwrap_or_else(|error| {
                panic!("{error} before {needle:?}: {:?}", String::from_utf8_lossy(&after_the_frame(&self.got)[replay..]))
            });
            assert!(count > 0, "ended before {needle:?}");
            self.got.extend_from_slice(&buffer[..count]);
        }
    }
}

fn holds(bytes: &[u8], needle: &str) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle.as_bytes())
}

/// Reads and drops what the shell says, so that a full connection stops nothing.
fn drain(client: &Stream) -> JoinHandle<()> {
    let mut client = client.try_clone().unwrap();
    std::thread::spawn(move || {
        let mut buffer = [0; 64 * 1024];
        while client.read(&mut buffer).is_ok_and(|count| count > 0) {}
    })
}

// Bug: the pseudoconsole is read without waiting, so the output ends before the shell has said anything, or what is
// typed never arrives. The caret keeps the typed line from holding the word the shell answers with.
#[test]
fn what_is_typed_reaches_the_shell_and_its_answer_the_client() {
    let mut hosted = hosted();
    hosted.read_until(">");

    hosted.shell.write(b"echo mark^-ok\r").unwrap();

    hosted.read_until("mark-ok");
    hosted.shell.end();
    hosted.exit.recv_timeout(LIMIT).expect("the shell ends");
}

// Bug: cmd.exe, and so every .cmd typed in a host's terminal, works in the Windows folder instead of the project's.
#[test]
fn a_shell_in_a_folder_the_app_has_resolved_works_in_that_folder() {
    let resolved = private_folder().canonicalize().unwrap();
    let plain = resolved.to_str().and_then(|long| long.strip_prefix(r"\\?\")).expect("Windows resolves to the long form");
    let mut hosted = started_in(&private_folder(), &resolved, &cmd(), vec!["/d".into()]);

    hosted.read_until(&format!("{plain}>"));

    hosted.shell.end();
    hosted.exit.recv_timeout(LIMIT).expect("the shell ends");
}

// Bug: the exit is never seen because the pseudoconsole gives no end of output, or it is reported before the last
// lines were passed on.
#[test]
fn the_exit_status_is_reported_after_the_last_output() {
    let mut hosted = hosted();
    hosted.read_until(">");

    hosted.shell.write(b"echo last^-line & exit 7\r").unwrap();

    assert_eq!(hosted.exit.recv_timeout(LIMIT), Ok(7));
    hosted.client.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    hosted.read_until("last-line");
}

// Bug: a long paste is cut, or fails, where the pseudoconsole's input is full.
#[test]
fn input_longer_than_the_pseudoconsole_holds_is_written_whole() {
    let mut hosted = hosted();
    hosted.read_until(">");
    hosted.shell.write(b"ping -n 60 127.0.0.1 >nul\r").unwrap();
    let draining = drain(&hosted.client);
    let writing = hosted.shell.clone();
    let (written, result) = channel();

    std::thread::spawn(move || written.send(writing.write(&vec![b'a'; 4 << 20]).is_ok()));

    assert_eq!(result.recv_timeout(LIMIT), Ok(true));
    hosted.shell.end();
    hosted.exit.recv_timeout(LIMIT).expect("the shell ends");
    drop(hosted.shell);
    drop(draining);
}

// Bug: an end waits for the kill, so a shell's programs hear nothing of it first.
#[test]
fn an_end_hangs_the_shell_up_before_the_kill() {
    let mut hosted = hosted();
    hosted.read_until(">");
    let asked = Instant::now();

    hosted.shell.end();

    hosted.exit.recv_timeout(LIMIT).expect("the shell ends");
    assert!(asked.elapsed() < Duration::from_millis(1500), "{:?}", asked.elapsed());
}

// Bug: the size a window sends never reaches the pseudoconsole, so a program keeps drawing for the old one; or a size
// that comes after the shell has gone ends the host.
#[test]
fn a_resize_reaches_the_shell_and_one_after_its_end_is_taken() {
    let mut hosted = scripted(
        "while ([Console]::WindowWidth -ne 132) { Start-Sleep -Milliseconds 50 }; \
         'si' + 'ze ' + [Console]::WindowWidth + 'x' + [Console]::WindowHeight",
    );
    let size = Size { cols: 132, lines: 40, ..SIZE };

    hosted.shell.resize(size);

    hosted.read_until("size 132x40");
    hosted.exit.recv_timeout(LIMIT).expect("the script ends");
    hosted.shell.resize(SIZE);
}

// Bug: after a window's restart a full-screen program that sits idle stays garbled: its kept output was cut, and one
// row less for a moment does not make the pseudoconsole send its screen again. Or a mode is not in the stream, so the
// new window does not set it again.
#[test]
fn an_attach_to_a_cut_full_screen_program_gets_its_screen_again() {
    let mut hosted = scripted(
        "$e = [string][char]27; [Console]::Write($e + '[?1049h' + $e + '[?2004h' + $e + '[?1h'); \
         $block = (('0' * 60) + [char]13 + [char]10) * 1000; \
         foreach ($i in 1..90) { [Console]::Write($block) }; \
         [Console]::Write('full-' + 'screen'); Start-Sleep 120",
    );
    hosted.read_until_end_of("full-screen");
    for mode in ["\x1b[?1049h", "\x1b[?2004h"] {
        let shown = String::from_utf8_lossy(after_the_frame(&hosted.got)).contains(mode);
        assert!(shown, "no {mode:?} in the stream");
    }
    let (ours, client) = Stream::pair_in(&private_folder()).unwrap();
    client.set_read_timeout(Some(LIMIT)).unwrap();
    let shell = hosted.shell.clone();
    let attaching = std::thread::spawn(move || shell.attach(1, 2, &Arc::new(ours)));
    let mut second = Hosted { client, got: Vec::new(), ..hosted };

    let replay = second.read_replay();
    assert!(replay > 3 << 20, "the kept output was not cut: {replay} bytes");
    second.read_until_live(replay, "full-screen");

    attaching.join().unwrap().expect("the second client is attached");
    second.shell.end();
    second.exit.recv_timeout(LIMIT).expect("the shell ends");
}

// Bug: the host loses the mode 1 a program with VT input set, so the window that takes the shell sends arrows in
// the form the program did not ask for.
#[test]
fn mode_1_of_a_program_with_vt_input_is_replayed_to_the_window_that_takes_the_shell() {
    let mut hosted = scripted(&format!("{ARROWS_BEFORE_AND_AFTER_MODE_1}; Start-Sleep 120"));
    hosted.read_until("ready-normal");
    hosted.shell.write(b"\x1b[A\x1b[B\x1b[C\x1b[Dq").unwrap();
    hosted.read_until("ready-application");

    let (ours, client) = Stream::pair_in(&private_folder()).unwrap();
    client.set_read_timeout(Some(LIMIT)).unwrap();
    hosted.shell.attach(1, 2, &Arc::new(ours)).expect("the second client is attached");
    let mut second = Hosted { client, got: Vec::new(), ..hosted };
    let replay = second.read_replay();
    let kept = String::from_utf8_lossy(&after_the_frame(&second.got)[..replay]).into_owned();
    assert!(kept.contains("\x1b[?1h"), "{kept:?}");
    assert!(kept.contains("normal 27 91 65 27 91 66 27 91 67 27 91 68"), "{kept:?}");

    second.shell.write(b"\x1bOA\x1bOB\x1bOC\x1bODq").unwrap();
    second.read_until_live(replay, "application 27 79 65 27 79 66 27 79 67 27 79 68");
    second.shell.end();
    second.exit.recv_timeout(LIMIT).expect("the shell ends");
}

// Bug: the host keeps no mode 1 of a program without VT input, and that program then loses its arrows.
#[test]
fn a_program_without_vt_input_gets_its_arrows_as_keys_though_its_mode_1_does_not_come_out() {
    let mut hosted = scripted(
        "[Console]::Write([string][char]27 + '[?1h'); 'ready'; $s = 'keys'; \
         while (($k = [Console]::ReadKey($true)).KeyChar -ne 'q') { $s += \" $($k.Key)\" }; $s; Start-Sleep 120",
    );
    hosted.read_until("ready");

    hosted.shell.write(b"\x1b[A\x1b[B\x1b[C\x1b[Dq").unwrap();

    hosted.read_until("keys UpArrow DownArrow RightArrow LeftArrow");
    let output = String::from_utf8_lossy(after_the_frame(&hosted.got));
    assert!(!output.contains("\x1b[?1h"), "the mode is in the stream: {output:?}");
    hosted.shell.end();
    hosted.exit.recv_timeout(LIMIT).expect("the shell ends");
}
