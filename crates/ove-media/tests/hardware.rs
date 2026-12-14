//! Task 2.4 on real hardware: the hardware decoder (D3D11VA on Windows, VideoToolbox on macOS) gives the same frames
//! as software decode, seeks frame-exactly, and a mid-stream hardware failure resumes in software at the same frame.
//!
//! Files the machine cannot decode in hardware are checked to come out unchanged in software through `open_video`'s
//! fallback, and listed. On a machine without hardware decode (Linux, CI runners without a GPU) that covers every
//! file. `OVE_REQUIRE_HW=1` makes the suite fail when no file used the hardware path, for runs on the reference
//! machines.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use common::{Rng, VIDEO_FILES, frame_md5, media};
use ove_media::{
    DecodePath, DecoderOptions, FfmpegVideoDecoder, HwAccel, OutputFormat, PixelFormat, VideoDecoder, VideoFrame,
};

fn opts(hwaccel: HwAccel) -> DecoderOptions {
    DecoderOptions { hwaccel, output: OutputFormat::Display, inject_hw_failure_after: None }
}

fn decode_all(d: &mut dyn VideoDecoder) -> Vec<VideoFrame> {
    let mut out = Vec::new();
    while let Some(f) = d.next_frame().unwrap() {
        out.push(f);
    }
    out
}

/// Software reference for a file: every frame in the display format.
fn software_frames(name: &str) -> Vec<VideoFrame> {
    let mut d = FfmpegVideoDecoder::open(&media(name), opts(HwAccel::Off)).unwrap();
    decode_all(&mut d)
}

/// Software reference for a file: (pts, md5) of every frame in the display format.
fn software(name: &str) -> Vec<(i64, String)> {
    software_frames(name).iter().map(|f| (f.pts_us, frame_md5(f))).collect()
}

/// Whether the codec's standard defines the decoded picture exactly. H.264, HEVC, AV1 and VP9 do, so a hardware
/// decoder must give the software decoder's pixels bit for bit. ProRes and DNxHR leave the inverse transform's
/// rounding to the decoder: in this test's display frames (P010), VideoToolbox on an M4 with macOS 26 differs from
/// FFmpeg's ProRes decoder by at most 4 ten-bit steps, mean 0.013–0.016 (prores_proxy, _lt, _hq; 2026-12-13), so
/// those are compared within [`TOLERANCE`]. ProRes 4444 is not on the hardware path at all (`software_only` in
/// video.rs).
fn bit_exact(name: &str) -> bool {
    !(name.starts_with("prores") || name.starts_with("dnxhr"))
}

/// The largest difference allowed for codecs that are not bit-exact, in 10-bit steps (one step of an 8-bit picture
/// is 4), and the largest mean difference per sample.
const TOLERANCE: (u32, f64) = (8, 0.05);

/// (largest, mean) difference per sample between two frames of the same layout, in 10-bit steps.
fn difference(a: &VideoFrame, b: &VideoFrame) -> (u32, f64) {
    assert_eq!((a.width, a.height, &a.format), (b.width, b.height, &b.format), "same layout");
    let (mut max, mut sum, mut n) = (0u32, 0u64, 0u64);
    for (pa, pb) in a.planes.iter().zip(&b.planes) {
        assert_eq!(pa.data.len(), pb.data.len(), "same plane size");
        let mut add = |x: u32, y: u32| {
            let d = x.abs_diff(y);
            max = max.max(d);
            sum += u64::from(d);
            n += 1;
        };
        match a.format {
            // 10 bits in the high bits of little-endian 16-bit words.
            PixelFormat::P010 => {
                for (x, y) in pa.data.chunks_exact(2).zip(pb.data.chunks_exact(2)) {
                    add(
                        u32::from(u16::from_le_bytes([x[0], x[1]]) >> 6),
                        u32::from(u16::from_le_bytes([y[0], y[1]]) >> 6),
                    );
                }
            }
            _ => pa.data.iter().zip(&pb.data).for_each(|(x, y)| add(u32::from(*x) * 4, u32::from(*y) * 4)),
        }
    }
    (max, sum as f64 / n.max(1) as f64)
}

/// The largest (max, mean) difference seen per file that is compared within the tolerance, printed at the end.
fn relock_worst() -> std::sync::MutexGuard<'static, std::collections::BTreeMap<String, (u32, f64)>> {
    static W: std::sync::Mutex<std::collections::BTreeMap<String, (u32, f64)>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    W.lock().unwrap_or_else(|p| p.into_inner())
}

