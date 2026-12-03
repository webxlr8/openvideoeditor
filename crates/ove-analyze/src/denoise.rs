//! Speech clean-up with the DeepFilterNet3 model (add-audio-intelligence design D8): the signal processing around
//! the three model graphs (`enc`, `erb_dec`, `df_dec`), offline over a whole recording.
//!
//! - **Analysis**: 48 kHz mono, 960-sample frames every 480 samples with a power-complementary sine window, 481
//!   frequency bins per frame.
//! - **Features**: per frame, 32 ERB band powers in dB with a running-mean normalisation, and the complex values
//!   of the lowest 96 bins with a running unit-magnitude normalisation (both with a 1 s time constant).
//! - **Model**: the encoder sees the features two frames ahead (its look-ahead), so its outputs for frame `t` belong
//!   to frame `t`. The ERB decoder gives a gain per band; the deep-filter decoder gives five complex taps per low
//!   bin, applied to frames `t − 2 … t + 2` of the unprocessed spectrum.
//! - **Synthesis**: overlap-add with the same window. The output is moved earlier by the frame overlap (480
//!   samples), so the cleaned sound lines up with the original to the sample.
//!
//! Long recordings run in chunks: each chunk's model run also sees [`CONTEXT_FRAMES`] frames before it (to settle
//! the recurrent layers) and the look-ahead frames after it; only its own frames are kept.

use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

/// Sample rate the model works at.
pub const RATE: u32 = 48_000;
pub const FFT: usize = 960;
pub const HOP: usize = 480;
pub const BINS: usize = FFT / 2 + 1;
pub const ERB_BANDS: usize = 32;
pub const DF_BINS: usize = 96;
pub const DF_ORDER: usize = 5;
pub const DF_LOOKAHEAD: usize = 2;
pub const CONV_LOOKAHEAD: usize = 2;
/// Hidden size of the encoder embedding.
pub const EMB: usize = 512;
/// Frames per model run (10 s).
pub const CHUNK_FRAMES: usize = 1000;
/// Frames before a chunk that its run also sees, so the recurrent layers settle (2 s).
pub const CONTEXT_FRAMES: usize = 200;
/// Samples by which the processed sound lags the input before compensation.
pub const DELAY: usize = FFT - HOP;

const MIN_BAND_BINS: usize = 2;

/// Widths (in bins) of the ERB bands, lowest first; they add up to [`BINS`].
pub fn erb_widths() -> Vec<usize> {
    let to_erb = |f: f64| 9.265 * (1.0 + f / (24.7 * 9.265)).ln();
    let from_erb = |e: f64| 24.7 * 9.265 * ((e / 9.265).exp() - 1.0);
    let bin_hz = RATE as f64 / FFT as f64;
    let (lo, hi) = (to_erb(0.0), to_erb(RATE as f64 / 2.0));
    let step = (hi - lo) / ERB_BANDS as f64;
    let mut out = Vec::with_capacity(ERB_BANDS);
    let (mut prev, mut over) = (0usize, 0usize);
    for i in 1..=ERB_BANDS {
        let edge = (from_erb(lo + i as f64 * step) / bin_hz).round() as usize;
        let raw = edge.saturating_sub(prev).saturating_sub(over);
        let width = if raw < MIN_BAND_BINS {
            over = MIN_BAND_BINS - raw;
            MIN_BAND_BINS
        } else {
            over = 0;
            raw
        };
        out.push(width);
        prev = edge;
    }
    let total: usize = out.iter().sum();
    if let Some(last) = out.last_mut() {
        if total < BINS {
            *last += BINS - total;
        } else {
            *last -= total - BINS;
        }
    }
    out
}

/// The analysis and synthesis window: `sin(π/2 · sin²(π (n + ½) / N))`; squared, it overlap-adds to one at 50 %.
pub fn window() -> Vec<f32> {
    (0..FFT)
        .map(|n| {
            let s = (PI * (n as f32 + 0.5) / FFT as f32).sin();
            (0.5 * PI * s * s).sin()
        })
        .collect()
}

/// The three model graphs, as the caller runs them (tensors are flat, row-major).
pub trait Model {
    /// `feat_erb` [1, 1, T, 32] and `feat_spec` [1, 2, T, 96] → encoder outputs in order e0, e1, e2, e3, emb, c0.
    fn encode(&mut self, frames: usize, feat_erb: &[f32], feat_spec: &[f32]) -> crate::Result<Vec<Vec<f32>>>;
    /// emb, e3, e2, e1, e0 → band gains [1, 1, T, 32].
    fn erb_gains(&mut self, frames: usize, enc: &[Vec<f32>]) -> crate::Result<Vec<f32>>;
    /// emb, c0 → deep-filter taps [1, T, 96, 10].
    fn df_coefs(&mut self, frames: usize, enc: &[Vec<f32>]) -> crate::Result<Vec<f32>>;
}

