//! Preview and export performance budgets (add-gpu-compositor-and-scopes, Results "Preview and export performance").
//!
//! The project is the one of the app's "gpu compositor" end-to-end flow: four 1080p30 H.264 layers (a graded base; a
//! half-size layer with tilt-shift; a half-size rotated layer with VHS and an item blur; a full-frame green-screen
//! plate with the chroma key on top). Two checks:
//! - preview: the timeline renderer at 1080 lines on the GPU backend renders frames one after another as the app's
//!   timeline preview does; budget: median ≤ 16 ms and p95 ≤ 33 ms per frame;
//! - export: 10 s at 2160 lines with the "YouTube 4K" preset on each backend; budget: the GPU export at ≥ 1.5×
//!   realtime (≤ 6.7 s), the CPU export within its recorded time, and SSIM ≥ 0.99 between the two files.
//!
//! Each run prints the stage breakdown (decode, scale, upload, composite, readback, colour conversion, encode). The
//! budgets hold on a hardware GPU; on a software adapter (`OVE_GPU_SOFTWARE=1`) the numbers are printed only.
//! Needs a full ffmpeg CLI for the clips and SSIM (`OVE_FIXTURE_FFMPEG`). Run on purpose (the nightly does):
//! `cargo test --release -p ove-gpu --test perf_budget -- --ignored --nocapture --test-threads 1`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_gpu::compositor::GpuBackend;
use ove_gpu::{GpuContext, GpuOptions};
use ove_media::stages::{self, Stage, quantile};
use ove_render::Renderer;
use ove_render::export::{ExportSettings, export_with_backend};
use serde_json::json;

// The shipped binaries use mimalloc (see apps/desktop/src-tauri/src/main.rs); measure with the same allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Seconds of each clip.
const CLIP_S: u32 = 14;
/// Frames rendered for the preview measurement (after a warm-up of [`WARMUP`]).
const PREVIEW_FRAMES: usize = 300;
const WARMUP: usize = 15;

/// Preview budget per 1080p frame on the GPU backend.
const PREVIEW_MEDIAN_MS: f64 = 16.0;
const PREVIEW_P95_MS: f64 = 33.0;
/// A 10 s export at ≥ 1.5× realtime.
const GPU_EXPORT_S: f64 = 6.7;
/// The CPU export may not get slower than it was before the pipeline work: 169-179 s on the RTX 4070 PC (a 16-core
/// CPU). Another machine sets its own figure with `OVE_PERF_CPU_EXPORT_S`.
const CPU_EXPORT_S: f64 = 180.0;

fn cpu_export_budget() -> f64 {
    std::env::var("OVE_PERF_CPU_EXPORT_S").ok().and_then(|v| v.parse().ok()).unwrap_or(CPU_EXPORT_S)
}
const MIN_SSIM: f64 = 0.99;

