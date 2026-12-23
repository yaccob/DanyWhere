//! How much work something took, counted as the memory it asked for on its
//! own thread: the same number on every machine and under every load, which
//! no time is.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};

/// The system's allocator, with each thread's asking counted.
struct Counted;

#[global_allocator]
static COUNTED: Counted = Counted;

thread_local! {
    /// The bytes this thread has asked for so far.
    static ASKED_FOR: Cell<usize> = const { Cell::new(0) };
}

fn count(bytes: usize) {
    // A thread that ends may still ask for memory: that isn't counted.
    let _ = ASKED_FOR.try_with(|asked| asked.set(asked.get().wrapping_add(bytes)));
}

// SAFETY: every call goes to the system's allocator as it came.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        System.alloc_zeroed(layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(new_size);
        System.realloc(ptr, layout, new_size)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

/// What some work took.
#[derive(Debug)]
pub struct Took {
    /// The bytes it asked for on its thread, each copy of a text its length.
    pub bytes: usize,
    pub time: Duration,
}

impl Took {
    pub fn by<T>(work: impl FnOnce() -> T) -> Self {
        let began = Instant::now();
        let before = ASKED_FOR.get();
        let result = work();
        let bytes = ASKED_FOR.get().wrapping_sub(before);
        let time = began.elapsed();
        drop(result);
        Self { bytes, time }
    }

    /// Whether this work, on a text `times` as long as that of `small`, was
    /// at most twice as much per character; quadratic work is `times` as
    /// much per character.
    pub fn grew_as_the_text(&self, small: &Self, times: usize) -> bool {
        self.bytes <= small.bytes * times * 2
    }
}
