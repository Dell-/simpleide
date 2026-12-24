//! The memory decoding a picture takes, counted by this binary's own allocator: one test, so nothing else allocates.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use editor::picture::{self, MAX_SIDE};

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

// Breaks (bug): scaling a picture wider than a GPU texture through a buffer of 16 bytes a pixel: over 1 GB for a
// 12000 x 9000 photo.
#[test]
fn a_picture_scaled_for_the_gpu_takes_no_more_than_two_copies_of_its_pixels() {
    let (width, height) = (MAX_SIDE + 1_000, 1_000);
    let mut bytes = Vec::new();
    image::RgbImage::new(width, height).write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
    let before = LIVE.load(Relaxed);
    PEAK.store(before, Relaxed);
    let picture = picture::decode(&bytes).unwrap();
    let taken = PEAK.load(Relaxed) - before;
    assert_eq!(picture.pixels.0, MAX_SIDE);
    let copy = (width * height * 4) as usize;
    assert!(taken <= 2 * copy, "{taken} bytes for a picture of {copy}");
}
