// Temporary diagnostic (branch claude/perf-macos): how long a 2 ms wait takes on this machine with each wait the
// engine could use. Built with plain rustc; no crates.
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

fn report(name: &str, mut v: Vec<f64>) {
    v.sort_by(f64::total_cmp);
    let q = |p: f64| v[((v.len() - 1) as f64 * p) as usize];
    println!("{name:<44} median {:6.2} ms  p90 {:6.2}  max {:6.2}", q(0.5), q(0.9), q(1.0));
}

fn measure(f: &mut dyn FnMut()) -> Vec<f64> {
    (0..200)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect()
}

#[cfg(target_os = "macos")]
mod mac {
    #[repr(C)]
    pub struct TimebaseInfo {
        pub numer: u32,
        pub denom: u32,
    }
    unsafe extern "C" {
        pub fn pthread_set_qos_class_self_np(qos: u32, rel: i32) -> i32;
        pub fn mach_absolute_time() -> u64;
        pub fn mach_wait_until(deadline: u64) -> i32;
        pub fn mach_timebase_info(info: *mut TimebaseInfo) -> i32;
    }
    #[repr(C)]
    pub struct Kevent64 {
        pub ident: u64,
        pub filter: i16,
        pub flags: u16,
        pub fflags: u32,
        pub data: i64,
        pub udata: u64,
        pub ext: [u64; 2],
    }
    #[repr(C)]
    pub struct TimeConstraint {
        pub period: u32,
        pub computation: u32,
        pub constraint: u32,
        pub preemptible: i32,
    }
    unsafe extern "C" {
        pub fn kqueue() -> i32;
        pub fn kevent64(kq: i32, ch: *const Kevent64, nch: i32, ev: *mut Kevent64, nev: i32, flags: u32, timeout: *const u8) -> i32;
        pub fn mach_thread_self() -> u32;
        pub fn thread_policy_set(thread: u32, flavor: u32, info: *const TimeConstraint, count: u32) -> i32;
    }
    pub const EVFILT_TIMER: i16 = -7;
    pub const EV_ADD: u16 = 0x1;
    pub const EV_ONESHOT: u16 = 0x10;
    pub const NOTE_USECONDS: u32 = 0x2;
    pub const NOTE_CRITICAL: u32 = 0x20;
    pub const NOTE_LEEWAY: u32 = 0x10;
    pub const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
    pub const QOS_CLASS_UTILITY: u32 = 0x11;
}

fn run(label: &str) {
    let d = Duration::from_millis(2);
    report(&format!("{label}: thread::sleep(2 ms)"), measure(&mut || std::thread::sleep(d)));
    let (_tx, rx) = channel::<()>();
    report(&format!("{label}: recv_timeout(2 ms)"), measure(&mut || drop(rx.recv_timeout(d))));
    #[cfg(target_os = "macos")]
    unsafe {
        let mut tb = mac::TimebaseInfo { numer: 0, denom: 0 };
        mac::mach_timebase_info(&mut tb);
        let ticks = 2_000_000u64 * u64::from(tb.denom) / u64::from(tb.numer);
        report(&format!("{label}: mach_wait_until(+2 ms)"), measure(&mut || {
            mac::mach_wait_until(mac::mach_absolute_time() + ticks);
        }));
        let kq = mac::kqueue();
        report(&format!("{label}: kevent timer 2 ms critical"), measure(&mut || {
            let ch = mac::Kevent64 { ident: 1, filter: mac::EVFILT_TIMER, flags: mac::EV_ADD | mac::EV_ONESHOT,
                fflags: mac::NOTE_USECONDS | mac::NOTE_CRITICAL | mac::NOTE_LEEWAY, data: 2000, udata: 0, ext: [0, 0] };
            let mut ev = mac::Kevent64 { ident: 0, filter: 0, flags: 0, fflags: 0, data: 0, udata: 0, ext: [0, 0] };
            mac::kevent64(kq, &ch, 1, &mut ev, 1, 0, std::ptr::null());
        }));
        let spin_until = |ms: f64| { let t = Instant::now(); while t.elapsed().as_secs_f64() * 1e3 < ms { std::thread::yield_now(); } };
        report(&format!("{label}: yield loop 2 ms"), measure(&mut || spin_until(2.0)));
    }
}

fn main() {
    println!("cpus: {:?}", std::thread::available_parallelism());
    run("main thread, default QoS");
    std::thread::spawn(|| run("spawned thread, default QoS")).join().unwrap();
    #[cfg(target_os = "macos")]
    {
        std::thread::spawn(|| {
            unsafe { mac::pthread_set_qos_class_self_np(mac::QOS_CLASS_USER_INTERACTIVE, 0) };
            run("spawned thread, QoS user-interactive");
        })
        .join()
        .unwrap();
        std::thread::spawn(|| {
            let mut tb = mac::TimebaseInfo { numer: 0, denom: 0 };
            unsafe { mac::mach_timebase_info(&mut tb) };
            let ms = |m: u32| (u64::from(m) * 1_000_000 * u64::from(tb.denom) / u64::from(tb.numer)) as u32;
            let pol = mac::TimeConstraint { period: ms(2), computation: ms(1) / 2, constraint: ms(1), preemptible: 1 };
            let r = unsafe { mac::thread_policy_set(mac::mach_thread_self(), 2, &pol, 4) };
            println!("time constraint policy: {r}");
            run("spawned thread, time-constraint policy");
        })
        .join()
        .unwrap();
        std::thread::spawn(|| {
            unsafe { mac::pthread_set_qos_class_self_np(mac::QOS_CLASS_UTILITY, 0) };
            run("spawned thread, QoS utility");
        })
        .join()
        .unwrap();
    }
    // Busy loop alongside (as when other test threads run).
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let hogs: Vec<_> = (0..std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2))
        .map(|_| {
            let s = stop.clone();
            std::thread::spawn(move || while !s.load(std::sync::atomic::Ordering::Relaxed) {})
        })
        .collect();
    std::thread::spawn(|| run("spawned thread, default QoS, all cores busy")).join().unwrap();
    #[cfg(target_os = "macos")]
    std::thread::spawn(|| {
        unsafe { mac::pthread_set_qos_class_self_np(mac::QOS_CLASS_USER_INTERACTIVE, 0) };
        run("spawned thread, QoS user-interactive, all cores busy");
    })
    .join()
    .unwrap();
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for h in hogs {
        let _ = h.join();
    }
}
