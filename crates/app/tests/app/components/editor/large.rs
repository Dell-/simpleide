//! A large file opens in a read-only view that reads it in parts on a thread of its own.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::ThreadId;

use editor_component::test_support::{DrawnRow, LargeDrawn, LargeSetup, LargeView, Limits, Setup, Source};
use gpui_kit::{Entity, Pixels, px};

use super::*;

pub(super) const BLOCK: usize = 64 * 1024;
pub(super) const CAP: Duration = Duration::from_secs(10);

/// What the sources of a test's large tabs saw, and where their reads stop.
#[derive(Default)]
pub(super) struct Probe {
    pub(super) live: AtomicUsize,
    /// How many times the file was opened.
    pub(super) opens: AtomicUsize,
    threads: Mutex<HashSet<ThreadId>>,
    names: Mutex<HashSet<String>>,
    reads: Mutex<Vec<u64>>,
    /// The reads at an offset that pass before the next ones stop there.
    held: Mutex<HashMap<u64, usize>>,
    hold_all: AtomicBool,
    released: Condvar,
    pub(super) fail_from: Mutex<Option<u64>>,
    /// The next read at this offset fails.
    pub(super) fail_once: Mutex<Option<u64>>,
    writable: AtomicBool,
    /// Every read panics.
    pub(super) broken: AtomicBool,
}

impl Probe {
    pub(super) fn hold(&self, offset: u64, passes: usize) {
        self.held.lock().unwrap().insert(offset, passes);
    }

    pub(super) fn hold_all(&self) {
        self.hold_all.store(true, Ordering::SeqCst);
    }

    pub(super) fn release(&self, offset: u64) {
        self.held.lock().unwrap().remove(&offset);
        self.released.notify_all();
    }

    pub(super) fn release_all(&self) {
        self.hold_all.store(false, Ordering::SeqCst);
        // Also after a read that gave up: its panic poisons the lock.
        self.held.lock().unwrap_or_else(|held| held.into_inner()).clear();
        self.released.notify_all();
    }

    pub(super) fn reads(&self) -> Vec<u64> {
        self.reads.lock().unwrap().clone()
    }

    /// Waits until the last source is dropped, which its thread does as it ends.
    fn wait_gone(&self) {
        let held = self.held.lock().unwrap();
        let (_held, timeout) =
            self.released.wait_timeout_while(held, CAP, |_| self.live.load(Ordering::SeqCst) > 0).unwrap();
        assert!(!timeout.timed_out(), "a large tab's thread did not end");
    }

    fn wait(&self, offset: u64) {
        let mut held = self.held.lock().unwrap();
        loop {
            let stop = self.hold_all.load(Ordering::SeqCst) || held.get(&offset) == Some(&0);
            if !stop {
                break;
            }
            let (next, timeout) = self.released.wait_timeout(held, CAP).unwrap();
            assert!(!timeout.timed_out(), "the read at {offset} was never released");
            held = next;
        }
        if let Some(passes) = held.get_mut(&offset).filter(|passes| **passes > 0) {
            *passes -= 1;
        }
    }
}

struct Probed(File, Arc<Probe>);

impl Drop for Probed {
    fn drop(&mut self) {
        let _held = self.1.held.lock().unwrap_or_else(|held| held.into_inner());
        self.1.live.fetch_sub(1, Ordering::SeqCst);
        self.1.released.notify_all();
    }
}

impl Source for Probed {
    fn len(&self) -> io::Result<u64> {
        Source::len(&self.0)
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let current = std::thread::current();
        self.1.threads.lock().unwrap().insert(current.id());
        self.1.names.lock().unwrap().insert(current.name().unwrap_or_default().to_string());
        self.1.reads.lock().unwrap().push(offset);
        self.1.wait(offset);
        assert!(!self.1.broken.load(Ordering::SeqCst), "a broken source");
        if self.1.fail_from.lock().unwrap().is_some_and(|from| offset >= from) {
            return Err(io::Error::other("injected"));
        }
        if self.1.fail_once.lock().unwrap().take_if(|at| *at == offset).is_some() {
            return Err(io::Error::other("injected"));
        }
        Source::read_at(&mut self.0, offset, buf)
    }
}

