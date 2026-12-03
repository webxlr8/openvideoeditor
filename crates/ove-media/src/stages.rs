//! Per-stage timing of the preview and export pipelines (decode, scale, upload, composite, readback, present, colour
//! conversion, encode).
//!
//! Every stage is also a `tracing` span at debug level, so a log with `RUST_LOG=ove_stage=debug` shows the stages
//! of each frame. The counters below cost one relaxed atomic load per stage while they are off; turn them on with
//! [`enable`] (benchmarks, the budget tests, `OVE_STAGE_TIMINGS=1` in the app) and read them with [`snapshot`].
//! Work done on several threads adds up, so a stage's total can be larger than the wall time it overlapped.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

/// A pipeline stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Stage {
    /// Reading and decoding compressed video (including the copy back from a hardware decoder).
    Decode,
    /// Converting a decoded picture to RGBA at the size the compositor asked for (swscale or tone mapping).
    Scale,
    /// Handing a picture to the compositing backend (a GPU upload; a copy on the CPU backend).
    Upload,
    /// Compositing work of the backend (draws, grades, effects, blends), including waiting for the GPU to finish.
    Composite,
    /// Reading the finished frame back to memory.
    Readback,
    /// The viewer showing a frame (copy to the viewer, its upload and present).
    Present,
    /// RGBA to the encoder's Y'CbCr format.
    ColourConvert,
    /// Encoding and writing a picture.
    Encode,
    /// The time the compositor waited for a decoded frame (decode work running ahead on other threads overlaps
    /// with compositing; this is the part that did not).
    DecodeWait,
    /// The part of compositing spent waiting for the GPU to finish (counted in `Composite` too).
    GpuWait,
    /// A whole frame of the renderer (the overlay's "ms/frame"): waiting for decoded frames, uploads, compositing and
    /// the readback (for a frame read back later, up to handing it over).
    Frame,
}

impl Stage {
    pub const ALL: [Stage; 11] = [
        Stage::Decode,
        Stage::Scale,
        Stage::Upload,
        Stage::Composite,
        Stage::Readback,
        Stage::Present,
        Stage::ColourConvert,
        Stage::Encode,
        Stage::DecodeWait,
        Stage::GpuWait,
        Stage::Frame,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Stage::Decode => "decode",
            Stage::Scale => "scale",
            Stage::Upload => "upload",
            Stage::Composite => "composite",
            Stage::Readback => "readback",
            Stage::Present => "present",
            Stage::ColourConvert => "colour conversion",
            Stage::Encode => "encode",
            Stage::DecodeWait => "decode wait",
            Stage::GpuWait => "gpu wait",
            Stage::Frame => "whole frame",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

const N: usize = Stage::ALL.len();

static ON: AtomicBool = AtomicBool::new(false);
static TOTAL_NS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static COUNT: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static SAMPLES: Mutex<Vec<Vec<f32>>> = Mutex::new(Vec::new());

/// Turns the counters on or off (the spans are always there).
pub fn enable(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// True while the counters are on.
pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Clears every counter.
pub fn reset() {
    for i in 0..N {
        TOTAL_NS[i].store(0, Ordering::Relaxed);
        COUNT[i].store(0, Ordering::Relaxed);
    }
    if let Ok(mut s) = SAMPLES.lock() {
        s.clear();
    }
}

/// Adds one measurement of `stage` (milliseconds) while the counters are on.
pub fn record(stage: Stage, ms: f64) {
    if !enabled() {
        return;
    }
    let i = stage.index();
    TOTAL_NS[i].fetch_add((ms * 1e6) as u64, Ordering::Relaxed);
    COUNT[i].fetch_add(1, Ordering::Relaxed);
    if let Ok(mut s) = SAMPLES.lock() {
        if s.len() < N {
            s.resize(N, Vec::new());
        }
        // Bounded: about 10 minutes of 30 fps per stage.
        if s[i].len() < 20_000 {
            s[i].push(ms as f32);
        }
    }
}

/// Times `f` as one measurement of `stage`, inside a debug span named after the stage.
pub fn time<R>(stage: Stage, f: impl FnOnce() -> R) -> R {
    let span = tracing::debug_span!(target: "ove_stage", "stage", name = stage.name());
    let _entered = span.enter();
    if !enabled() {
        return f();
    }
    let started = Instant::now();
    let r = f();
    record(stage, started.elapsed().as_secs_f64() * 1e3);
    r
}

/// The counters of one stage.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StageStats {
    pub count: u64,
    pub total_ms: f64,
    pub median_ms: f64,
    pub p95_ms: f64,
}

impl StageStats {
    pub fn mean_ms(&self) -> f64 {
        if self.count == 0 { 0.0 } else { self.total_ms / self.count as f64 }
    }
}

/// The value at quantile `q` (0..=1) of `v` (sorted in place); 0 when empty.
pub fn quantile(v: &mut [f64], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let i = ((v.len() - 1) as f64 * q).round() as usize;
    v[i.min(v.len() - 1)]
}

/// Every stage measured since the last [`reset`].
pub fn snapshot() -> Vec<(Stage, StageStats)> {
    let samples = SAMPLES.lock().map(|s| s.clone()).unwrap_or_default();
    Stage::ALL
        .iter()
        .filter_map(|&st| {
            let i = st.index();
            let count = COUNT[i].load(Ordering::Relaxed);
            if count == 0 {
                return None;
            }
            let mut v: Vec<f64> = samples.get(i).map(|s| s.iter().map(|&x| f64::from(x)).collect()).unwrap_or_default();
            let median_ms = quantile(&mut v, 0.5);
            let p95_ms = quantile(&mut v, 0.95);
            Some((
                st,
                StageStats { count, total_ms: TOTAL_NS[i].load(Ordering::Relaxed) as f64 / 1e6, median_ms, p95_ms },
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_add_up_only_while_on() {
        // One test owns the process-wide counters in this crate's unit tests.
        reset();
        enable(false);
        time(Stage::Encode, || ());
        assert!(snapshot().is_empty());
        enable(true);
        for ms in [1.0, 2.0, 3.0, 10.0] {
            record(Stage::Decode, ms);
        }
        let x = time(Stage::Upload, || 7);
        assert_eq!(x, 7);
        let s = snapshot();
        let decode = s.iter().find(|(st, _)| *st == Stage::Decode).unwrap().1;
        assert_eq!(decode.count, 4);
        assert!((decode.total_ms - 16.0).abs() < 1e-6);
        assert!((decode.mean_ms() - 4.0).abs() < 1e-6);
        assert_eq!(decode.median_ms, 3.0);
        assert_eq!(decode.p95_ms, 10.0);
        assert!(s.iter().any(|(st, _)| *st == Stage::Upload));
        enable(false);
        reset();
    }
}
