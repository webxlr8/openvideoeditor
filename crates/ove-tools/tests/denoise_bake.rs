//! add-audio-intelligence 4.2: the DeepFilterNet3 bake on recorded speech in steady pink noise at 5 dB SNR. Runs when
//! the model is installed in `OVE_MODELS_DIR` and `OVE_ONNXRUNTIME_LIB` names the runtime (else "skipped"); it never
//! downloads in a test.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]
#![cfg(feature = "media")]

use std::path::{Path, PathBuf};

fn speech() -> Vec<f32> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/e2e-app/fixtures/speech.wav");
    decode(&p)
}

fn decode(p: &Path) -> Vec<f32> {
    use ove_media::{AudioDecoder, AudioOutputSpec, SampleFormat, Samples};
    ove_media::init();
    let mut d =
        AudioDecoder::open(p, AudioOutputSpec { sample_rate: 48_000, channels: 1, format: SampleFormat::F32 }).unwrap();
    let mut x = Vec::new();
    while let Some(c) = d.next_chunk().unwrap() {
        if let Samples::F32(s) = c.samples {
            x.extend_from_slice(&s);
        }
    }
    x
}

fn wav(path: &Path, x: &[f32]) {
    let data: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for b in [16u32.to_le_bytes().to_vec(), 3u16.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec()] {
        out.extend(b);
    }
    out.extend_from_slice(&48_000u32.to_le_bytes());
    out.extend_from_slice(&(48_000u32 * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::write(path, out).unwrap();
}

/// Pink noise (three-pole economy filter over xorshift white noise).
fn pink(n: usize, seed: u64) -> Vec<f32> {
    let mut s = seed;
    let (mut b0, mut b1, mut b2) = (0.0f64, 0.0f64, 0.0f64);
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let w = (s >> 11) as f64 / (1u64 << 52) as f64 - 1.0;
            b0 = 0.99765 * b0 + w * 0.099_046;
            b1 = 0.963 * b1 + w * 0.296_516_4;
            b2 = 0.57 * b2 + w * 1.052_691_3;
            (b0 + b1 + b2 + w * 0.1848) as f32
        })
        .collect()
}

fn rms_db(x: &[f32]) -> f64 {
    let ms = x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64;
    10.0 * (ms + 1e-20).log10()
}

fn ready() -> bool {
    let installed =
        std::env::var_os("OVE_MODELS_DIR").map(PathBuf::from).is_some_and(|d| d.join("deepfilternet3").exists());
    if !installed || std::env::var_os("OVE_ONNXRUNTIME_LIB").is_none() {
        eprintln!("skipped: install deepfilternet3 in OVE_MODELS_DIR and set OVE_ONNXRUNTIME_LIB");
        return false;
    }
    true
}

#[test]
fn speech_in_noise_is_cleaned_and_stays_aligned() {
    if !ready() {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let rate = 48_000usize;
    let sp = speech();
    let gap = 2 * rate;
    // noise | speech | noise | speech | noise
    let total = 3 * gap + 2 * sp.len();
    let mut clean = vec![0.0f32; total];
    let speech_at = [gap, 2 * gap + sp.len()];
    for at in speech_at {
        clean[at..at + sp.len()].copy_from_slice(&sp);
    }
    // Speech level over its active parts (windows above −50 dBFS), noise 5 dB below it.
    let active: Vec<f32> = sp.chunks(480).filter(|w| rms_db(w) > -50.0).flatten().copied().collect();
    let speech_db = rms_db(&active);
    let noise = pink(total, 7);
    let g = 10f64.powf((speech_db - 5.0 - rms_db(&noise)) / 20.0) as f32;
    let noisy: Vec<f32> = clean.iter().zip(&noise).map(|(c, n)| c + g * n).collect();
    let input = d.path().join("noisy.wav");
    wav(&input, &noisy);
    let out = d.path().join("cache/audio/x_dfn3.flac");
    let stats = ove_tools::tools::audio_intel::bake_denoise(&input, &out, &mut |_| true).unwrap().unwrap();
    let wet = decode(&out);
    assert!((wet.len() as i64 - noisy.len() as i64).abs() <= 1, "{} vs {}", wet.len(), noisy.len());

    // Noise-only parts (away from the speech edges): at least 20 dB quieter.
    let margin = rate / 2;
    let noise_parts = [(margin, gap - margin), (gap + sp.len() + margin, 2 * gap + sp.len() - margin)];
    let mut reductions = Vec::new();
    for (a, b) in noise_parts {
        reductions.push(rms_db(&noisy[a..b]) - rms_db(&wet[a..b]));
    }
    // Speech parts: the level of the cleaned speech within 1 dB of the speech alone, over its active windows.
    let mut speech_diffs = Vec::new();
    for at in speech_at {
        let (mut c, mut w) = (Vec::new(), Vec::new());
        for k in (0..sp.len() - 480).step_by(480) {
            if rms_db(&sp[k..k + 480]) > -50.0 {
                c.extend_from_slice(&clean[at + k..at + k + 480]);
                w.extend_from_slice(&wet[at + k..at + k + 480]);
            }
        }
        speech_diffs.push(rms_db(&w) - rms_db(&c));
    }
    // Alignment: the cross-correlation of the cleaned and the clean speech peaks at lag 0 ± 1 sample.
    let (a, b) = (speech_at[0], speech_at[0] + sp.len());
    let lag = (-48i64..=48)
        .max_by(|x, y| {
            let corr =
                |l: i64| -> f64 { (a..b).map(|i| clean[i] as f64 * wet[(i as i64 + l) as usize] as f64).sum::<f64>() };
            corr(*x).total_cmp(&corr(*y))
        })
        .unwrap();
    let rtf = stats.compute_seconds / stats.seconds;
    eprintln!(
        "noise reduction {reductions:.1?} dB, speech level change {speech_diffs:.2?} dB, lag {lag} samples, \
         real-time factor {rtf:.3} ({:.2} s for {:.1} s)",
        stats.compute_seconds, stats.seconds
    );
    assert!(reductions.iter().all(|r| *r >= 20.0), "{reductions:?}");
    assert!(speech_diffs.iter().all(|d| d.abs() <= 1.0), "{speech_diffs:?}");
    assert!(lag.abs() <= 1, "lag {lag}");
}
