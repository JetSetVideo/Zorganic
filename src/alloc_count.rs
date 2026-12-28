//! Counting global allocator — the runtime proof behind the
//! "zero allocations on the hot path" rule. The HUD reads it every frame and
//! the Gauntlet tests assert on the per-thread counter.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

pub struct CountingAlloc;

static TOTAL_ALLOCS: AtomicU64 = AtomicU64::new(0);
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    // const-initialised and Drop-free: safe to touch from inside the allocator.
    static THREAD_ALLOCS: Cell<u64> = const { Cell::new(0) };
}

#[inline]
fn on_alloc(size: usize) {
    TOTAL_ALLOCS.fetch_add(1, Relaxed);
    let live = LIVE_BYTES.fetch_add(size, Relaxed) + size;
    PEAK_BYTES.fetch_max(live, Relaxed);
    let _ = THREAD_ALLOCS.try_with(|c| c.set(c.get() + 1));
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            on_alloc(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            on_alloc(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        LIVE_BYTES.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            LIVE_BYTES.fetch_sub(layout.size(), Relaxed);
            on_alloc(new_size);
        }
        p
    }
}

/// Allocations made by the calling thread since it started.
pub fn thread_allocations() -> u64 {
    THREAD_ALLOCS.try_with(|c| c.get()).unwrap_or(0)
}

/// Allocations made by the whole process.
pub fn total_allocations() -> u64 {
    TOTAL_ALLOCS.load(Relaxed)
}

/// Bytes currently held by the Rust heap.
pub fn live_bytes() -> usize {
    LIVE_BYTES.load(Relaxed)
}

/// High-water mark of [`live_bytes`].
pub fn peak_bytes() -> usize {
    PEAK_BYTES.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_thread_local_allocations() {
        let before = thread_allocations();
        let v: Vec<u8> = Vec::with_capacity(32);
        assert!(thread_allocations() > before);
        drop(v);
        let mid = thread_allocations();
        let x = 3u64.wrapping_mul(7);
        assert_eq!(thread_allocations(), mid, "pure arithmetic must not allocate ({x})");
        assert!(total_allocations() >= thread_allocations());
        // Other test threads allocate meanwhile: read live first, let peak catch up.
        let live = live_bytes();
        assert!((0..1000).any(|_| { std::thread::yield_now(); peak_bytes() >= live }));
    }
}
