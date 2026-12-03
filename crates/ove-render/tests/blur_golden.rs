//! Golden render of an item's `gaussianBlur`, static and keyframed (add-markers-keyframe-lanes-and-versions task
//! 3.5), through the renderer that preview and export use.
//!
//! The fixture is a white square (half the frame's height) over black. A static blur of 24 reference pixels and a
//! keyframed blur from 0 at 0 s to 48 at 2 s (rendered at 0.5 s, 1 s and 1.5 s) are drawn at 90 lines (the
//! preview's scale here) and the static one again at 180 lines (export at twice the size). The blur is a Gaussian
//! with the radius as its standard deviation, so the 10 %–90 % rise of the square's edge is 2.563 σ wide in canvas
//! pixels; each frame is checked against that and against `tests/golden/blur-160x90.pam` (all 90-line frames
//! stacked), with a tolerance of one 8-bit step. Regenerate with `OVE_UPDATE_GOLDEN=1` after checking it by eye.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod golden_util;

use golden_util::{TOLERANCE, golden_or_bless, max_diff};
use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_render::{Renderer, Rgba};
use serde_json::{Value, json};

const GOLDEN: &str = "blur-160x90.pam";
const SQUARE: &str = "export default function Square() {
  return <Fill><div style={{ position: 'absolute', left: 690, top: 270, width: 540, height: 540,
    backgroundColor: '#ffffff' }} /></Fill>;
}";

fn doc(fields: Value) -> Document {
    let mut item = json!({"id": "s", "trackId": "v", "type": "code", "startTime": 0, "endTime": 4,
        "codeComposition": {"source": SQUARE}});
    for (k, v) in fields.as_object().unwrap() {
        item[k] = v.clone();
    }
    let ops = vec![
        Op::SetAspectRatio { aspect_ratio: "16:9".into() },
        Op::AddTrack { track: json!({"id": "v", "name": "V", "order": 0, "type": "video"}) },
        Op::AddItem { item },
    ];
    apply_batch(&Document::new("p", "Blur", 1), &ops).unwrap().doc
}

fn render(d: &Document, h: u32, t_us: i64) -> Rgba {
    Renderer::new(None, h).render(d, t_us)
}

/// Width in pixels of the 10 %–90 % rise of the square's left edge on the middle row (sub-pixel, interpolated).
fn rise(img: &Rgba) -> f64 {
    let y = img.h / 2;
    let row: Vec<f64> = (0..img.w / 2).map(|x| img.px(x, y)[0] as f64 / 255.0).collect();
    let cross = |level: f64| {
        let i = row.iter().position(|v| *v >= level).unwrap();
        let (a, b) = (row[i - 1], row[i]);
        (i - 1) as f64 + (level - a) / (b - a)
    };
    cross(0.9) - cross(0.1)
}

#[test]
fn static_and_keyframed_blur_follow_the_gaussian_and_golden_frames() {
    let still = doc(json!({"gaussianBlur": 24}));
    let keyed = doc(json!({"keyframeTracks": [{"property": "gaussianBlur",
        "keyframes": [{"time": 0, "value": 0}, {"time": 2, "value": 48}]}]}));
    let mut frames = Vec::new();
    // (document, time, expected σ in canvas pixels at 90 lines: radius × 90 / 1080)
    for (d, t, sigma) in
        [(&still, 1_000_000, 2.0), (&keyed, 500_000, 1.0), (&keyed, 1_000_000, 2.0), (&keyed, 1_500_000, 3.0)]
    {
        let img = render(d, 90, t);
        let want = 2.563 * sigma;
        let got = rise(&img);
        assert!((got - want).abs() < 0.35, "σ {sigma}: edge rise {got:.2} px, expected {want:.2}");
        frames.push(img);
    }
    // At 0 s the keyframed blur is 0: a hard edge.
    assert!(rise(&render(&keyed, 90, 0)) < 1.0);
    // Export at twice the height draws the same blur at twice the width in pixels.
    let big = rise(&render(&still, 180, 1_000_000));
    assert!((big - 2.563 * 4.0).abs() < 0.5, "export: edge rise {big:.2} px");

    let (w, h) = (frames[0].w, frames[0].h);
    assert_eq!((w, h), (160, 90));
    let stacked: Vec<u8> = frames.iter().flat_map(|f| f.data.iter().copied()).collect();
    let total_h = h * frames.len() as u32;
    let (gw, gh, golden) = golden_or_bless(GOLDEN, w, total_h, &stacked);
    assert_eq!((gw, gh), (w, total_h));
    let d = max_diff(&stacked, &golden);
    assert!(d <= TOLERANCE, "blur frames changed (max channel difference {d})");
}

#[test]
fn no_blur_draws_exactly_as_before() {
    let plain = render(&doc(json!({})), 90, 1_000_000);
    let zero = render(&doc(json!({"gaussianBlur": 0})), 90, 1_000_000);
    assert_eq!(plain.data, zero.data);
}
