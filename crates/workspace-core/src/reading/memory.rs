//! How much memory a reading process may hold. macOS does not enforce a limit on a process, so the
//! allocator counts what is in use. It counts nothing until a reading process arms it.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering::Relaxed};

/// How a reading process ends when a file needs more than it may hold.
pub(super) const FULL: i32 = 3;

static ARMED: AtomicBool = AtomicBool::new(false);
/// Bytes in use since counting began. Freeing what was there before can take it below zero.
static USED: AtomicIsize = AtomicIsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(usize::MAX);

pub(super) fn arm() {
    ARMED.store(true, Relaxed);
}

pub(super) fn limit(most: usize) {
    MOST.store(most, Relaxed);
}

fn count(more: isize) {
    if !ARMED.load(Relaxed) {
        return;
    }
    let used = USED.fetch_add(more, Relaxed).saturating_add(more);
    if more > 0 && usize::try_from(used).is_ok_and(|used| used > MOST.load(Relaxed)) {
        // Whatever leaving needs is no longer counted.
        ARMED.store(false, Relaxed);
        std::process::exit(FULL);
    }
}

/// The system's allocator, with the count beside it.
struct Counted;

// SAFETY: every call goes to the system's allocator unchanged. Counting allocates nothing.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(size as isize - layout.size() as isize);
        unsafe { System.realloc(at, layout, size) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counted = Counted;