struct Stft {
    fwd: Arc<dyn Fft<f32>>,
    inv: Arc<dyn Fft<f32>>,
    win: Vec<f32>,
}

impl Stft {
    fn new() -> Stft {
        let mut p = FftPlanner::new();
        Stft { fwd: p.plan_fft_forward(FFT), inv: p.plan_fft_inverse(FFT), win: window() }
    }

    /// Spectra of every frame: frame `t` covers samples `t·HOP − (FFT − HOP) .. t·HOP + HOP`.
    fn analyse(&self, x: &[f32]) -> Vec<Complex32> {
        let frames = x.len().div_ceil(HOP);
        let mut out = vec![Complex32::default(); frames * BINS];
        let mut buf = vec![Complex32::default(); FFT];
        let scale = 1.0 / FFT as f32;
        for t in 0..frames {
            let start = (t * HOP) as i64 - (FFT - HOP) as i64;
            for (n, b) in buf.iter_mut().enumerate() {
                let i = start + n as i64;
                let v = if i >= 0 { x.get(i as usize).copied().unwrap_or(0.0) } else { 0.0 };
                *b = Complex32::new(v * self.win[n] * scale, 0.0);
            }
            self.fwd.process(&mut buf);
            out[t * BINS..(t + 1) * BINS].copy_from_slice(&buf[..BINS]);
        }
        out
    }

    /// Overlap-add of every frame, then moved earlier by [`DELAY`]: `len` samples aligned with the input.
    fn synthesise(&self, spec: &[Complex32], len: usize) -> Vec<f32> {
        let frames = spec.len() / BINS;
        let mut out = vec![0.0f32; frames * HOP + FFT];
        let mut buf = vec![Complex32::default(); FFT];
        for t in 0..frames {
            let s = &spec[t * BINS..(t + 1) * BINS];
            buf[..BINS].copy_from_slice(s);
            for k in 1..FFT - BINS + 1 {
                buf[FFT - k] = s[k].conj();
            }
            self.inv.process(&mut buf);
            for n in 0..FFT {
                out[t * HOP + n] += buf[n].re * self.win[n];
            }
        }
        // Frame t's first sample is input sample t·HOP − DELAY, stored at t·HOP: output index i is input i − DELAY.
        out.into_iter().skip(DELAY).take(len).collect()
    }
}

/// Model inputs for every frame: ERB features [T, 32] and spec features [2, T, 96] (re plane, then im plane).
fn features(spec: &[Complex32], widths: &[usize]) -> (Vec<f32>, Vec<f32>) {
    let frames = spec.len() / BINS;
    let alpha = (-(HOP as f32) / RATE as f32).exp();
    let mut mean: Vec<f32> = (0..ERB_BANDS).map(|b| -60.0 - 30.0 * b as f32 / (ERB_BANDS - 1) as f32).collect();
    let mut unit: Vec<f32> = (0..DF_BINS).map(|b| 0.001 - 0.0009 * b as f32 / (DF_BINS - 1) as f32).collect();
    let mut erb = vec![0.0f32; frames * ERB_BANDS];
    let mut cplx = vec![0.0f32; 2 * frames * DF_BINS];
    for t in 0..frames {
        let s = &spec[t * BINS..(t + 1) * BINS];
        let mut f = 0;
        for (b, w) in widths.iter().enumerate() {
            let p = s[f..f + w].iter().map(|c| c.norm_sqr()).sum::<f32>() / *w as f32;
            f += w;
            let db = 10.0 * (p + 1e-10).log10();
            mean[b] = db * (1.0 - alpha) + mean[b] * alpha;
            erb[t * ERB_BANDS + b] = (db - mean[b]) / 40.0;
        }
        for k in 0..DF_BINS {
            unit[k] = s[k].norm() * (1.0 - alpha) + unit[k] * alpha;
            let n = s[k] / unit[k].max(1e-12).sqrt();
            cplx[t * DF_BINS + k] = n.re;
            cplx[frames * DF_BINS + t * DF_BINS + k] = n.im;
        }
    }
    (erb, cplx)
}

