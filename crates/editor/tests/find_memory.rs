//! The memory a search of a large file takes, counted by this binary's own allocator: one test, so nothing else
//! allocates.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use editor::disk::Stamp;
use editor::find::{Pieces, Query};
use editor::large::{LargeThread, Reply, Request, Setup, Source};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: every call goes to the system's allocator unchanged; the counters allocate nothing.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        PEAK.fetch_max(LIVE.fetch_add(layout.size(), Relaxed) + layout.size(), Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const LINE: u64 = 4 << 20;

/// One line of `LINE` bytes "a" without a line end, made as it is read.
struct OneLine;

impl Source for OneLine {
    fn len(&self) -> io::Result<u64> {
        Ok(LINE)
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let n = buf.len().min(LINE.saturating_sub(offset) as usize);
        buf[..n].fill(b'a');
        Ok(n)
    }
}

// Breaks (bug, AR-24): the whole line, or its whole decoded text, held to be searched: memory as large as a line.
#[test]
fn a_search_holds_a_block_and_a_piece_of_a_long_line_and_no_more() {
    const CAP: Duration = Duration::from_secs(60);
    let open = Box::new(|| {
        let stamp = Stamp { len: LINE, modified: SystemTime::now(), id: None };
        Ok((Box::new(OneLine) as Box<dyn Source + Send>, stamp))
    });
    let (send, replies) = mpsc::channel();
    let pieces = Pieces { piece: 64 * 1024, overlap: 1024 };
    let setup = Setup { block: 4096, pieces, ..Setup::PRODUCT };
    let thread = LargeThread::spawn(open, setup, Box::new(|| None), move |reply| {
        let _ = send.send(reply);
    })
    .unwrap();
    assert!(matches!(replies.recv_timeout(CAP).expect("no reply"), Reply::Opened { .. }));

    let before = LIVE.load(Relaxed);
    PEAK.store(before, Relaxed);
    let query = Query { text: "zzz".into(), ..Query::default() };
    thread.request(Request::Find { seq: 1, query: Some(query), top: 0 });
    loop {
        match replies.recv_timeout(CAP).expect("no reply") {
            Reply::Found { found: Ok(found), .. } if found.done => break,
            Reply::Failed(what, error) => panic!("the thread failed: {what:?}: {error}"),
            _ => {}
        }
    }
    let taken = PEAK.load(Relaxed) - before;
    assert!(taken < 1 << 20, "{taken} bytes for a line of {LINE}");
}
