//! Export with each video encoder forced (change fix-render-and-edit-correctness, task 3.3).
//!
//! Every H.264, HEVC and AV1 encoder this FFmpeg build contains is forced in turn on a short text-only timeline. An
//! encoder that opens must write a file of its codec with no fallback warning. A vendor encoder without its graphics
//! card or driver must be refused with its name in the message, and must leave no file behind. With every GPU vendor
//! encoder left out (the "hardware encoders disabled" case), H.264 still comes from an H.264 encoder (Media Foundation
//! on Windows, VideoToolbox on macOS), not from the MPEG-4 Part 2 fallback.
//!
//! `OVE_EXPECT_ENCODERS` (comma-separated, for example `h264_nvenc,hevc_nvenc,av1_nvenc` on a computer with an
//! NVIDIA card) lists encoders that must open on this computer: the test then fails instead of reporting them as
//! unavailable.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::sync::atomic::AtomicBool;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_render::export::{
    Container, ExportError, ExportSettings, Fps, Inventory, Size, VideoCodec, VideoSettings, encoder_warning, export,
    is_hardware_encoder,
};
use serde_json::json;

fn title_doc() -> Document {
    let ops = vec![
        Op::AddTrack { track: json!({"id": "text", "name": "Text", "order": 0, "type": "video"}) },
        Op::AddItem {
            item: json!({"id": "t", "trackId": "text", "type": "text", "startTime": 0, "endTime": 1, "textContent": "HI"}),
        },
    ];
    apply_batch(&Document::new("p", "Encoders", 1), &ops).unwrap().doc
}

/// The encoders `OVE_EXPECT_ENCODERS` says must open here.
fn expected() -> Vec<String> {
    std::env::var("OVE_EXPECT_ENCODERS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn settings(codec: VideoCodec, encoder: Option<&str>) -> ExportSettings {
    ExportSettings {
        container: Container::Mp4,
        video: Some(VideoSettings { codec, ..VideoSettings::default() }),
        audio: None,
        size: Size::Height(360),
        fps: Fps::Rate(24),
        encoder: encoder.map(str::to_string),
        ..ExportSettings::default()
    }
}

/// The FFmpeg codec name a file of `codec` probes as.
fn probe_name(codec: VideoCodec) -> &'static str {
    match codec {
        VideoCodec::H264 => "h264",
        VideoCodec::Hevc => "hevc",
        VideoCodec::Av1 => "av1",
        _ => unreachable!("only the hardware-capable codecs are forced here"),
    }
}

fn codec_of(name: &str) -> Option<VideoCodec> {
    match name.split('_').next() {
        Some("h264") | Some("libopenh264") | Some("libx264") => Some(VideoCodec::H264),
        Some("hevc") => Some(VideoCodec::Hevc),
        Some("av1") => Some(VideoCodec::Av1),
        _ => None,
    }
}

