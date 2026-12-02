//! FCPXML per target and version (improve-interchange-and-packaging tasks 2.1 and 2.4): golden files, the version
//! refusal, one-sided use of a file, and round trips within the stated tolerances.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use std::path::PathBuf;

use common::{assert_within, rich};
use ove_interchange::{Clip, ClipKind, ExportOptions, Format, Rate, Timeline, export_with, read};

fn golden(name: &str, text: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("{} is missing; run with UPDATE_GOLDEN=1", path.display()))
        .replace("\r\n", "\n");
    assert_eq!(text, want, "{name} changed (UPDATE_GOLDEN=1 rewrites it)");
}

fn opts(target: &str, version: &str) -> ExportOptions {
    ExportOptions::new(Format::Fcpxml, Rate::FPS30).with_target(Some(target), Some(version)).unwrap()
}

fn clip<'a>(t: &'a Timeline, name: &str) -> &'a Clip {
    t.video.iter().chain(&t.audio).flat_map(|tr| &tr.clips).find(|c| c.name == name).unwrap_or_else(|| panic!("{name}"))
}

#[test]
fn golden_files_per_target_and_version() {
    let d = rich();
    for (target, version) in [("resolve", "1.10"), ("resolve", "1.12"), ("fcp", "1.10"), ("fcp", "1.14")] {
        let text = export_with(&d, None, &opts(target, version)).text;
        assert!(text.contains(&format!("<fcpxml version=\"{version}\">")), "{target} {version}");
        assert!(text.contains(&format!("<!-- ove-target: {target};")), "{target}");
        roxmltree::Document::parse_with_options(&text, ove_interchange::model::xml_options()).unwrap();
        golden(&format!("fcpxml-{target}-{version}.fcpxml"), &text);
    }
}

#[test]
fn a_version_the_target_does_not_open_is_refused() {
    let e = ExportOptions::new(Format::Fcpxml, Rate::FPS30).with_target(Some("resolve"), Some("1.14")).unwrap_err();
    assert_eq!(e.to_string(), "DaVinci Resolve does not open FCPXML 1.14; use 1.10, 1.11, 1.12");
    assert!(ExportOptions::new(Format::Fcpxml, Rate::FPS30).with_target(Some("fcp"), Some("1.14")).is_ok());
    assert!(ExportOptions::new(Format::Fcpxml, Rate::FPS30).with_target(None, Some("1.9")).is_err());
    assert!(ExportOptions::new(Format::Fcpxml, Rate::FPS30).with_target(Some("avid"), None).is_err());
    // Targets belong to FCPXML only.
    let e = ExportOptions::new(Format::Xml, Rate::FPS30).with_target(Some("resolve"), None).unwrap_err();
    assert!(e.to_string().contains("FCPXML only"), "{e}");
    // The default is Resolve at 1.10.
    let d = ExportOptions::new(Format::Fcpxml, Rate::FPS30);
    assert_eq!((d.fcpxml.target.id(), d.fcpxml.version.label()), ("resolve", "1.10".to_string()));
}

#[test]
fn the_sound_of_a_video_file_alone_plays_without_its_picture() {
    let d = rich();
    let resolve = export_with(&d, None, &opts("resolve", "1.10")).text;
    // Resolve: a clip holding only the audio component of the file.
    let room = resolve.split("name=\"Room tone\"").nth(1).unwrap().split("</clip>").next().unwrap();
    assert!(room.contains("<audio ref=\"a1\""), "{room}");
    assert!(!room.contains("<video"), "{room}");
    let fcp = export_with(&d, None, &opts("fcp", "1.10")).text;
    assert!(fcp.contains("name=\"Room tone\""), "{fcp}");
    let tag = fcp.split("<asset-clip").find(|s| s.contains("name=\"Room tone\"")).unwrap();
    assert!(tag.contains("srcEnable=\"audio\""), "{tag}");
    for text in [&resolve, &fcp] {
        let t = read(text, Format::Fcpxml, Rate::FPS30).unwrap();
        let c = clip(&t, "Room tone");
        assert_eq!((c.kind, c.has_video, c.source_in), (ClipKind::Audio, false, 420));
        assert!(t.audio.iter().any(|a| a.clips.iter().any(|c| c.name == "Room tone")));
    }
}

#[test]
fn round_trips_within_tolerance_for_each_target() {
    let d = rich();
    let (orig, _) = ove_interchange::model::build_with(&d, None, Rate::FPS30, false);
    for (target, version) in [("resolve", "1.10"), ("fcp", "1.13")] {
        let text = export_with(&d, None, &opts(target, version)).text;
        let back = read(&text, Format::Fcpxml, Rate::FPS30).unwrap();
        for name in ["Hero", "Spare", "Fast", "Room tone", "Score", "Title"] {
            let (a, b) = (clip(&orig, name), clip(&back, name));
            assert_within(a, b, target);
            assert_eq!((a.start, a.end, a.source_in), (b.start, b.end, b.source_in), "{target} {name}");
            assert!((a.speed - b.speed).abs() < 1e-3, "{target} {name} speed {}", b.speed);
        }
        // Source timecode: the same instant.
        let tc = clip(&back, "Hero").source_tc.unwrap();
        assert!((tc.seconds() - 86_400.0).abs() < 1e-6, "{target}: {tc:?}");
    }
}

#[test]
fn a_vertical_frame_converts_scale_through_the_conform_fit() {
    let ops: Vec<ove_core::ops::Op> =
        serde_json::from_value(serde_json::json!([{"op": "setAspectRatio", "aspectRatio": "9:16"}])).unwrap();
    let d = ove_core::ops::apply_batch(&rich(), &ops).unwrap().doc;
    let text = export_with(&d, None, &opts("fcp", "1.11")).text;
    // 16:9 footage filling a 608×1080 frame's height is 3.158× its fit; 1.2 over the fill is 3.79 over the fit.
    assert!(text.contains("scale=\"-3.7895 3.7895\""), "{text}");
    // The footage has its own format, so the reader knows its fit.
    assert!(text.contains("<format id=\"r2\" name=\"FFVideoFormatRateUndefined\" width=\"3840\" height=\"2160\"/>"));
    let back = read(&text, Format::Fcpxml, Rate::FPS30).unwrap();
    let (orig, _) = ove_interchange::model::build_with(&d, None, Rate::FPS30, false);
    assert_within(clip(&orig, "Hero"), clip(&back, "Hero"), "vertical");
}