pub(super) fn size_limit(size: u64) -> Limits {
    Limits { size, ..Limits::PRODUCT }
}

pub(super) fn large_setup(cx: &mut TestAppContext, limits: Limits, block: usize) -> Arc<Probe> {
    let probe = Arc::new(Probe::default());
    let seen = probe.clone();
    let setup = LargeSetup {
        limits,
        thread: Setup { block, step: 1024, ..Setup::PRODUCT },
        wrap: Arc::new(move |mut file: File| {
            seen.writable.fetch_or(file.write(b"x").is_ok(), Ordering::SeqCst);
            seen.live.fetch_add(1, Ordering::SeqCst);
            seen.opens.fetch_add(1, Ordering::SeqCst);
            Box::new(Probed(file, seen.clone()))
        }),
    };
    cx.update(|cx| cx.set_global(setup));
    probe
}

/// Releases whatever is still held, so that no thread outlives its test waiting.
pub(super) struct Release(pub(super) Arc<Probe>);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.release_all();
    }
}

pub(super) fn numbered_lines(count: usize) -> String {
    (1..=count).map(|line| format!("line {line:04}\n")).collect()
}

pub(super) fn folder_with(files: &[(&str, &[u8])]) -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    for (name, bytes) in files {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    (guard, folder)
}

impl Fixture {
    pub(super) fn open_kept(&self, path: &Path, cx: &mut TestAppContext) {
        self.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    }

    pub(super) fn large(&self, cx: &mut TestAppContext) -> Option<Entity<LargeView>> {
        cx.update(|cx| {
            let view = self.app.read(cx).active_view(cx)?.downcast::<TextView>().ok()?;
            view.read(cx).large_view()
        })
    }

    pub(super) fn large_drawn(&self, cx: &mut TestAppContext) -> LargeDrawn {
        self.large(cx).map(|view| cx.update(|cx| view.read(cx).drawn())).unwrap_or_default()
    }

    pub(super) fn large_lines(&self, cx: &mut TestAppContext) -> Option<u64> {
        self.large(cx).and_then(|view| cx.update(|cx| view.read(cx).lines()))
    }

    fn words(&self, cx: &mut TestAppContext) -> Option<(String, String)> {
        cx.update(|cx| {
            let view = self.app.read(cx).active_view(cx)?.downcast::<TextView>().ok()?;
            view.read(cx).locked_words()
        })
    }

    fn scroll_to(&self, byte: u64, cx: &mut TestAppContext) {
        let view = self.large(cx).expect("a large view");
        cx.update(|cx| view.update(cx, |view, cx| view.show_from(byte, cx)));
        cx.run_until_parked();
    }

    pub(super) fn wait_for_rows(&self, cx: &mut TestAppContext) -> Vec<DrawnRow> {
        self.wait_within(CAP, "the rows of the large view", cx, |app, cx| !app.large_drawn(cx).rows.is_empty());
        self.large_drawn(cx).rows
    }

    pub(super) fn wait_for_scan(&self, cx: &mut TestAppContext) -> u64 {
        self.wait_within(CAP, "the end of the scan", cx, |app, cx| app.large_lines(cx).is_some());
        self.large_lines(cx).unwrap()
    }

    pub(super) fn wait_for_toast(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.wait_within(CAP, "a toast", cx, |app, cx| !app.notices(cx).is_empty());
        self.notices(cx)
    }
}

pub(super) fn numbers(rows: &[DrawnRow]) -> Vec<Option<u64>> {
    rows.iter().map(|row| row.number).collect()
}