fn ffmpeg() -> Option<String> {
    let bin = std::env::var("OVE_FIXTURE_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    Command::new(&bin).arg("-version").output().ok().filter(|o| o.status.success()).map(|_| bin)
}

/// The clips are kept between runs in the target directory (making them takes a while).
fn clips_dir() -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("perf-budget-clips");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn clip(dir: &Path, name: &str, graph: &str) -> PathBuf {
    let out = dir.join(name);
    if out.exists() {
        return out;
    }
    let tmp = dir.join(format!("part-{name}"));
    let st = Command::new(ffmpeg().unwrap())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", graph, "-t", &CLIP_S.to_string()])
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p"])
        .arg(&tmp)
        .status()
        .unwrap();
    assert!(st.success(), "ffmpeg failed for {name}");
    std::fs::rename(&tmp, &out).unwrap();
    out
}

/// The four-layer project of the "gpu compositor" app flow, `len` seconds long.
fn project(len: f64) -> Document {
    let dir = clips_dir();
    let base = clip(&dir, "base.mp4", "testsrc2=s=1920x1080:r=30");
    let left = clip(&dir, "left.mp4", "mandelbrot=s=1920x1080:r=30");
    let right = clip(&dir, "right.mp4", "smptehdbars=s=1920x1080:r=30,hue=H=2*PI*t/8");
    let plate = clip(
        &dir,
        "plate.mp4",
        "color=c=0x1fb838:s=1920x1080:r=30[bg];testsrc=s=640x480:r=30[fg];[bg][fg]overlay=x='640+200*sin(t)':y=300",
    );
    let media = |id: &str, p: &Path| Op::AddMedia {
        media: json!({"id": id, "data": {"type": "video", "fileName": p.file_name().unwrap().to_string_lossy(),
                      "duration": CLIP_S, "hasAudio": false, "width": 1920, "height": 1080}}),
        entry: Some(json!({"mediaId": id, "nativePath": p.display().to_string(), "ownedByBundle": false})),
    };
    let item = |id: &str, track: &str, m: &str, extra: serde_json::Value| {
        let mut it =
            json!({"id": id, "trackId": track, "type": "video", "startTime": 0, "endTime": len, "mediaItemId": m});
        it.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        Op::AddItem { item: it }
    };
    let ops = vec![
        Op::SetAspectRatio { aspect_ratio: "16:9".into() },
        Op::AddTrack { track: json!({"id": "key", "name": "Key", "order": 0, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "l3", "name": "Layer 3", "order": 1, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "l2", "name": "Layer 2", "order": 2, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "main", "name": "Main", "order": 3, "type": "video"}) },
        media("mb", &base),
        media("ml", &left),
        media("mr", &right),
        media("mk", &plate),
        item(
            "base",
            "main",
            "mb",
            json!({"colorGrading": {"exposure": 0.2, "contrast": 0.15, "saturation": 0.3, "temperature": -0.2}}),
        ),
        item(
            "left",
            "l2",
            "ml",
            json!({"transform": {"x": -480, "y": -270, "scale": 0.5, "rotation": 0},
                   "effects": [{"id": "fx-tilt", "type": "tilt-shift", "intensity": 60}]}),
        ),
        item(
            "right",
            "l3",
            "mr",
            json!({"transform": {"x": 480, "y": 270, "scale": 0.5, "rotation": 3},
                   "effects": [{"id": "fx-vhs", "type": "vhs"}], "gaussianBlur": 4}),
        ),
        item("plate", "key", "mk", json!({"effects": [{"id": "fx-key", "type": "chroma-key"}]})),
    ];
    apply_batch(&Document::new("p", "Perf", 1), &ops).unwrap().doc
}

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

fn print_stages(title: &str, frames: usize) {
    eprintln!("  {title}: stage, calls, mean ms per call, median, p95, ms per frame");
    for (st, s) in stages::snapshot() {
        eprintln!(
            "    {:<18} {:>6} {:>8.2} {:>8.2} {:>8.2} {:>8.2}",
            st.name(),
            s.count,
            s.mean_ms(),
            s.median_ms,
            s.p95_ms,
            s.total_ms / frames.max(1) as f64
        );
    }
}

/// Renders `PREVIEW_FRAMES` frames in order as the timeline preview does; returns (median, p95) ms per frame.
fn preview(doc: &Document, mut renderer: Renderer, label: &str) -> (f64, f64) {
    let fps = 30.0;
    // As the app's timeline preview does.
    renderer.set_read_ahead(ove_render::sources::READ_AHEAD_FRAMES);
    for i in 0..WARMUP {
        renderer.render(doc, ove_core::time::frame_time(i as i64, fps));
    }
    stages::reset();
    let mut times = Vec::with_capacity(PREVIEW_FRAMES);
    let started = Instant::now();
    for i in WARMUP..WARMUP + PREVIEW_FRAMES {
        let t = Instant::now();
        let img = renderer.render(doc, ove_core::time::frame_time(i as i64, fps));
        times.push(t.elapsed().as_secs_f64() * 1e3);
        assert!(img.w > 0);
    }
    let wall = started.elapsed().as_secs_f64();
    let (median, p95) = (quantile(&mut times.clone(), 0.5), quantile(&mut times, 0.95));
    eprintln!(
        "preview {label}: {PREVIEW_FRAMES} frames in {wall:.2} s ({:.1} fps): median {median:.1} ms, p95 {p95:.1} ms",
        PREVIEW_FRAMES as f64 / wall
    );
    print_stages(label, PREVIEW_FRAMES);
    (median, p95)
}

fn ssim(a: &Path, b: &Path) -> f64 {
    let graph = "[0:v]format=yuv420p[a];[1:v]format=yuv420p[b];[a][b]ssim";
    let out = Command::new(ffmpeg().unwrap())
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(a)
        .arg("-i")
        .arg(b)
        .args(["-filter_complex", graph, "-f", "null", "-"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    let all = err.rsplit("All:").next().and_then(|s| s.split_whitespace().next()).and_then(|s| s.parse().ok());
    all.unwrap_or_else(|| panic!("no SSIM in ffmpeg's output: {}", &err[err.len().saturating_sub(600)..]))
}

/// Exports the 10 s project at 2160 lines; returns the seconds it took.
fn export(doc: &Document, backend: Option<Box<dyn ove_render::Backend>>, out: &Path, label: &str) -> f64 {
    let preset = ove_render::export::settings::preset("YouTube 4K").expect("the YouTube 4K preset");
    let settings: ExportSettings = preset.settings.clone();
    stages::reset();
    let started = Instant::now();
    let r = export_with_backend(doc, None, out, &settings, backend, &AtomicBool::new(false), |_| {}).unwrap();
    let s = started.elapsed().as_secs_f64();
    eprintln!(
        "export {label}: 10 s at 2160 lines in {s:.2} s ({:.2}x realtime); encoder {}; backend {}",
        10.0 / s,
        r.video_encoder.as_deref().unwrap_or("?"),
        r.backend.as_deref().unwrap_or("?")
    );
    print_stages(label, 300);
    s
}

fn hardware(gpu: &GpuBackend) -> bool {
    !matches!(gpu.adapter().device_type.as_str(), "Cpu" | "VirtualGpu")
        && std::env::var_os("OVE_GPU_SOFTWARE").is_none()
}

#[test]
#[ignore = "measurement with budgets: run on purpose with --ignored --nocapture (nightly)"]
fn preview_and_export_budgets() {
    if ffmpeg().is_none() {
        eprintln!("skipped: no ffmpeg CLI for the clips (set OVE_FIXTURE_FFMPEG)");
        return;
    }
    let Some(g) = gpu() else { return };
    let hw = hardware(&g);
    let adapter = g.adapter();
    eprintln!("adapter: {} ({}, {})", adapter.name, adapter.backend, adapter.device_type);
    stages::enable(true);
    let mut failures = Vec::new();

    // Export first, in a process that has rendered nothing yet (as an export worker starts): 10 s at 2160 lines on
    // each backend.
    let out = tempfile::tempdir().unwrap();
    let doc10 = project(10.0);
    let gpu_file = out.path().join("gpu-4k.mp4");
    let cpu_file = out.path().join("cpu-4k.mp4");
    let gs = export(&doc10, Some(Box::new(gpu().unwrap())), &gpu_file, "GPU 2160p");
    if gs > GPU_EXPORT_S {
        failures.push(format!("GPU export of 10 s at 2160 lines: {gs:.2} s (budget {GPU_EXPORT_S} s)"));
    }
    if std::env::var_os("OVE_PERF_SKIP_CPU_EXPORT").is_none() {
        let cs = export(&doc10, Some(Box::new(ove_render::CpuBackend::new())), &cpu_file, "CPU 2160p");
        let budget = cpu_export_budget();
        if cs > budget {
            failures.push(format!("CPU export of 10 s at 2160 lines: {cs:.2} s (budget {budget} s)"));
        }
        let same = ssim(&gpu_file, &cpu_file);
        eprintln!("SSIM GPU vs CPU export: {same:.5}");
        if same < MIN_SSIM {
            failures.push(format!("SSIM between the GPU and CPU exports {same:.5} (budget ≥ {MIN_SSIM})"));
        }
    }

    // Preview: 1080 lines on the GPU, 540 on the CPU (the app's preview heights).
    let doc = project(f64::from(CLIP_S) - 1.0);
    let (median, p95) = preview(&doc, Renderer::with_backend(None, 1080, Box::new(g)), "GPU 1080p");
    if std::env::var_os("OVE_PERF_CPU_PREVIEW").is_some() {
        preview(&doc, Renderer::new(None, 540), "CPU 540p");
    }
    if median > PREVIEW_MEDIAN_MS || p95 > PREVIEW_P95_MS {
        failures.push(format!(
            "GPU preview at 1080p: median {median:.1} ms (budget {PREVIEW_MEDIAN_MS}), p95 {p95:.1} ms (budget {PREVIEW_P95_MS})"
        ));
    }
    stages::enable(false);
    if hw {
        assert!(failures.is_empty(), "budgets exceeded:\n{}", failures.join("\n"));
    } else if !failures.is_empty() {
        eprintln!("software adapter: budgets not enforced:\n{}", failures.join("\n"));
    }
}

/// Frames a player would drop from `from` on, given when each frame was ready (ms after the resume request): the
/// clock starts when the renderer is `lead` frames ahead or after `RESUME_WAIT_MS`, as the app's engine does, and a
/// frame not ready by the end of its interval is dropped.
fn simulated_drops(ready_ms: &[f64], interval_ms: f64, lead: usize, from: usize) -> usize {
    const RESUME_WAIT_MS: f64 = 1000.0;
    let start = ready_ms.get(lead - 1).copied().unwrap_or(f64::MAX).min(RESUME_WAIT_MS).max(ready_ms[0]);
    ready_ms.iter().enumerate().skip(from).filter(|(i, r)| **r > start + (*i as f64 + 1.0) * interval_ms).count()
}

/// The timeline preview of a 4K60 clip resumed after an idle park (decoders closed): frames rendered back to back
/// from the play head, as the preview's render thread does while the player's queue has room (4 frames). Budget: no
/// frame dropped from 1 s after the resume on.
#[test]
#[ignore = "measurement with budgets: run on purpose with --ignored --nocapture (nightly)"]
fn a_resumed_4k_preview_keeps_up() {
    if ffmpeg().is_none() {
        eprintln!("skipped: no ffmpeg CLI for the clips (set OVE_FIXTURE_FFMPEG)");
        return;
    }
    let Some(g) = gpu() else { return };
    let hw = hardware(&g);
    let dir = clips_dir();
    let clip4k = clip(&dir, "uhd60.mp4", "testsrc2=s=3840x2160:r=60");
    let ops = vec![
        Op::SetAspectRatio { aspect_ratio: "16:9".into() },
        Op::AddTrack { track: json!({"id": "main", "name": "Main", "order": 0, "type": "video"}) },
        Op::AddMedia {
            media: json!({"id": "m", "data": {"type": "video", "fileName": "uhd60.mp4", "duration": CLIP_S,
                          "hasAudio": false, "width": 3840, "height": 2160}}),
            entry: Some(json!({"mediaId": "m", "nativePath": clip4k.display().to_string(), "ownedByBundle": false})),
        },
        Op::AddItem {
            item: json!({"id": "a", "trackId": "main", "type": "video", "mediaItemId": "m", "startTime": 0,
                         "endTime": f64::from(CLIP_S) - 1.0}),
        },
    ];
    let doc = apply_batch(&Document::new("p", "Resume", 1), &ops).unwrap().doc;
    let mut renderer = Renderer::with_backend(None, 1080, Box::new(g));
    renderer.set_read_ahead(ove_render::sources::READ_AHEAD_FRAMES);
    let fps = 30.0;
    let interval = 1000.0 / fps;
    let mut worst = 0;
    for round in 0..3 {
        // Played a little, then parked: the decoders are closed, as after 10 s of idle in the app.
        let at = 30 * (round * 3 + 1);
        for i in 0..10 {
            renderer.render(&doc, ove_core::time::frame_time(at - 10 + i, fps));
        }
        renderer.release_media();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let started = Instant::now();
        let ready: Vec<f64> = (0..240)
            .map(|i| {
                renderer.render(&doc, ove_core::time::frame_time(at + i, fps));
                started.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        let first = ready[0];
        let drops = simulated_drops(&ready, interval, 4, 30);
        let all = simulated_drops(&ready, interval, 4, 0);
        let steady: Vec<f64> = ready.windows(2).skip(30).map(|w| w[1] - w[0]).collect();
        let (median, p95) = (quantile(&mut steady.clone(), 0.5), quantile(&mut steady.clone(), 0.95));
        eprintln!(
            "4K60 resume round {round}: first frame {first:.0} ms; 8 s rendered in {:.2} s; frame median {median:.1} ms, p95              {p95:.1} ms; simulated drops {all} (from 1 s on: {drops})",
            ready[ready.len() - 1] / 1e3
        );
        worst = worst.max(drops);
    }
    if hw {
        assert_eq!(worst, 0, "a resumed 4K preview dropped frames from 1 s on");
    }
}

#[test]
fn simulated_drops_follow_the_player() {
    // On time: none. One frame 2 intervals late at frame 40: one drop, counted from 30 on.
    let on_time: Vec<f64> = (0..60).map(|i| f64::from(i) * 30.0).collect();
    assert_eq!(simulated_drops(&on_time, 33.3, 4, 0), 0);
    let mut late = on_time.clone();
    late[40] += 300.0;
    assert_eq!(simulated_drops(&late, 33.3, 4, 30), 1);
    // A slow start (the first second) is not counted from 1 s on.
    let slow: Vec<f64> =
        (0..60).map(|i| if i < 10 { 500.0 + f64::from(i) * 30.0 } else { 700.0 + f64::from(i) * 25.0 }).collect();
    assert_eq!(simulated_drops(&slow, 33.3, 4, 30), 0);
}

#[test]
fn the_stage_names_cover_both_pipelines() {
    let names: Vec<&str> = Stage::ALL.iter().map(|s| s.name()).collect();
    for want in
        ["decode", "scale", "upload", "composite", "readback", "present", "colour conversion", "encode", "whole frame"]
    {
        assert!(names.contains(&want), "{want}");
    }
}
