//! Footage and inverted text fills on the GPU backend (add-viewer-interaction-and-text-fills task 4.2): the same
//! frames as the CPU reference within the parity tolerance. Both fills are native on the GPU (a footage fill is its
//! matte drawn with the normal blend; an inverted fill is white letters with the difference blend). Needs a GPU
//! adapter (software with `OVE_GPU_SOFTWARE=1`); skipped with a message otherwise.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_gpu::compositor::GpuBackend;
use ove_gpu::{GpuContext, GpuOptions};
use ove_render::Renderer;
use ove_render::parity::{TOLERANCE, compare};
use serde_json::json;

fn gpu() -> Option<GpuBackend> {
    let ctx = if std::env::var_os("OVE_GPU_SOFTWARE").is_some() {
        GpuContext::software()
    } else {
        GpuContext::new(GpuOptions { allow_software: true })
    };
    match ctx {
        Ok(c) => Some(GpuBackend::new(c)),
        Err(e) if std::env::var_os("OVE_REQUIRE_GPU").is_some() => panic!("no GPU: {e}"),
        Err(e) => {
            eprintln!("skipped: no GPU adapter ({e})");
            None
        }
    }
}

/// Red and blue boxes, and a title with `fill` on top (`rotation` degrees, to exercise the general draw path, and a
/// perspective tilt).
fn doc(fill: &str, rotation: f64, tilt: (f64, f64)) -> Document {
    let mut ops = vec![
        Op::AddTrack { track: json!({"id": "top", "name": "Top", "order": 0, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "b1", "name": "B1", "order": 1, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "b2", "name": "B2", "order": 2, "type": "video"}) },
    ];
    for (id, track, x, colour) in [("red", "b1", -480, "#e02020"), ("blue", "b2", 480, "#2040e0")] {
        ops.push(Op::AddItem {
            item: json!({"id": id, "trackId": track, "type": "text", "startTime": 0, "endTime": 2,
                "textContent": ".", "fontSize": 40, "color": colour, "backgroundColor": colour,
                "backgroundPadding": 320, "transform": {"x": x}}),
        });
    }
    ops.push(Op::AddItem {
        item: json!({"id": "t", "trackId": "top", "type": "text", "startTime": 0, "endTime": 2, "textContent": "FILL",
            "fontSize": 360, "fontWeight": 900, "textFill": fill, "footageMatteColor": "#204060",
            "transform": {"rotation": rotation, "rotationX": tilt.0, "rotationY": tilt.1}}),
    });
    apply_batch(&Document::new("p", "Fills", 1), &ops).unwrap().doc
}

#[test]
fn text_fills_match_the_cpu_reference() {
    let Some(backend) = gpu() else { return };
    let mut gpu = Renderer::with_backend(None, 360, Box::new(backend));
    let mut cpu = Renderer::new(None, 360);
    let cases = [
        ("footage", 0.0, (0.0, 0.0)),
        ("footage", 12.0, (0.0, 0.0)),
        ("inverted", 0.0, (0.0, 0.0)),
        ("inverted", -20.0, (0.0, 0.0)),
        // Tilt: the GPU backend draws the perspective quad with the CPU draw (read back, draw, upload).
        ("color", 0.0, (30.0, -45.0)),
        ("footage", 10.0, (-40.0, 25.0)),
    ];
    for (fill, rotation, tilt) in cases {
        let d = doc(fill, rotation, tilt);
        let (a, b) = (cpu.render(&d, 500_000), gpu.render(&d, 500_000));
        let m = compare(&a, &b);
        eprintln!("{fill} rotated {rotation} tilted {tilt:?}: {m:?}");
        assert!(m.within(&TOLERANCE), "{fill} rotated {rotation} tilted {tilt:?}: {m:?}");
    }
    assert_eq!((gpu.backend_name(), gpu.fallback()), ("gpu", None), "rendered on the GPU throughout");
}
