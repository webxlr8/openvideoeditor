//! Bytes the Rust allocator holds for live allocations, for the memory diagnostics: debug builds (the app e2e runs)
//! wrap mimalloc in a counter, so a memory check can tell the Rust heap from native memory (FFmpeg, the GPU driver,
//! WebView2's host side) and from pages the allocator keeps. Release builds use mimalloc directly and report nothing.

use std::alloc::{GlobalAlloc, Layout};
use std::sync::atomic::{AtomicUsize, Ordering};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static COUNTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// mimalloc with a count of live bytes (see the module documentation).
pub struct Counting;

// SAFETY: every method forwards to mimalloc with the same arguments and returns its result unchanged; the counter
// is only bookkeeping and never affects which memory is returned or freed.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded unchanged (the caller upholds `GlobalAlloc::alloc`'s contract).
        let p = unsafe { mimalloc::MiMalloc.alloc(layout) };
        if !p.is_null() {
            LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded unchanged.
        let p = unsafe { mimalloc::MiMalloc.alloc_zeroed(layout) };
        if !p.is_null() {
            LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded unchanged (`ptr` came from this allocator with `layout`).
        unsafe { mimalloc::MiMalloc.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: forwarded unchanged.
        let p = unsafe { mimalloc::MiMalloc.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            if new_size >= layout.size() {
                LIVE.fetch_add(new_size - layout.size(), Ordering::Relaxed);
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        p
    }
}

/// Marks that the counting allocator is the global one (called by the program that installs it).
pub fn counting_installed() {
    COUNTING.store(true, Ordering::Relaxed);
}

/// Bytes in live Rust allocations, when this program counts them (debug builds).
pub fn live_bytes() -> Option<usize> {
    COUNTING.load(Ordering::Relaxed).then(|| LIVE.load(Ordering::Relaxed))
}

/// True when `addr` lies in memory mimalloc manages (its arenas and segments).
pub fn owns(addr: usize) -> bool {
    // SAFETY: mimalloc only compares the address with its own region table; the pointer is never dereferenced.
    unsafe { libmimalloc_sys::mi_is_in_heap_region(addr as *const std::ffi::c_void) }
}

/// Returns the pages mimalloc holds free to the system (decommits them): it otherwise purges only while threads keep
/// allocating, so after a burst of work on worker threads that then sleep, freed memory stays committed.
pub fn collect() {
    // SAFETY: `mi_collect` only walks mimalloc's own structures; forcing it is allowed from any thread at any time.
    unsafe { libmimalloc_sys::mi_collect(true) }
}

/// How often [`start_collector`] returns mimalloc's free pages.
const COLLECT_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// Starts a thread that calls [`collect`] every 30 s, so memory freed by worker threads that then sleep goes back to
/// the system (measured: about 24 MB less committed memory after the 200-files flow). Cheap: mimalloc only purges
/// what is pending.
pub fn start_collector() {
    let _ = std::thread::Builder::new().name("heap-collect".into()).spawn(|| {
        loop {
            std::thread::sleep(COLLECT_EVERY);
            collect();
        }
    });
}