// Breaks (bug, AR-21): large files read on a shared pool, so a slow disk blocks every one; a thread that outlives its
// tab.
#[gpui_kit::test]
fn each_large_tab_has_a_thread_of_its_own_that_ends_with_it(cx: &mut TestAppContext) {
    let text = numbered_lines(100);
    let names = ["a.log", "b.log", "c.log"];
    let (_guard, folder) = folder_with(&names.map(|name| (name, text.as_bytes())));
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), BLOCK);
    assert_eq!(probe.live.load(Ordering::SeqCst), 0, "no thread before the first large file");
    for name in names {
        app.open_kept(&folder.join(name), cx);
        app.wait_for_rows(cx);
    }
    assert_eq!(probe.live.load(Ordering::SeqCst), 3);
    let threads = probe.names.lock().unwrap().clone();
    assert_eq!(threads.len(), 3, "{threads:?}");
    assert!(threads.iter().all(|name| name.starts_with("editor-large-")), "{threads:?}");
    for name in names {
        app.close_tab(name, cx);
    }
    app.wait_within(CAP, "the threads to end", cx, |_, _| probe.live.load(Ordering::SeqCst) == 0);
    assert_eq!(live_documents(), 0);
}

// Breaks (bug): a thread that goes on reading for a window that is gone.
#[gpui_kit::test]
fn closing_the_window_ends_the_large_tabs_thread(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("a.log", numbered_lines(100).as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), BLOCK);
    app.open_kept(&folder.join("a.log"), cx);
    app.wait_for_rows(cx);
    let Fixture { window, app, _home, .. } = app;
    drop(app);
    cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    probe.wait_gone();
}

// Breaks (bug): a UTF-16 file shown as bytes, a file that is not UTF-8 refused or cut at its first bad byte.
#[gpui_kit::test]
fn utf_16_and_invalid_utf_8_files_show_their_lines(cx: &mut TestAppContext) {
    let wide: Vec<u8> = ("\u{FEFF}".to_string() + &numbered_lines(50)).encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut broken = b"one \xFF two\n".to_vec();
    broken.extend(numbered_lines(50).bytes());
    let (_guard, folder) = folder_with(&[("wide.log", &wide), ("broken.log", &broken)]);
    let app = opened(cx, &folder);
    large_setup(cx, size_limit(100), BLOCK);
    for (name, first) in [("wide.log", "line 0001"), ("broken.log", "one \u{FFFD} two")] {
        app.open_kept(&folder.join(name), cx);
        app.wait_within(CAP, first, cx, |app, cx| app.large_drawn(cx).rows.first().is_some_and(|row| row.text == first));
    }
}

// Breaks (bug): a failing disk leaves a half-built view, loses the rows shown, or posts a toast at every block.
#[gpui_kit::test]
fn a_read_that_fails_keeps_the_rows_and_says_so_once(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("a.log", numbered_lines(2_000).as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), 1024);
    *probe.fail_from.lock().unwrap() = Some(3 * 1024);
    let path = folder.join("a.log");
    app.open_kept(&path, cx);
    let notices = app.wait_for_toast(cx);
    assert_eq!(notices, [format!("Cannot read {}: an unexpected error.", below_folder(&path))]);
    assert_eq!(app.wait_for_rows(cx)[0].text, "line 0001");
    for _ in 0..20 {
        cx.run_until_parked();
        app.frame(cx);
    }
    assert_eq!(app.notices(cx).len(), 1);
}

