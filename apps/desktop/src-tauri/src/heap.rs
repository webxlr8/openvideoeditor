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

/// Gives memory the process freed back to the system: every native heap (where FFmpeg, the GPU driver and WebView2's
/// host side allocate) coalesces its free blocks and decommits the large ones. Freed memory otherwise stays
/// committed, and resident until the system trims it. Returns how many heaps were compacted. Windows only.
pub fn trim() -> usize {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Memory::{GetProcessHeaps, HEAP_FLAGS, HeapCompact};
        // SAFETY: the first call only counts the heaps (an empty slice); the second fills a buffer of that size (a
        // heap created in between is left out, which is harmless). `HeapCompact` takes a heap handle the system just
        // returned for this process and no flags; it only coalesces and decommits free blocks.
        unsafe {
            let n = GetProcessHeaps(&mut []) as usize;
            let mut heaps = vec![HANDLE::default(); n];
            let got = (GetProcessHeaps(&mut heaps) as usize).min(n);
            for h in &heaps[..got] {
                HeapCompact(*h, HEAP_FLAGS(0));
            }
            got
        }
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Asks the system to move this process's resident pages to the standby list (they come back on first touch, from
/// memory, without disk reads): what Windows does by itself under memory pressure. Windows only.
pub fn release_working_set() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        // SAFETY: the pseudo-handle of the current process needs no closing; (usize::MAX, usize::MAX) is the documented
        // request to remove as many pages as possible from the working set.
        let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
    }
}
