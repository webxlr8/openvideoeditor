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
