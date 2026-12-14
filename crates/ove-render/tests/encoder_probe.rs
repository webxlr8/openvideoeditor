//! The hardware encoder probe on this computer (change extend-export-formats-and-queue, design D2a).
//!
//! Every hardware encoder of this FFmpeg build gets a test encode. The probe must finish within its timeout, and the
//! inventory after it must keep exactly the encoders whose 8-bit test worked. `OVE_EXPECT_ENCODERS` (comma-separated,
//! for example `h264_nvenc,hevc_nvenc,av1_nvenc` on a computer with an NVIDIA card) lists encoders that must pass; on a
//! computer without a GPU, leave it unset: the vendor encoders then fail and their presets are not offered.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_render::export::encoders::{PROBE_TIMEOUT, ProbeOutcome, hardware_probe};
use ove_render::export::{Inventory, preset, preset_unavailable};
use std::time::Duration;

fn expected() -> Vec<String> {
    std::env::var("OVE_EXPECT_ENCODERS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[test]
fn the_probe_keeps_the_hardware_encoders_that_work_here() {
    let probe = hardware_probe();
    eprintln!("hardware probe: {} cases in {:?}", probe.results.len(), probe.took);
    for r in &probe.results {
        let bits = if r.case.ten_bit { 10 } else { 8 };
        eprintln!("  {:12} {bits}-bit {:>5} ms: {:?}", r.case.encoder, r.took.as_millis(), r.outcome);
    }
    // Each test encode gets at most the timeout (plus the time to notice it).
    for r in &probe.results {
        assert!(r.took < PROBE_TIMEOUT + Duration::from_millis(200), "{}: {:?}", r.case.encoder, r.took);
    }

    let build = Inventory::current();
    let usable = Inventory::usable();
    for r in probe.results.iter().filter(|r| !r.case.ten_bit) {
        assert!(build.has_encoder(r.case.encoder));
        assert_eq!(
            usable.has_encoder(r.case.encoder),
            r.outcome == ProbeOutcome::Works,
            "{}: {:?}",
            r.case.encoder,
            r.outcome
        );
    }
    for name in expected() {
        let outcome = probe.results.iter().find(|r| r.case.encoder == name && !r.case.ten_bit).map(|r| &r.outcome);
        assert_eq!(outcome, Some(&ProbeOutcome::Works), "{name} is expected to work on this computer");
    }
    // The software encoders are never probed and stay.
    for name in ["prores_ks", "dnxhd", "aac"] {
        assert_eq!(usable.has_encoder(name), build.has_encoder(name), "{name}");
    }

    // The presets follow the probe: HEVC 10-bit and AV1 are offered only when one of their encoders passed.
    let works = |r: &&ove_render::export::encoders::ProbeResult| r.outcome == ProbeOutcome::Works;
    let hevc10 = probe.results.iter().filter(works).any(|r| r.case.encoder.starts_with("hevc") && r.case.ten_bit)
        || (cfg!(windows) && usable.has_encoder("hevc_mf") && usable.takes("hevc_mf", &["p010le", "yuv420p10le"]));
    let av1 = probe.results.iter().filter(works).any(|r| r.case.encoder.starts_with("av1") && !r.case.ten_bit);
    let hevc_preset = preset_unavailable(preset("HEVC 10-bit").unwrap());
    let av1_preset = preset_unavailable(preset("AV1 (hardware)").unwrap());
    eprintln!("HEVC 10-bit preset: {hevc_preset:?}; AV1 preset: {av1_preset:?}");
    assert_eq!(hevc_preset.is_none(), hevc10, "{hevc_preset:?}");
    assert_eq!(av1_preset.is_none(), av1, "{av1_preset:?}");
    assert!(preset_unavailable(preset("ProRes 422 HQ master").unwrap()).is_none());
}

/// B9h: once the probe has finished, an H.264 export tries only the encoders that passed it (plus the software ones,
/// which are never probed), in their order; the one that wrote the file is one of them.
#[test]
fn after_the_probe_an_h264_export_tries_only_encoders_that_passed() {
    use ove_render::export::encoders::{finished_probe, is_vendor_encoder};
    use ove_render::export::{
        Container, ExportSettings, Picture, SourceSpec, VideoCodec, VideoSettings, export_frames,
    };
    let probe = hardware_probe();
    assert!(finished_probe().is_some());
    let settings = ExportSettings {
        container: Container::Mp4,
        video: Some(VideoSettings { codec: VideoCodec::H264, ..VideoSettings::default() }),
        audio: None,
        ..ExportSettings::default()
    };
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("after-probe.mp4");
    let spec = SourceSpec { width: 256, height: 144, fps: 30, duration: 200_000, hdr: false };
    let r = export_frames(
        spec,
        &settings,
        &out,
        |_| Picture::Rgba8(ove_render::Rgba::filled(256, 144, [40, 90, 160, 255])),
        |_, n| vec![0.0; n * 2],
        &std::sync::atomic::AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let used = r.video_encoder.clone().unwrap();
    let passed = |n: &str| {
        probe.results.iter().any(|p| p.case.encoder == n && !p.case.ten_bit && p.outcome == ProbeOutcome::Works)
    };
    let tried: Vec<&str> =
        r.encoder_fallbacks.iter().filter_map(|f| f.split(':').next()).chain([used.as_str()]).collect();
    for name in &tried {
        assert!(!is_vendor_encoder(name) || passed(name), "{name} was tried without passing the probe: {tried:?}");
    }
    eprintln!("RESULT after the probe: {used} (tried {tried:?})");
}
