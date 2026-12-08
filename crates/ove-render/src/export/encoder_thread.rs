//! The export's file writer (the FFmpeg muxer and its encoders) on a thread of its own, with a time limit on every
//! call.
//!
//! An encoder is native code: a driver or an operating-system encoder that stops answering cannot be interrupted, and
//! an export that called it directly would wait for it forever (CI runs hung for hours in video-encode tests). Here the
//! export sends each operation (open, one frame, a block of sound, the flush) to the writer's thread and waits at most
//! [`stall_limit`] for the answer. Without an answer the export fails with a message that names the encoder and the
//! operation, and the writer's thread is left to finish on its own, as the hardware probe leaves a test encode that
//! timed out. When it does finish, it closes the file and removes the partial file.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// How long one call into the writer (open the encoders, encode one frame, flush) may take before the export counts
/// it as stuck. The slowest legitimate call is a hardware encoder's open with its test picture (a few seconds) or the
/// flush of an encoder with look-ahead at 2160 lines; two minutes leaves a wide margin on a loaded machine.
/// `OVE_ENCODER_STALL_SECS` overrides it.
pub fn stall_limit() -> Duration {
    static LIMIT: OnceLock<Duration> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        std::env::var("OVE_ENCODER_STALL_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|s| s.is_finite() && *s > 0.0)
            .map_or(Duration::from_secs(120), Duration::from_secs_f64)
    })
}

/// A limit as people read it: "120 s", or "250 ms" below a second.
pub fn describe(limit: Duration) -> String {
    match limit.as_secs_f64() {
        s if s >= 1.0 => format!("{} s", s.round()),
        s => format!("{} ms", (s * 1000.0).round()),
    }
}

thread_local! {
    /// The step the writer's thread is in (see [`note`]); set only on writer threads.
    static STEP: std::cell::RefCell<Option<Arc<Mutex<String>>>> = const { std::cell::RefCell::new(None) };
}

/// Notes the step the writer is in now (opening one encoder, its test picture, the file header), so that a call that
/// stalls names it. Does nothing off a writer's thread.
pub fn note(step: impl FnOnce() -> String) {
    STEP.with(|s| {
        if let Some(shared) = s.borrow().as_ref()
            && let Ok(mut current) = shared.lock()
        {
            *current = step();
        }
    });
}

/// A call into the writer did not answer within the limit, or the writer's thread stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// No answer within the limit: what was asked, the last step noted during it (empty when none), and the limit.
    Stalled { what: String, step: String, limit: Duration },
    /// The writer's thread ended (a panic in the writer), or an earlier call stalled.
    Stopped { what: String },
}

type Job<S> = Box<dyn FnOnce(&mut Option<S>) + Send>;

/// The writer's thread. `S` (the muxer) is made, used and dropped on that thread only, so it needs not be `Send`.
pub struct EncoderThread<S: 'static> {
    jobs: Option<Sender<Job<S>>>,
    limit: Duration,
    abandoned: Arc<AtomicBool>,
    /// The step noted by the call in progress ([`note`]).
    step: Arc<Mutex<String>>,
}

