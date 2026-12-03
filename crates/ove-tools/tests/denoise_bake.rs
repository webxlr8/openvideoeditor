//! add-audio-intelligence 4.2: the DeepFilterNet3 bake on recorded speech in steady pink noise at 5 dB SNR; 4.3: the
//! mixer's blend of the original and the cleaned sound. Model tests run when the model is installed in
//! `OVE_MODELS_DIR` and `OVE_ONNXRUNTIME_LIB` names the runtime (else "skipped"); they never download in a test.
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

// add-audio-intelligence 4.3: the mixer blends the original and the cleaned sound by the amount.

/// A project with one audio item `i` [0, `secs`) of `file` (content id `cid`), with this denoise amount.
fn blend_doc(file: &Path, secs: f64, denoise: Option<f64>) -> ove_core::Document {
    use serde_json::json;
    let mut item =
        json!({"id": "i", "trackId": "a", "type": "audio", "startTime": 0, "endTime": secs, "mediaItemId": "m"});
    if let Some(d) = denoise {
        item["denoise"] = json!(d);
    }
    let ops: Vec<ove_core::Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "a", "name": "A", "order": 0, "type": "audio"}},
        {"op": "addMedia", "media": {"id": "m", "data": {"type": "audio", "fileName": "talk.wav", "duration": secs, "hasAudio": true}},
         "entry": {"mediaId": "m", "nativePath": file.display().to_string(), "ownedByBundle": false, "contentId": "cid"}},
        {"op": "addItem", "item": item}
    ]))
    .unwrap();
    ove_core::ops::apply_batch(&ove_core::Document::new("p", "t", 1), &ops).unwrap().doc
}

/// The mix of the whole item before the limiter (stereo), and the items it played without their cleaned sound.
fn mixed(bundle: &Path, doc: &ove_core::Document, frames: usize) -> (Vec<f32>, Vec<String>) {
    let mut m = ove_render::audio::Mixer::new(Some(bundle));
    let mut out = Vec::new();
    // In blocks, as playback and export read it.
    for k in (0..frames).step_by(4800) {
        let n = (frames - k).min(4800);
        out.extend(m.mix_raw(doc, (k as i64 * 1_000_000) / 48_000, n));
    }
    (out, m.unprocessed())
}

fn write_flac(path: &Path, x: &[f32]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    ove_analyze::flac::write(&mut f, x, 1, 48_000).unwrap();
    std::io::Write::flush(&mut f).unwrap();
}

/// The lag (in samples, within ±`max`) at which `b` correlates best with `a` over `a[from..to]`.
fn best_lag(a: &[f32], b: &[f32], from: usize, to: usize, max: i64) -> i64 {
    let corr = |l: i64| -> f64 { (from..to).map(|i| a[i] as f64 * b[(i as i64 + l) as usize] as f64).sum::<f64>() };
    (-max..=max).max_by(|x, y| corr(*x).total_cmp(&corr(*y))).unwrap()
}