#[test]
fn each_encoder_forced_writes_its_codec_or_is_refused_by_name() {
    let inv = Inventory::current();
    let encoders: Vec<&String> = inv
        .encoders
        .iter()
        .filter(|n| codec_of(n).is_some() && (is_hardware_encoder(n) || n.as_str() == "libopenh264"))
        .collect();
    eprintln!("forced encoders in this build: {encoders:?}");
    let doc = title_doc();
    let d = tempfile::tempdir().unwrap();
    let mut opened = Vec::new();
    let mut refused = Vec::new();
    for name in encoders {
        let codec = codec_of(name).unwrap();
        let out = d.path().join(format!("{name}.mp4"));
        match export(&doc, None, &out, &settings(codec, Some(name)), &AtomicBool::new(false), |_| {}) {
            Ok(r) => {
                assert_eq!(r.video_encoder.as_deref(), Some(name.as_str()));
                assert!(r.encoder_fallbacks.is_empty(), "{name}: {:?}", r.encoder_fallbacks);
                assert_eq!(r.encoder_warning, None, "{name} is not a fallback encoder");
                let info = ove_media::probe(&out).unwrap();
                let v = info.video.expect("a video stream");
                assert_eq!(v.codec, probe_name(codec), "{name} wrote {}", v.codec);
                assert_eq!((v.width, v.height), (640, 360), "{name}");
                assert!(v.frame_count.unwrap_or(24) >= 23, "{name}: {:?} frames", v.frame_count);
                eprintln!("RESULT {name}: {} {}x{} in {:.2} s", v.codec, v.width, v.height, r.seconds_taken);
                opened.push(name.clone());
            }
            Err(e) => {
                assert!(matches!(e, ExportError::Refused(_)), "{name}: {e}");
                assert!(e.to_string().contains(name.as_str()), "the refusal names {name}: {e}");
                assert!(!out.exists(), "{name}: no file after a refusal");
                eprintln!("UNAVAILABLE {name}: {e}");
                refused.push(name.clone());
            }
        }
    }
    let missing: Vec<_> = expected().into_iter().filter(|e| !opened.contains(e)).collect();
    assert!(missing.is_empty(), "OVE_EXPECT_ENCODERS lists encoders that did not open here: {missing:?}");
    eprintln!("opened: {opened:?}; refused (no device or driver for them): {refused:?}");
}

/// B9h: nothing in this test binary runs the hardware probe, so an H.264 export here is one made before the probe has
/// finished. It must not open a graphics vendor's encoder (on a computer without the card, opening one stopped for
/// minutes on CI): the operating system's encoder comes first, and the result names the encoder that wrote the file.
#[test]
fn an_h264_export_before_the_probe_opens_no_vendor_encoder() {
    assert!(ove_render::export::encoders::finished_probe().is_none(), "this binary must not run the probe");
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("auto.mp4");
    let r =
        export(&title_doc(), None, &out, &settings(VideoCodec::H264, None), &AtomicBool::new(false), |_| {}).unwrap();
    let used = r.video_encoder.clone().expect("a video encoder");
    let vendor = ove_render::export::encoders::is_vendor_encoder;
    assert!(!vendor(&used), "{used}");
    assert!(
        !r.encoder_fallbacks.iter().any(|f| vendor(f.split(':').next().unwrap_or(""))),
        "{:?}",
        r.encoder_fallbacks
    );
    if cfg!(windows) {
        assert_eq!(used, "h264_mf", "Media Foundation comes first before the probe: {:?}", r.encoder_fallbacks);
    }
    assert_eq!(ove_media::probe(&out).unwrap().video.unwrap().codec, "h264");
    eprintln!("RESULT before the probe: {used} (skipped: {:?}) in {:.2} s", r.encoder_fallbacks, r.seconds_taken);
}

#[test]
fn h264_without_gpu_vendor_encoders_is_still_h264() {
    // The operating system's encoder stands in for the GPU vendors' ones: Media Foundation's H.264 encoder without
    // `hw_encoding` is Microsoft's software encoder; VideoToolbox on macOS.
    let os_encoder = if cfg!(windows) {
        "h264_mf"
    } else if cfg!(target_os = "macos") {
        "h264_videotoolbox"
    } else {
        eprintln!("skipped: no operating-system H.264 encoder on this system");
        return;
    };
    assert!(Inventory::current().has_encoder(os_encoder), "{os_encoder} is in the shipped build");
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("software.mp4");
    let r = export(
        &title_doc(),
        None,
        &out,
        &settings(VideoCodec::H264, Some(os_encoder)),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(r.video_encoder.as_deref(), Some(os_encoder));
    assert_eq!(r.encoder_warning, None);
    assert_eq!(encoder_warning(os_encoder), None);
    let v = ove_media::probe(&out).unwrap().video.unwrap();
    assert_eq!(v.codec, "h264");
    eprintln!(
        "RESULT {os_encoder} (GPU vendor encoders left out): {} {}x{}, {:.2} s",
        v.codec, v.width, v.height, r.seconds_taken
    );
}