// Breaks (bug): a question or a wait before a large file opens, a bar that stays, a tab that asks before it
// closes.
#[gpui_kit::test]
fn a_large_file_has_its_tab_at_once_with_the_lock_and_no_question(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), 1024);
    let _release = Release(probe.clone());
    probe.hold_all();
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_within(CAP, "the tab", cx, |app, cx| app.tabs(cx) == ["big.log"] && app.shows("large-loading", cx));
    assert!(app.large_drawn(cx).rows.is_empty(), "nothing is read yet");
    let strip = app.first_strip(cx);
    assert!(strip.tabs[0].lock.is_some(), "the lock");
    assert_eq!(strip.tabs[0].tooltip.1.as_deref(), Some("Large file: read-only"));
    assert!(app.notices(cx).is_empty());

    // The scan's second block stays held: the bar runs for as long as the file is read, also with rows shown.
    probe.hold(1024, 0);
    probe.hold_all.store(false, Ordering::SeqCst);
    probe.released.notify_all();
    assert_eq!(app.wait_for_rows(cx)[0].text, "line 0001");
    app.wait_within(CAP, "the scan's held block", cx, |_, _| probe.reads().contains(&1024));
    app.frame(cx);
    assert!(app.shows("large-loading", cx), "the scan still runs");
    let (bar, notice) = (app.bounds_of("large-loading", cx), app.bounds_of("notice-bar", cx));
    assert_eq!((bar.origin, bar.right()), (notice.origin, notice.right()), "along the panel's top edge");
    probe.release_all();
    assert_eq!(app.wait_for_scan(cx), 2_001);
    app.wait_within(CAP, "the bar to go", cx, |app, cx| !app.shows("large-loading", cx));
    app.close_tab("big.log", cx);
    assert_eq!((app.tab_lines(cx), app.tabs(cx).len()), (None, 0), "nothing to ask");
}

// Breaks (bug): a read on the UI thread, a window that does not answer while the disk is slow.
#[gpui_kit::test]
fn the_window_draws_and_answers_while_the_reader_is_slow(cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes()), ("a.txt", b"a\n")]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), 1024);
    let _release = Release(probe.clone());
    app.open_kept(&folder.join("a.txt"), cx);
    app.wait_for_editor_text("a\n", cx);
    probe.hold_all();
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_within(CAP, "the large tab", cx, |app, cx| app.large(cx).is_some());
    app.wait_within(CAP, "the read", cx, |_, _| !probe.reads().is_empty());
    let view = app.large(cx).unwrap();
    for step in 0..5u16 {
        let before = cx.update(|cx| view.read(cx).draws());
        app.resize(1000. + f32::from(step) * 40., 700., cx);
        assert!(cx.update(|cx| view.read(cx).draws()) > before, "step {step}");
        app.select_tab("a.txt", cx);
        app.wait_for_editor_text("a\n", cx);
        app.select_tab("big.log", cx);
        app.frame(cx);
        assert_eq!(app.active_tab(cx).as_deref(), Some("big.log"));
    }
    assert!(app.large_drawn(cx).rows.is_empty(), "the read is still held");
    probe.release_all();
    app.wait_for_rows(cx);
    let threads = probe.threads.lock().unwrap().clone();
    assert!(!threads.contains(&std::thread::current().id()), "a read on the UI thread");
}

// Breaks (bug, AR-24): the whole file read at open, the scan before the viewport.
#[gpui_kit::test]
fn a_file_of_two_million_lines_reads_only_what_it_shows(cx: &mut TestAppContext) {
    let block = BLOCK as u64;
    let (_guard, folder) = folder_with(&[("big.log", &b"\n".repeat(2_000_000))]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, Limits::PRODUCT, BLOCK);
    let _release = Release(probe.clone());
    probe.hold(block, 0);
    app.open_kept(&folder.join("big.log"), cx);
    // The first rows come without numbers, and again with them once the scan has passed their block.
    app.wait_for_first(1, cx);
    assert_eq!(numbers(&app.large_drawn(cx).rows)[..2], [Some(1), Some(2)]);
    app.wait_within(CAP, "the scan's second block", cx, |_, _| probe.reads().contains(&block));
    assert_eq!(probe.reads().iter().filter(|offset| **offset != 0 && **offset != block).count(), 0, "{:?}", probe.reads());
    assert!(probe.reads().len() <= 4, "{:?}", probe.reads());

    probe.hold(2 * block, 0);
    app.scroll_to(1_000_000, cx);
    probe.release(block);
    app.wait_within(CAP, "the rows in the middle", cx, |app, cx| {
        app.large_drawn(cx).rows.first().is_some_and(|row| row.number.is_none())
    });
    let middle: Vec<u64> = probe.reads().into_iter().filter(|offset| ![0, block, 2 * block].contains(offset)).collect();
    assert!((1..=2).contains(&middle.len()), "{middle:?}");

    probe.release_all();
    assert_eq!(app.wait_for_scan(cx), 2_000_001);
}