#[test]
fn amount_50_is_the_average_of_original_and_cleaned_and_missing_copies_play_the_original() {
    let d = tempfile::tempdir().unwrap();
    let bundle = d.path().join("p.ove");
    std::fs::create_dir_all(&bundle).unwrap();
    let n = 2 * 48_000;
    // Original: a tone in pink noise. "Cleaned": the tone alone, a stand-in for the model's output.
    let tone: Vec<f32> = (0..n).map(|i| 0.3 * (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin()).collect();
    let noise = pink(n, 3);
    let noisy: Vec<f32> = tone.iter().zip(&noise).map(|(t, p)| t + 0.05 * p).collect();
    let input = d.path().join("talk.wav");
    wav(&input, &noisy);

    // No cleaned copy yet: the item plays its original sound and the mixer says so.
    let (pending, unprocessed) = mixed(&bundle, &blend_doc(&input, 2.0, Some(50.0)), n);
    let (original, none) = mixed(&bundle, &blend_doc(&input, 2.0, None), n);
    assert_eq!(pending, original, "until the copy is ready the original plays unchanged");
    assert_eq!((unprocessed, none), (vec!["i".to_string()], Vec::<String>::new()));

    write_flac(&ove_render::audio::clean_sound_path(&bundle, "cid"), &tone);
    let (cleaned, u100) = mixed(&bundle, &blend_doc(&input, 2.0, Some(100.0)), n);
    let (half, u50) = mixed(&bundle, &blend_doc(&input, 2.0, Some(50.0)), n);
    assert!(u100.is_empty() && u50.is_empty());
    let worst = half
        .iter()
        .zip(original.iter().zip(&cleaned))
        .map(|(h, (o, c))| (h - 0.5 * (o + c)).abs())
        .fold(0f32, f32::max);
    eprintln!("amount 50 against the average of amounts 0 and 100: largest difference {worst:e}");
    assert!(worst <= 1e-6, "{worst}");
    // At 100 the item is the cleaned copy, aligned to the sample with the original (left channel).
    let left = |v: &[f32]| v.iter().step_by(2).copied().collect::<Vec<f32>>();
    let (o, c) = (left(&original), left(&cleaned));
    let lag = best_lag(&o, &c, 4800, n - 4800, 48);
    eprintln!("cross-correlation peak of cleaned against original: lag {lag} samples");
    assert!(lag.abs() <= 1, "lag {lag}");
    assert!(cleaned != original, "the cleaned copy is used");
}

#[test]
fn the_baked_copy_blends_aligned_with_the_original() {
    if !ready() {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let bundle = d.path().join("p.ove");
    let sp = speech();
    let gap = 48_000;
    let mut x = vec![0.0f32; sp.len() + 2 * gap];
    x[gap..gap + sp.len()].copy_from_slice(&sp);
    let noise = pink(x.len(), 11);
    let noisy: Vec<f32> = x.iter().zip(&noise).map(|(s, p)| s + 0.02 * p).collect();
    let input = d.path().join("talk.wav");
    wav(&input, &noisy);
    let clean = ove_render::audio::clean_sound_path(&bundle, "cid");
    ove_tools::tools::audio_intel::bake_denoise(&input, &clean, &mut |_| true).unwrap().unwrap();
    let secs = x.len() as f64 / 48_000.0;
    let n = x.len();
    let (original, _) = mixed(&bundle, &blend_doc(&input, secs, None), n);
    let (cleaned, u) = mixed(&bundle, &blend_doc(&input, secs, Some(100.0)), n);
    let (half, _) = mixed(&bundle, &blend_doc(&input, secs, Some(50.0)), n);
    assert!(u.is_empty());
    let left = |v: &[f32]| v.iter().step_by(2).copied().collect::<Vec<f32>>();
    let (o, c) = (left(&original), left(&cleaned));
    let lag = best_lag(&o, &c, gap, gap + sp.len(), 48);
    let worst = half
        .iter()
        .zip(original.iter().zip(&cleaned))
        .map(|(h, (o, c))| (h - 0.5 * (o + c)).abs())
        .fold(0f32, f32::max);
    let noise_db = rms_db(&o[gap / 4..3 * gap / 4]) - rms_db(&c[gap / 4..3 * gap / 4]);
    eprintln!(
        "baked copy in the mixer: lag {lag} samples, amount 50 off the average by {worst:e}, noise {noise_db:.1} dB lower"
    );
    assert!(lag.abs() <= 1, "lag {lag}");
    assert!(worst <= 1e-6, "{worst}");
}

// add-audio-intelligence 4.4: what the export worker does before it renders.

#[test]
fn export_preparation_cleans_missing_copies_with_a_step_and_names_failures() {
    use ove_render::ExportSettings;
    use ove_render::export::Container;
    let d = tempfile::tempdir().unwrap();
    let bundle = d.path().join("p.ove");
    std::fs::create_dir_all(&bundle).unwrap();
    let wav_settings = ExportSettings::for_container(Container::Wav);

    // A copy that cannot be made (unreadable sound): refused, naming the item, before any model is needed.
    let bad = d.path().join("bad.wav");
    std::fs::write(&bad, b"no sound here").unwrap();
    let doc = blend_doc(&bad, 2.0, Some(70.0));
    let e =
        ove_tools::tools::audio_intel::clean_for_export(&doc, &bundle, &wav_settings, &mut |_, _| true).unwrap_err();
    assert_eq!(e.code, "export.denoise");
    assert!(e.message.contains("item i (“talk.wav”)"), "{}", e.message);
    // Allowed: no error, and nothing made.
    let allowed = ExportSettings { allow_unprocessed: true, ..wav_settings.clone() };
    ove_tools::tools::audio_intel::clean_for_export(&doc, &bundle, &allowed, &mut |_, _| true).unwrap();
    assert!(!ove_render::audio::clean_sound_path(&bundle, "cid").exists());
    // Video-only exports have no sound to clean.
    let silent = ExportSettings { audio: None, ..ExportSettings::default() };
    ove_tools::tools::audio_intel::clean_for_export(&doc, &bundle, &silent, &mut |_, _| true).unwrap();

    if !ready() {
        return;
    }
    let good = d.path().join("talk.wav");
    wav(&good, &speech());
    let secs = speech().len() as f64 / 48_000.0;
    let doc = blend_doc(&good, secs, Some(70.0));
    // Cancelled from the progress callback: nothing written.
    let e =
        ove_tools::tools::audio_intel::clean_for_export(&doc, &bundle, &wav_settings, &mut |_, _| false).unwrap_err();
    assert_eq!(e.code, "export.cancelled");
    assert!(!ove_render::audio::clean_sound_path(&bundle, "cid").exists());
    let mut steps = Vec::new();
    let mut last = 0.0;
    ove_tools::tools::audio_intel::clean_for_export(&doc, &bundle, &wav_settings, &mut |f, step| {
        assert!(f >= last - 1e-9, "progress goes forward");
        last = f;
        if steps.last().is_none_or(|s: &String| s != step) {
            steps.push(step.to_string());
        }
        true
    })
    .unwrap();
    assert_eq!(steps, ["Cleaning the sound of talk.wav"]);
    assert!(ove_render::audio::clean_sound_path(&bundle, "cid").is_file());
    // Nothing left to do now.
    let mut called = false;
    ove_tools::tools::audio_intel::clean_for_export(&doc, &bundle, &wav_settings, &mut |_, _| {
        called = true;
        true
    })
    .unwrap();
    assert!(!called);
}