/// Asserts that `got` shows `want`: the same pixels for bit-exact codecs, within [`TOLERANCE`] for the others.
fn assert_same_picture(name: &str, what: &str, got: &VideoFrame, want: &VideoFrame) {
    assert_eq!(got.pts_us, want.pts_us, "{name}: {what} pts");
    if bit_exact(name) {
        if frame_md5(got) != frame_md5(want) {
            // Say how they differ (a range or matrix mistake differs everywhere, decoder rounding by a step or two).
            let (max, mean) = if got.format == want.format && got.planes.len() == want.planes.len() {
                difference(got, want)
            } else {
                (u32::MAX, f64::NAN)
            };
            panic!(
                "{name}: {what} pixels differ: largest {max} ten-bit steps, mean {mean:.4}; hardware {:?} {:?}, \
                 software {:?} {:?}",
                got.format, got.color, want.format, want.color
            );
        }
    } else {
        let (max, mean) = difference(got, want);
        let mut worst = relock_worst();
        let e = worst.entry(name.to_string()).or_insert((0, 0.0));
        *e = (e.0.max(max), e.1.max(mean));
        drop(worst);
        assert!(
            max <= TOLERANCE.0 && mean <= TOLERANCE.1,
            "{name}: {what} pixels differ by up to {max}, mean {mean:.4}"
        );
    }
}

/// Opens `name` on the hardware path, or `None` when this machine decodes it in software. The device opens for any
/// codec it knows; whether it takes this stream (profile, chroma format, bit depth) shows on the first frame.
fn hardware(name: &str, inject: Option<u64>) -> Option<FfmpegVideoDecoder> {
    let o = DecoderOptions { inject_hw_failure_after: inject, ..opts(HwAccel::Auto) };
    let mut probe = FfmpegVideoDecoder::open(&media(name), o.clone()).ok()?;
    let first = probe.next_frame().ok()??;
    if !matches!(first.decode_path, DecodePath::Hardware(_)) {
        return None;
    }
    FfmpegVideoDecoder::open(&media(name), o).ok()
}

#[test]
fn hardware_frames_seeks_and_fallback_match_software() {
    if !common::ready() {
        return;
    }
    let (mut used, mut skipped) = (Vec::new(), Vec::new());
    for name in VIDEO_FILES {
        let Some(mut d) = hardware(name, None) else {
            // Declined by the device (or no hardware decoder for it): `open_video` ends up in software with the same
            // frames, whether the device refused at open, on the first frame, or on the first packet.
            let mut d = ove_media::open_video(&media(name), opts(HwAccel::Auto)).unwrap();
            let frames = decode_all(&mut d);
            let got: Vec<(i64, String)> = frames.iter().map(|f| (f.pts_us, frame_md5(f))).collect();
            assert_eq!(got, software(name), "{name}: frames after the hardware path declined it");
            assert!(frames.iter().all(|f| f.decode_path == DecodePath::Software), "{name}: decoded in software");
            skipped.push(*name);
            continue;
        };
        let api = d.decode_path().to_string();
        let reference = software_frames(name);

        // Linear decode: same frames, same order, same pixels.
        let frames = decode_all(&mut d);
        assert_eq!(frames.len(), reference.len(), "{name} ({api}): frame count");
        for (i, (f, want)) in frames.iter().zip(&reference).enumerate() {
            assert_same_picture(name, &format!("({api}) frame {i}"), f, want);
        }

        // Random seeks land on the right frame with the right pixels.
        let mut d = hardware(name, None).unwrap();
        let mut rng = Rng(0xD3D1_1FA0 ^ name.len() as u64);
        for _ in 0..20 {
            let k = rng.below(reference.len() as u64) as usize;
            d.seek(reference[k].pts_us).unwrap();
            let f = d.next_frame().unwrap().unwrap();
            assert_same_picture(name, &format!("({api}) seek to frame {k}"), &f, &reference[k]);
        }

        // Mid-stream hardware failure: open_video's fallback continues in software at the same frame.
        let k = (reference.len() / 3) as u64;
        let o = DecoderOptions { inject_hw_failure_after: Some(k), ..opts(HwAccel::Auto) };
        let mut d = ove_media::open_video(&media(name), o).unwrap();
        let frames = decode_all(&mut d);
        assert_eq!(frames.len(), reference.len(), "{name} ({api}): frame count across the fallback at frame {k}");
        for (i, (f, want)) in frames.iter().zip(&reference).enumerate() {
            let what = format!("({api}) frame {i} across the fallback at frame {k}");
            if f.decode_path == DecodePath::Software {
                // After the fallback the frames come from the same software decoder as the reference: exactly equal.
                assert_eq!((f.pts_us, frame_md5(f)), (want.pts_us, frame_md5(want)), "{name}: {what}");
            } else {
                assert_same_picture(name, &what, f, want);
            }
        }
        assert_eq!(d.fallback_count(), 1, "{name} ({api}): one fallback");
        assert!(matches!(frames[0].decode_path, DecodePath::Hardware(_)), "{name}: starts on hardware");
        assert_eq!(frames.last().unwrap().decode_path, DecodePath::Software, "{name}: ends in software");

        used.push(format!("{name} ({api}, {} frames)", reference.len()));
    }
    eprintln!("hardware path: {used:?}\nsoftware only on this machine: {skipped:?}");
    eprintln!("RESULT largest difference from software (10-bit steps: max, mean): {:?}", *relock_worst());
    if std::env::var("OVE_REQUIRE_HW").is_ok_and(|v| v == "1") {
        assert!(!used.is_empty(), "OVE_REQUIRE_HW=1 but no file decoded on the hardware path");
    }
}
