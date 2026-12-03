//! The GPU backend's frame pipeline: passes are submitted once per frame, readbacks may be waited for later (on
//! another thread), and a texture still used by unsubmitted passes is never overwritten by an upload. Every result is
//! compared with the CPU backend. Needs a GPU adapter (software with `OVE_GPU_SOFTWARE=1`); skipped otherwise.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::sync::Arc;

use ove_gpu::compositor::GpuBackend;
use ove_gpu::{GpuContext, GpuOptions};
use ove_render::backend::{Backend, CpuBackend};
use ove_render::canvas::{DrawParams, Place, Rgba};
use ove_render::parity::{TOLERANCE, compare};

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

fn solid(w: u32, h: u32, c: [u8; 4]) -> Arc<Rgba> {
    Arc::new(Rgba::filled(w, h, c))
}

/// Draws two images, each uploaded right after the one before was released (so the second may reuse the first's
/// texture while the first draw is not submitted yet), and blurs; returns the frame read back later.
fn frame(b: &mut dyn Backend, n: u8) -> Box<dyn ove_render::backend::PendingRead> {
    let canvas = b.create(64, 36, [0, 0, 0, 255]);
    let p = DrawParams { opacity: 1.0, ..Default::default() };
    let first = b.upload(&solid(32, 18, [200, n, 10, 255]));
    b.draw(canvas, first, Place { cx: 16.0, cy: 9.0, sx: 1.0, sy: 1.0, rotation: 0.0 }, &p);
    b.release(first);
    let second = b.upload(&solid(32, 18, [10, 90, n, 255]));
    b.draw(canvas, second, Place { cx: 48.0, cy: 27.0, sx: 1.0, sy: 1.0, rotation: 5.0 }, &p);
    b.release(second);
    b.blur(canvas, 1.5);
    let out = b.read_later(canvas);
    b.release(canvas);
    out
}

#[test]
fn batched_frames_read_back_later_match_the_cpu() {
    let Some(mut g) = gpu() else { return };
    let mut c = CpuBackend::new();
    // Several frames in flight, waited for on another thread, in order.
    let pending: Vec<_> = (0..5u8).map(|n| frame(&mut g, n * 40)).collect();
    let got =
        std::thread::spawn(move || pending.into_iter().map(|p| p.into_rgba()).collect::<Vec<_>>()).join().unwrap();
    for (n, gpu_frame) in got.iter().enumerate() {
        let cpu_frame = frame(&mut c, n as u8 * 40).into_rgba();
        let d = compare(&cpu_frame, gpu_frame);
        assert!(d.within(&TOLERANCE), "frame {n}: {d:?}");
    }
    // The waited-for readback gives the same pixels as the immediate one.
    let canvas = g.create(17, 9, [3, 4, 5, 255]);
    let later = g.read_later(canvas).into_rgba();
    let now = g.read(canvas);
    assert_eq!(later.data, now.data);
    assert_eq!(&now.data[..4], &[3, 4, 5, 255]);
    g.release(canvas);
    assert_eq!(g.held(), 0, "every image was released");
}

#[test]
fn frames_read_back_as_nv12_follow_bt709_limited_range() {
    let Some(mut g) = gpu() else { return };
    let (w, h) = (64u32, 36u32);
    let img = Arc::new(ove_render::parity::mosaic(w, h));
    let t = g.upload(&img);
    let pending = g.read_later_nv12(t).expect("a 64x36 picture converts");
    assert_eq!(pending.layout(), ove_render::backend::ReadLayout::Nv12);
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [f64::from(img.data[i]) / 255.0, f64::from(img.data[i + 1]) / 255.0, f64::from(img.data[i + 2]) / 255.0]
    };
    let luma = |c: [f64; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let mut worst = 0i32;
    pending.with_pixels(&mut |data, stride| {
        for y in 0..h {
            for x in 0..w {
                let want = (16.0 + 219.0 * luma(px(x, y))).round() as i32;
                worst = worst.max((i32::from(data[y as usize * stride + x as usize]) - want).abs());
            }
        }
        for cy in 0..h / 2 {
            for cx in 0..w / 2 {
                let (x, y) = (cx * 2, cy * 2);
                let c: Vec<f64> = (0..3)
                    .map(|k| (px(x, y)[k] + px(x + 1, y)[k] + px(x, y + 1)[k] + px(x + 1, y + 1)[k]) / 4.0)
                    .collect();
                let l = luma([c[0], c[1], c[2]]);
                let cb = (128.0 + 224.0 * (c[2] - l) / 1.8556).round() as i32;
                let cr = (128.0 + 224.0 * (c[0] - l) / 1.5748).round() as i32;
                let at = (h as usize + cy as usize) * stride + cx as usize * 2;
                worst = worst.max((i32::from(data[at]) - cb).abs()).max((i32::from(data[at + 1]) - cr).abs());
            }
        }
    });
    assert!(worst <= 1, "NV12 differs from the formula by {worst} code values");
    // Sizes the pass does not take are read back as RGBA by the caller.
    let odd = g.create(62, 36, [0, 0, 0, 255]);
    assert!(g.read_later_nv12(odd).is_none());
    g.release(odd);
    g.release(t);
}