/// Cleans `x` (mono, [`RATE`]); the result has the same length and is aligned with `x` to the sample.
/// `progress` gets the fraction done and returns false to cancel (`Ok(None)`).
pub fn enhance(
    x: &[f32],
    model: &mut dyn Model,
    progress: &mut dyn FnMut(f64) -> bool,
) -> crate::Result<Option<Vec<f32>>> {
    let stft = Stft::new();
    let widths = erb_widths();
    // Room for the frame overlap and the look-ahead at the end.
    let mut padded = x.to_vec();
    padded.extend(std::iter::repeat_n(0.0, FFT + HOP * (CONV_LOOKAHEAD + DF_LOOKAHEAD)));
    let spec = stft.analyse(&padded);
    let frames = spec.len() / BINS;
    let (erb, cplx) = features(&spec, &widths);
    let mut out = spec.clone();
    let mut c0 = 0usize;
    while c0 < frames {
        let c1 = (c0 + CHUNK_FRAMES).min(frames);
        let a = c0.saturating_sub(CONTEXT_FRAMES);
        let b = (c1 + CONV_LOOKAHEAD + DF_LOOKAHEAD).min(frames);
        let n = b - a;
        // The encoder sees features CONV_LOOKAHEAD frames ahead: input row r is feature row a + r + CONV_LOOKAHEAD.
        let mut fe = vec![0.0f32; n * ERB_BANDS];
        let mut fs = vec![0.0f32; 2 * n * DF_BINS];
        for r in 0..n {
            let src = a + r + CONV_LOOKAHEAD;
            if src < frames {
                fe[r * ERB_BANDS..(r + 1) * ERB_BANDS].copy_from_slice(&erb[src * ERB_BANDS..(src + 1) * ERB_BANDS]);
                for c in 0..2 {
                    let from = c * frames * DF_BINS + src * DF_BINS;
                    fs[c * n * DF_BINS + r * DF_BINS..c * n * DF_BINS + (r + 1) * DF_BINS]
                        .copy_from_slice(&cplx[from..from + DF_BINS]);
                }
            }
        }
        let enc = model.encode(n, &fe, &fs)?;
        let gains = model.erb_gains(n, &enc)?;
        let coefs = model.df_coefs(n, &enc)?;
        for t in c0..c1 {
            let r = t - a;
            // Band gains on every bin.
            let mut f = 0;
            for (band, w) in widths.iter().enumerate() {
                let g = gains.get(r * ERB_BANDS + band).copied().unwrap_or(1.0);
                for k in f..f + w {
                    out[t * BINS + k] = spec[t * BINS + k] * g;
                }
                f += w;
            }
            // Deep filter on the low bins, over frames t − 2 … t + 2 of the unprocessed spectrum.
            for k in 0..DF_BINS {
                let mut acc = Complex32::default();
                for o in 0..DF_ORDER {
                    let src = t as i64 + o as i64 - (DF_ORDER - 1 - DF_LOOKAHEAD) as i64;
                    if src < 0 || src as usize >= frames {
                        continue;
                    }
                    let base = ((r * DF_BINS + k) * DF_ORDER + o) * 2;
                    let (Some(re), Some(im)) = (coefs.get(base), coefs.get(base + 1)) else { continue };
                    acc += spec[src as usize * BINS + k] * Complex32::new(*re, *im);
                }
                out[t * BINS + k] = acc;
            }
        }
        c0 = c1;
        if !progress(c0 as f64 / frames as f64) {
            return Ok(None);
        }
    }
    Ok(Some(stft.synthesise(&out, x.len())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_cover_every_bin_and_grow_with_frequency() {
        let w = erb_widths();
        assert_eq!(w.len(), ERB_BANDS);
        assert_eq!(w.iter().sum::<usize>(), BINS);
        assert!(w.iter().all(|b| *b >= MIN_BAND_BINS));
        assert!(w[ERB_BANDS - 1] > w[0]);
    }

    /// A model that passes everything: unit gains, and a deep filter of one tap on the current frame.
    struct Identity;
    impl Model for Identity {
        fn encode(&mut self, _: usize, _: &[f32], _: &[f32]) -> crate::Result<Vec<Vec<f32>>> {
            Ok(vec![])
        }
        fn erb_gains(&mut self, frames: usize, _: &[Vec<f32>]) -> crate::Result<Vec<f32>> {
            Ok(vec![1.0; frames * ERB_BANDS])
        }
        fn df_coefs(&mut self, frames: usize, _: &[Vec<f32>]) -> crate::Result<Vec<f32>> {
            let mut c = vec![0.0; frames * DF_BINS * DF_ORDER * 2];
            for t in 0..frames {
                for k in 0..DF_BINS {
                    // Tap o = DF_ORDER − 1 − DF_LOOKAHEAD is the current frame.
                    c[((t * DF_BINS + k) * DF_ORDER + (DF_ORDER - 1 - DF_LOOKAHEAD)) * 2] = 1.0;
                }
            }
            Ok(c)
        }
    }

    #[test]
    fn an_identity_model_gives_back_the_input_to_the_sample() {
        let x: Vec<f32> = (0..(RATE as usize * 25))
            .map(|i| {
                let t = i as f32 / RATE as f32;
                0.3 * (2.0 * PI * 220.0 * t).sin() + 0.2 * (2.0 * PI * 3_100.0 * t).sin() * (t * 3.0).sin()
            })
            .collect();
        let y = enhance(&x, &mut Identity, &mut |_| true).unwrap().unwrap();
        assert_eq!(y.len(), x.len());
        let worst = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst < 1e-4, "worst difference {worst}");
    }
}
