//! Short waits that end on time, for playback ticks.
//!
//! A plain sleep is not precise everywhere. macOS coalesces timers: on GitHub's macOS runner (a 3-core VM) every 2 ms
//! wait took 10 ms, whether `thread::sleep`, a channel timeout or `mach_wait_until`, and at any thread QoS; a kqueue
//! timer marked critical (`NOTE_CRITICAL`, no leeway) took 2.05 ms. Windows sleeps precisely with `thread::sleep`
//! (Rust uses a high-resolution waitable timer) but not with a channel timeout, which waits in 15.6 ms steps.

use std::time::Duration;

/// Sleeps for `d`, ending as close to `d` as the system allows (a critical kqueue timer on macOS, `thread::sleep`
/// elsewhere).
pub fn sleep(d: Duration) {
    #[cfg(target_os = "macos")]
    if mac::sleep(d) {
        return;
    }
    std::thread::sleep(d);
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;
    use std::time::Duration;

    #[repr(C)]
    struct Kevent64 {
        ident: u64,
        filter: i16,
        flags: u16,
        fflags: u32,
        data: i64,
        udata: u64,
        ext: [u64; 2],
    }

    unsafe extern "C" {
        fn kqueue() -> i32;
        fn kevent64(
            kq: i32,
            changes: *const Kevent64,
            nchanges: i32,
            events: *mut Kevent64,
            nevents: i32,
            flags: u32,
            timeout: *const u8,
        ) -> i32;
    }

    const EVFILT_TIMER: i16 = -7;
    const EV_ADD: u16 = 0x0001;
    const EV_ONESHOT: u16 = 0x0010;
    const NOTE_LEEWAY: u32 = 0x0000_0010;
    const NOTE_CRITICAL: u32 = 0x0000_0020;
    const NOTE_USECONDS: u32 = 0x0000_0002;

    thread_local! {
        /// This thread's kqueue for its timers (-1: not opened yet or unavailable).
        static KQ: Cell<i32> = const { Cell::new(-1) };
    }

    /// Waits on a one-shot critical timer; false when kqueue is unavailable (the caller sleeps instead).
    pub(super) fn sleep(d: Duration) -> bool {
        let kq = KQ.with(|k| {
            if k.get() < 0 {
                // SAFETY: `kqueue` takes no arguments and returns a descriptor or -1. The descriptor stays open for
                // the thread's life (one per thread that waits this way).
                k.set(unsafe { kqueue() });
            }
            k.get()
        });
        if kq < 0 {
            return false;
        }
        let micros = i64::try_from(d.as_micros()).unwrap_or(i64::MAX).max(1);
        let change = Kevent64 {
            ident: 1,
            filter: EVFILT_TIMER,
            flags: EV_ADD | EV_ONESHOT,
            // `NOTE_LEEWAY` with `ext[1]` = 0: no leeway; `NOTE_CRITICAL`: not coalesced with other timers.
            fflags: NOTE_USECONDS | NOTE_CRITICAL | NOTE_LEEWAY,
            data: micros,
            udata: 0,
            ext: [0, 0],
        };
        let mut event = Kevent64 { ident: 0, filter: 0, flags: 0, fflags: 0, data: 0, udata: 0, ext: [0, 0] };
        // SAFETY: `change` and `event` are valid `kevent64_s` values for the duration of the call; one change in, at
        // most one event out, no timeout (the one-shot timer ends the wait).
        let n = unsafe { kevent64(kq, &change, 1, &mut event, 1, 0, std::ptr::null()) };
        n == 1
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    #[test]
    fn a_short_wait_ends_on_time() {
        let mut v: Vec<f64> = (0..40)
            .map(|_| {
                let t = Instant::now();
                super::sleep(Duration::from_millis(2));
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        v.sort_by(f64::total_cmp);
        assert!(v[0] >= 1.9, "never shorter than asked: {:.2} ms", v[0]);
        assert!(v[20] < 6.0, "median {:.2} ms for a 2 ms wait", v[20]);
    }
}