// Breaks (bug): words in the view, the wrong bar or none, a size in the lead of a file that is not large by it.
#[gpui_kit::test]
fn the_large_bar_says_why_and_comes_before_the_permission_bar(cx: &mut TestAppContext) {
    let text = numbered_lines(200);
    let (_guard, folder) = folder_with(&[("server.log", text.as_bytes())]);
    std::fs::set_permissions(folder.join("server.log"), std::fs::Permissions::from_mode(0o444)).unwrap();
    let app = opened(cx, &folder);
    large_setup(cx, size_limit(100), BLOCK);
    app.open_kept(&folder.join("server.log"), cx);
    app.wait_for_rows(cx);
    assert!(app.shows("notice-bar", cx));
    let lead = format!("server.log is large ({} KB):", (text.len() + 512) / 1024);
    let rest = "read-only, read in parts as you scroll. Line numbers appear once the lines before them are counted.";
    assert_eq!(app.words(cx), Some((lead, rest.into())));
}

// Breaks (bug): a file that should be editable is shown read-only, or the reverse.
#[gpui_kit::test]
fn each_reason_opens_the_view_and_each_edge_below_it_a_text_tab(cx: &mut TestAppContext) {
    let long_among = |lines: usize| "a".repeat(20 * 1024) + &"\nx".repeat(lines - 1);
    for (name, bytes, lead) in [
        ("lines.log", b"\n".repeat(2_000_000), Some("lines.log has more than 2 million lines:")),
        ("fewer.log", b"\n".repeat(1_999_999), None),
        ("long.log", long_among(5_000).into_bytes(), Some("long.log has a line longer than 16 KB:")),
        ("few-long.log", long_among(4_000).into_bytes(), None),
        ("size.log", vec![b'a'; 1_000], Some("size.log is large (1000 B):")),
        ("under.log", vec![b'a'; 999], None),
    ] {
        // A folder per row: the layout kept for a folder would bring the tab of the row before back.
        let (_guard, folder) = folder_with(&[(name, &bytes)]);
        let app = opened(cx, &folder);
        let limits = if name.starts_with("size") || name.starts_with("under") { size_limit(1_000) } else { Limits::PRODUCT };
        large_setup(cx, limits, BLOCK);
        app.open_kept(&folder.join(name), cx);
        app.wait_within(Duration::from_secs(60), "the file", cx, |app, cx| {
            app.large(cx).is_some() || app.editor_text(cx).is_some_and(|text| text.len() == bytes.len())
        });
        assert_eq!(app.large(cx).is_some(), lead.is_some(), "{name}");
        if let Some(lead) = lead {
            let (shown, rest) = app.words(cx).unwrap();
            assert_eq!(shown, lead);
            assert!(rest.starts_with("read-only, read in parts"), "{rest}");
        }
    }
}

fn gutter(app: &Fixture, cx: &mut TestAppContext) -> (Pixels, Vec<Option<u64>>) {
    let drawn = app.large_drawn(cx);
    (drawn.gutter_right, numbers(&drawn.rows))
}