impl<S: 'static> EncoderThread<S> {
    /// Starts the thread. `partial` is removed when the thread ends after the export gave up on it.
    pub fn start(limit: Duration, partial: Option<PathBuf>) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Job<S>>();
        let abandoned = Arc::new(AtomicBool::new(false));
        let gave_up = abandoned.clone();
        let step = Arc::new(Mutex::new(String::new()));
        let noted = step.clone();
        std::thread::Builder::new().name("export-writer".into()).spawn(move || {
            STEP.with(|s| *s.borrow_mut() = Some(noted.clone()));
            let mut state: Option<S> = None;
            for job in rx {
                if let Ok(mut s) = noted.lock() {
                    s.clear();
                }
                job(&mut state);
            }
            // Closes the file (and frees the encoders) here, on the thread that opened them.
            drop(state);
            if gave_up.load(Ordering::SeqCst)
                && let Some(p) = partial
            {
                let _ = std::fs::remove_file(p);
            }
        })?;
        Ok(EncoderThread { jobs: Some(tx), limit, abandoned, step })
    }

    /// Runs `f` on the writer's thread and returns its result, or an error when it does not answer within the limit.
    /// After a stalled call every later call fails at once.
    pub fn call<R: Send + 'static>(
        &self,
        what: impl Into<String>,
        f: impl FnOnce(&mut Option<S>) -> R + Send + 'static,
    ) -> Result<R, CallError> {
        let what = what.into();
        let jobs = match &self.jobs {
            Some(j) if !self.abandoned.load(Ordering::SeqCst) => j,
            _ => return Err(CallError::Stopped { what }),
        };
        let (tx, rx) = mpsc::sync_channel::<R>(1);
        let job: Job<S> = Box::new(move |state| {
            let _ = tx.send(f(state));
        });
        if jobs.send(job).is_err() {
            return Err(CallError::Stopped { what });
        }
        match rx.recv_timeout(self.limit) {
            Ok(r) => Ok(r),
            Err(RecvTimeoutError::Timeout) => {
                self.abandoned.store(true, Ordering::SeqCst);
                let step = self.step.lock().map(|s| s.clone()).unwrap_or_default();
                Err(CallError::Stalled { what, step, limit: self.limit })
            }
            Err(RecvTimeoutError::Disconnected) => Err(CallError::Stopped { what }),
        }
    }

    /// True once a call stalled: the thread is left to finish on its own.
    pub fn stalled(&self) -> bool {
        self.abandoned.load(Ordering::SeqCst)
    }
}

impl<S: 'static> Drop for EncoderThread<S> {
    /// Ends the thread once its queued calls are done; never waits for it.
    fn drop(&mut self) {
        self.jobs.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn calls_run_in_order_on_one_thread_and_return_their_results() {
        let t = EncoderThread::<Vec<u32>>::start(Duration::from_secs(5), None).unwrap();
        t.call("open", |s| *s = Some(Vec::new())).unwrap();
        let first = t.call("name", |_| std::thread::current().name().map(str::to_string)).unwrap();
        for i in 0..10 {
            t.call(format!("frame {i}"), move |s| s.as_mut().unwrap().push(i)).unwrap();
        }
        let second = t.call("name", |_| std::thread::current().name().map(str::to_string)).unwrap();
        assert_eq!(first.as_deref(), Some("export-writer"));
        assert_eq!(first, second);
        assert_eq!(t.call("read", |s| s.clone().unwrap()).unwrap(), (0..10).collect::<Vec<_>>());
    }

    /// A call that never answers fails after the limit, names what was asked, and every later call fails at once;
    /// when the stuck call finally returns, the thread removes the partial file.
    #[test]
    fn a_stuck_call_fails_after_the_limit_and_the_thread_cleans_up_later() {
        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("out.mp4.partial");
        std::fs::write(&partial, b"x").unwrap();
        let t = EncoderThread::<()>::start(Duration::from_millis(200), Some(partial.clone())).unwrap();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let asked = Instant::now();
        let r = t.call("frame 12 of 300", move |_| {
            note(|| "a test picture through h264_mf".into());
            let _ = release_rx.recv();
        });
        let waited = asked.elapsed();
        assert_eq!(
            r,
            Err(CallError::Stalled {
                what: "frame 12 of 300".into(),
                step: "a test picture through h264_mf".into(),
                limit: Duration::from_millis(200)
            })
        );
        assert!(waited >= Duration::from_millis(200) && waited < Duration::from_secs(5), "{waited:?}");
        assert!(t.stalled());
        assert_eq!(t.call("flush", |_| ()), Err(CallError::Stopped { what: "flush".into() }));
        drop(t);
        assert!(partial.exists(), "the stuck call still holds the file");
        release_tx.send(()).unwrap();
        let start = Instant::now();
        while partial.exists() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!partial.exists(), "removed once the stuck call returned");
    }

    #[test]
    fn a_panic_in_the_writer_is_an_error_not_a_hang() {
        let t = EncoderThread::<()>::start(Duration::from_secs(5), None).unwrap();
        let r = t.call("open", |_| -> u8 { panic!("boom") });
        assert_eq!(r, Err(CallError::Stopped { what: "open".into() }));
    }
}
