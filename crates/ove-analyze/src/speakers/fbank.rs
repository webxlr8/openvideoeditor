//! Log mel filter-bank frames as the speaker model was trained on them: 16 kHz samples in -1..1, 25 ms frames every
//! 10 ms (frames that would run past the end are dropped), DC offset removed per frame, pre-emphasis 0.97, a raised
//! cosine window to the power 0.85, a 512-point power spectrum, 80 triangular mel bands from 20 Hz to 8 kHz on the
//! `1127 ln(1 + f / 700)` scale, and the natural log (floored at the `f32` epsilon). This is the common speech
//! recognition filter bank with its usual defaults and no dither; `tests/speaker_fbank.rs` compares it to the
//! reference implementation's frames.

use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// Sample rate of the samples.
pub const RATE: usize = 16_000;
/// Samples per frame (25 ms).
pub const FRAME: usize = 400;
/// Samples between frame starts (10 ms).
pub const SHIFT: usize = 160;
/// FFT size (the frame zero-padded).
pub const NFFT: usize = 512;
/// Mel bands per frame.
pub const BANDS: usize = 80;
const LOW_HZ: f64 = 20.0;
const PREEMPH: f64 = 0.97;

fn mel(hz: f64) -> f64 {
    1127.0 * (1.0 + hz / 700.0).ln()
}

/// A filter bank with its window, mel weights and FFT plan, reusable across calls.
pub struct Fbank {
    window: Vec<f64>,
    /// For each band: the first FFT bin with a weight, and the weights from there.
    bands: Vec<(usize, Vec<f64>)>,
    fft: Arc<dyn Fft<f64>>,
}

impl Default for Fbank {
    fn default() -> Self {
        Fbank::new()
    }
}

impl Fbank {
    pub fn new() -> Fbank {
        let window = (0..FRAME)
            .map(|n| {
                let a = 2.0 * std::f64::consts::PI * n as f64 / (FRAME - 1) as f64;
                (0.5 - 0.5 * a.cos()).powf(0.85)
            })
            .collect();
        let (lo, hi) = (mel(LOW_HZ), mel(RATE as f64 / 2.0));
        let delta = (hi - lo) / (BANDS + 1) as f64;
        let bin_hz = RATE as f64 / NFFT as f64;
        let bands = (0..BANDS)
            .map(|b| {
                let left = lo + b as f64 * delta;
                let (center, right) = (left + delta, left + 2.0 * delta);
                let w: Vec<f64> = (0..NFFT / 2)
                    .map(|i| {
                        let m = mel(bin_hz * i as f64);
                        let up = (m - left) / (center - left);
                        let down = (right - m) / (right - center);
                        up.min(down).max(0.0)
                    })
                    .collect();
                let first = w.iter().position(|x| *x > 0.0).unwrap_or(0);
                let last = w.iter().rposition(|x| *x > 0.0).unwrap_or(0);
                (first, w[first..=last.max(first)].to_vec())
            })
            .collect();
        let fft = FftPlanner::new().plan_fft_forward(NFFT);
        Fbank { window, bands, fft }
    }

    /// Number of frames for `n` samples.
    pub fn frames(n: usize) -> usize {
        if n < FRAME { 0 } else { 1 + (n - FRAME) / SHIFT }
    }

    /// Log mel frames of `samples`, `BANDS` values per frame, frame after frame.
    pub fn compute(&self, samples: &[f32]) -> Vec<f32> {
        let frames = Fbank::frames(samples.len());
        let mut out = Vec::with_capacity(frames * BANDS);
        let mut buf = vec![Complex::new(0.0f64, 0.0); NFFT];
        let mut scratch = vec![Complex::new(0.0f64, 0.0); self.fft.get_inplace_scratch_len()];
        let mut frame = [0.0f64; FRAME];
        let mut power = vec![0.0f64; NFFT / 2 + 1];
        for f in 0..frames {
            let s = &samples[f * SHIFT..f * SHIFT + FRAME];
            let mean = s.iter().map(|x| *x as f64).sum::<f64>() / FRAME as f64;
            for (d, x) in frame.iter_mut().zip(s) {
                *d = *x as f64 - mean;
            }
            for i in (1..FRAME).rev() {
                frame[i] -= PREEMPH * frame[i - 1];
            }
            frame[0] -= PREEMPH * frame[0];
            for (i, c) in buf.iter_mut().enumerate() {
                *c = Complex::new(if i < FRAME { frame[i] * self.window[i] } else { 0.0 }, 0.0);
            }
            self.fft.process_with_scratch(&mut buf, &mut scratch);
            for (p, c) in power.iter_mut().zip(&buf) {
                *p = c.norm_sqr();
            }
            for (first, w) in &self.bands {
                let e: f64 = w.iter().zip(&power[*first..]).map(|(a, b)| a * b).sum();
                out.push(e.max(f32::EPSILON as f64).ln() as f32);
            }
        }
        out
    }
}

/// Subtracts each band's mean over `frames` (the model's `global-mean` feature normalisation), in place.
pub fn subtract_mean(frames: &mut [f32]) {
    let n = frames.len() / BANDS;
    if n == 0 {
        return;
    }
    let mut mean = [0.0f64; BANDS];
    for row in frames.chunks_exact(BANDS) {
        for (m, x) in mean.iter_mut().zip(row) {
            *m += *x as f64;
        }
    }
    for m in &mut mean {
        *m /= n as f64;
    }
    for row in frames.chunks_exact_mut(BANDS) {
        for (x, m) in row.iter_mut().zip(&mean) {
            *x = (*x as f64 - m) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_count_drops_partial_frames() {
        assert_eq!(Fbank::frames(399), 0);
        assert_eq!(Fbank::frames(400), 1);
        assert_eq!(Fbank::frames(559), 1);
        assert_eq!(Fbank::frames(560), 2);
        assert_eq!(Fbank::frames(16_000), 98);
    }

    #[test]
    fn a_tone_peaks_in_its_band_and_silence_is_floored() {
        let fb = Fbank::new();
        let tone: Vec<f32> = (0..4000)
            .map(|n| (0.5 * (2.0 * std::f64::consts::PI * 1000.0 * n as f64 / 16_000.0).sin()) as f32)
            .collect();
        let out = fb.compute(&tone);
        let row = &out[5 * BANDS..6 * BANDS];
        let peak = row.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, _)| i).unwrap_or(0);
        // 1 kHz sits about a third of the way up the mel scale from 20 Hz to 8 kHz.
        assert!((25..=32).contains(&peak), "peak band {peak}");
        let silent = fb.compute(&[0.0; 800]);
        assert!(silent.iter().all(|x| (*x - f32::EPSILON.ln()).abs() < 1e-3));
    }

    #[test]
    fn mean_subtraction_zeroes_each_band() {
        let mut f: Vec<f32> = (0..BANDS * 3).map(|i| i as f32).collect();
        subtract_mean(&mut f);
        for b in 0..BANDS {
            let s: f32 = (0..3).map(|r| f[r * BANDS + b]).sum();
            assert!(s.abs() < 1e-4);
        }
    }
}