// Breaks (bug): wrong numbers after the first scan step, a number on a continuation row, a gutter that jumps.
#[gpui_kit::test]
fn the_gutter_numbers_the_lines_the_scan_has_passed_and_never_moves(cx: &mut TestAppContext) {
    let long = "a".repeat(10_000) + "\nsecond\nthird\n";
    let (_guard, folder) = folder_with(&[("long.log", long.as_bytes()), ("many.log", numbered_lines(2_000).as_bytes())]);
    let app = opened(cx, &folder);
    large_setup(cx, size_limit(100), BLOCK);
    app.open_kept(&folder.join("long.log"), cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    let (_, shown) = gutter(&app, cx);
    assert_eq!(shown[..5], [Some(1), None, None, Some(2), Some(3)]);
    app.close_tab("long.log", cx);

    let probe = large_setup(cx, size_limit(100), 64);
    let _release = Release(probe.clone());
    // The viewport reads the block once; the scan stops at its second read of it, 192 bytes in.
    probe.hold(192, 1);
    app.open_kept(&folder.join("many.log"), cx);
    app.wait_within(CAP, "the first blocks", cx, |app, cx| {
        app.large_drawn(cx).rows.first().is_some_and(|row| row.number == Some(1))
    });
    app.wait_within(CAP, "the held block", cx, |_, _| probe.reads().iter().filter(|offset| **offset == 192).count() == 2);
    app.frame(cx);
    let (right, held) = gutter(&app, cx);
    // Lines of 10 bytes: those starting before byte 192 are numbered.
    assert_eq!(held[..20], (1..=20).map(Some).collect::<Vec<_>>()[..]);
    assert!(held.len() > 25 && held[20..].iter().all(Option::is_none), "{held:?}");

    probe.release_all();
    app.wait_for_scan(cx);
    app.frame(cx);
    let (after, all) = gutter(&app, cx);
    assert_eq!(all, (1..=all.len() as u64).map(Some).collect::<Vec<_>>());
    assert_eq!(after, right, "the gutter does not move");
}

// Breaks (bug): two editors that look different.
#[gpui_kit::test]
fn a_large_file_looks_like_a_read_only_text_tab(cx: &mut TestAppContext) {
    let text = numbered_lines(20) + "\tx\nxxxxx\n";
    let long = text.clone() + &numbered_lines(40);
    let (_guard, folder) = folder_with(&[("small.log", text.as_bytes()), ("big.log", long.as_bytes())]);
    for name in ["small.log", "big.log"] {
        std::fs::set_permissions(folder.join(name), std::fs::Permissions::from_mode(0o444)).unwrap();
    }
    let app = opened(cx, &folder);
    large_setup(cx, size_limit(text.len() as u64 + 1), BLOCK);
    app.open_kept(&folder.join("small.log"), cx);
    app.wait_for_editor_text(&text, cx);
    app.frame(cx);
    let (row, gutter_style) = cx.update(|cx| {
        let view = app.app.read(cx).active_view(cx).unwrap().downcast::<TextView>().unwrap();
        let view = view.read(cx);
        (view.cursor_bounds(cx).unwrap(), view.gutter_style())
    });

    app.open_kept(&folder.join("big.log"), cx);
    let rows = app.wait_for_rows(cx);
    let drawn = app.large_drawn(cx);
    assert_eq!(rows[0].text, "line 0001");
    assert_eq!(rows[0].bounds.origin.y, row.origin.y, "the first row");
    assert_eq!(rows[1].bounds.origin.y - rows[0].bounds.origin.y, row.size.height, "the row height");
    assert_eq!(drawn.text_x, row.origin.x, "where the text starts");
    assert_eq!(drawn.font_size, px(theme::EDITOR_TEXT_SIZE));
    // The kit's gap and fold column stand between its numbers and its text.
    assert_eq!(drawn.gutter_right, row.origin.x - px(24.), "the numbers' right edge");
    // A tab is four columns wide: a tab and a letter take the room of five letters.
    assert_eq!((rows[20].text.as_str(), rows[21].text.as_str()), ("\tx", "xxxxx"));
    assert_eq!(rows[20].width, rows[21].width, "the tab");
    let ours = gpui_kit::component::input::GutterStyle::default()
        .with_line_number_color(drawn.number_color)
        .with_active_line_number_color(gpui_kit::rgb(theme::LINE_NUMBER_ACTIVE).into());
    assert_eq!(ours, gutter_style, "the numbers' colour");
}

// Breaks (bug): a large view that can write the file.
#[gpui_kit::test]
fn a_large_file_is_opened_for_reading_and_left_as_it_is(cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes())]);
    let path = folder.join("big.log");
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), 1024);
    app.open_kept(&path, cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    for byte in [5_000, 19_000, 0] {
        app.scroll_to(byte, cx);
        app.wait_for_rows(cx);
    }
    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    assert_eq!(std::fs::read(&path).unwrap(), text.as_bytes());
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), modified);
    // A tab with no text of its own must not make an empty file where the file was.
    std::fs::remove_file(&path).unwrap();
    cx.update(|cx| {
        let view = app.app.read(cx).active_view(cx).unwrap().downcast::<TextView>().unwrap();
        view.update(cx, |view, cx| view.ask_save(cx)).detach();
    });
    cx.run_until_parked();
    assert!(!path.exists(), "a save wrote the file");
    app.close_tab("big.log", cx);
    app.wait_within(CAP, "the thread to end", cx, |_, _| probe.live.load(Ordering::SeqCst) == 0);
    assert!(!probe.writable.load(Ordering::SeqCst), "the handle takes a write");
}

