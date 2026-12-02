//! The speaker model's filter bank against the reference implementation (add-speakers-and-caption-tools task 1.2):
//! the frames of the test signal in tools/model-spike/speaker_fbank_reference.py, before and after removing the mean
//! over time, agree within 2e-3 (log energy).
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code: a failure here is a failed test")]

use ove_analyze::speakers::fbank::{BANDS, Fbank, subtract_mean};
use serde_json::Value;

const RATE: f64 = 16_000.0;

/// The same signal as the Python script, with the same integer arithmetic.
fn signal(n: usize) -> Vec<f32> {
    let mut s: u64 = 12345;
    (0..n)
        .map(|i| {
            s = (s * 1_103_515_245 + 12345) % (1 << 31);
            let noise = s as f64 / (1u64 << 31) as f64 * 2.0 - 1.0;
            let t = i as f64 / RATE;
            let tau = 2.0 * std::f64::consts::PI;
            let mut x = 0.3 * (tau * 220.0 * t).sin() + 0.2 * (tau * 1375.5 * t + 0.5).sin();
            x += 0.15 * (tau * (300.0 + 1500.0 * t) * t).sin() + 0.1 * noise;
            // Python's round() rounds half to even.
            let q = (x * 32767.0).round_ties_even().clamp(-32768.0, 32767.0);
            (q / 32768.0) as f32
        })
        .collect()
}

#[test]
fn frames_match_the_reference() {
    let golden: Value =
        serde_json::from_str(include_str!("golden/speaker_fbank.json")).expect("golden/speaker_fbank.json");
    let n = golden["samples"].as_u64().unwrap() as usize;
    let mut frames = Fbank::new().compute(&signal(n));
    assert_eq!(frames.len() / BANDS, golden["frames"].as_u64().unwrap() as usize);
    let rows: Vec<usize> = golden["rows"].as_array().unwrap().iter().map(|r| r.as_u64().unwrap() as usize).collect();
    let check = |frames: &[f32], key: &str| {
        let mut worst = 0.0f32;
        for (k, &r) in rows.iter().enumerate() {
            for b in 0..BANDS {
                let want = golden[key][k][b].as_f64().unwrap() as f32;
                worst = worst.max((frames[r * BANDS + b] - want).abs());
            }
        }
        assert!(worst < 2e-3, "{key}: largest difference {worst}");
    };
    check(&frames, "raw");
    subtract_mean(&mut frames);
    check(&frames, "normalized");
}
