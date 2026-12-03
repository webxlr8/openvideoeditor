//! Throughput of single compositor passes at 1920×1080 and 3840×2160: each operation submitted 20 times back to back,
//! then one wait (so the time is the GPU's, not the submit latency). Run with
//! `cargo test --release -p ove-gpu --test pass_costs -- --ignored --nocapture`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::sync::Arc;
use std::time::Instant;

use ove_gpu::compositor::GpuBackend;
use ove_gpu::{GpuContext, GpuOptions};
use ove_render::backend::Backend;
use ove_render::canvas::{DrawParams, Place};
use ove_render::eval::Blend;
use serde_json::{Map, json};

const N: usize = 20;

fn time(gpu: &mut GpuBackend, mut f: impl FnMut(&mut GpuBackend)) -> f64 {
    f(gpu);
    gpu.finish();
    let t = Instant::now();
    for _ in 0..N {
        f(gpu);
    }
    gpu.finish();
    t.elapsed().as_secs_f64() * 1e3 / N as f64
}

#[test]
#[ignore = "measurement: run on purpose with --ignored --nocapture"]
fn pass_costs() {
    let Ok(ctx) = GpuContext::new(GpuOptions { allow_software: true }) else {
        eprintln!("skipped: no GPU adapter");
        return;
    };
    let mut gpu = GpuBackend::new(ctx);
    eprintln!("adapter: {}", gpu.adapter());
    for (w, h) in [(1920u32, 1080u32), (3840, 2160)] {
        let frame = Arc::new(ove_render::parity::mosaic(w, h));
        let src = gpu.upload(&frame);
        let dst = gpu.create(w, h, [0, 0, 0, 255]);
        let obj = |v: serde_json::Value| v.as_object().cloned().unwrap_or_default();
        let empty = Map::new();
        let mut rows: Vec<(String, f64)> = Vec::new();
        rows.push((
            "create (fill)".into(),
            time(&mut gpu, |g| {
                let t = g.create(w, h, [0, 0, 0, 255]);
                g.release(t);
            }),
        ));
        rows.push((
            "upload".into(),
            time(&mut gpu, |g| {
                let t = g.upload(&frame);
                g.release(t);
            }),
        ));
        rows.push((
            "readback".into(),
            time(&mut gpu, |g| {
                g.read(dst);
            }),
        ));
        let place = Place { cx: w as f64 / 2.0, cy: h as f64 / 2.0, sx: 1.0, sy: 1.0, rotation: 0.0 };
        let p = DrawParams { opacity: 1.0, blend: Blend::Normal, crop: [0.0; 4], radius: 0.0 };
        rows.push(("draw full".into(), time(&mut gpu, |g| g.draw(dst, src, place, &p))));
        let half = Place { cx: w as f64 / 4.0, cy: h as f64 / 4.0, sx: 0.5, sy: 0.5, rotation: 3.0 };
        rows.push(("draw half rotated".into(), time(&mut gpu, |g| g.draw(dst, src, half, &p))));
        rows.push(("blur sigma 4".into(), time(&mut gpu, |g| g.blur(src, 4.0))));
        let grade = ove_render::eval::Grade::default();
        rows.push(("grade".into(), time(&mut gpu, |g| g.grade(src, &grade))));
        rows.push(("opaque".into(), time(&mut gpu, |g| g.opaque(src))));
        for (id, v) in [
            ("tilt-shift", json!({"intensity": 60})),
            ("vhs", json!({})),
            ("chroma-key", json!({})),
            ("posterize", json!({})),
        ] {
            let vals = obj(v);
            let vals = if vals.is_empty() { empty.clone() } else { vals };
            rows.push((
                format!("effect {id}"),
                time(&mut gpu, |g| {
                    g.effect(src, id, &vals, 1.0, 0.5);
                }),
            ));
        }
        eprintln!("{w}x{h}, mean of {N} back to back:");
        for (n, ms) in rows {
            eprintln!("  {n:<22} {ms:>7.2} ms");
        }
        gpu.release(src);
        gpu.release(dst);
    }
}