// Breaks (bug): a panic, or rows of a file that is not there any more. There is no new version to open: the file cannot
// be read any more.
#[gpui_kit::test]
fn a_file_cut_short_while_open_answers_no_rows_past_its_end(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let path = folder.join("big.log");
    let app = opened(cx, &folder);
    large_setup(cx, size_limit(100), 1024);
    app.open_kept(&path, cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    File::options().write(true).open(&path).unwrap().set_len(100).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    app.scroll_to(10_000, cx);
    let notices = app.wait_for_toast(cx);
    assert_eq!(notices, [format!("Cannot read {}: it became shorter.", below_folder(&path))]);
    app.frame(cx);
    assert!(app.large_drawn(cx).rows.is_empty(), "{:?}", numbers(&app.large_drawn(cx).rows));
}

// Breaks (bug): the loading tab of a file that turns out large by its lines goes and a second tab comes, the preview is
// lost, or the focus jumps.
#[gpui_kit::test]
fn a_file_found_large_by_its_lines_takes_the_loading_tabs_place(cx: &mut TestAppContext) {
    let lines = b"\n".repeat(2_000_000);
    let (_guard, folder) = folder_with(&[("a.txt", b"a\n"), ("big.log", &lines)]);
    let app = opened(cx, &folder);
    large_setup(cx, Limits::PRODUCT, BLOCK);
    let hold = cx.update(|cx| Hold::new(Step::Open, cx));
    app.click_file("big.log", cx);
    app.wait_within(Duration::from_secs(60), "the loading tab", cx, |app, cx| app.shows("text-loading", cx));
    assert_eq!(app.preview_labels(cx), ["big.log"]);
    hold.release_one();
    app.wait_within(Duration::from_secs(60), "the large view", cx, |app, cx| app.large(cx).is_some());
    assert_eq!((app.tabs(cx), app.preview_labels(cx)), (vec!["big.log".to_string()], vec!["big.log".to_string()]));
    assert_eq!(app.panels(cx).len(), 1);
    app.type_key("down", None, cx);
    app.type_key("up", None, cx);
    drop(hold);

    app.open_kept(&folder.join("big.log"), cx);
    assert_eq!(app.tabs(cx), ["big.log"], "the same tab, kept");
    assert!(app.preview_labels(cx).is_empty());
}
