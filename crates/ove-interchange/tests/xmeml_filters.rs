//! FCP7 XML motion, crop, opacity and audio levels (tasks 2.2 and 2.4), and the OTIO and FCP7 XML round trips within
//! the stated tolerances.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use std::path::PathBuf;

use common::{assert_within, rich};
use ove_core::ops::{Op, apply_batch};
use ove_interchange::{Clip, Format, Rate, Timeline, export, read};
use serde_json::json;

fn clip<'a>(t: &'a Timeline, name: &str) -> &'a Clip {
    t.video.iter().chain(&t.audio).flat_map(|tr| &tr.clips).find(|c| c.name == name).unwrap_or_else(|| panic!("{name}"))
}

#[test]
fn golden_fcp7_xml() {
    let text = export(&rich(), None, Format::Xml, Rate::FPS30);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/xmeml.xml");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let want = std::fs::read_to_string(&path).expect("run with UPDATE_GOLDEN=1").replace("\r\n", "\n");
    assert_eq!(text, want, "xmeml.xml changed (UPDATE_GOLDEN=1 rewrites it)");
}

#[test]
fn framing_is_written_as_premiere_reads_it() {
    // A 1080p clip scaled to 120 % and moved 200 px right.
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "v", "name": "V", "order": 0, "type": "video"}},
        {"op": "addMedia", "media": {"id": "m", "data": {"type": "video", "fileName": "a.mov", "duration": 10, "width": 1920, "height": 1080}},
         "entry": {"mediaId": "m", "nativePath": "/m/a.mov", "ownedByBundle": false}},
        {"op": "addItem", "item": {"id": "a", "trackId": "v", "type": "video", "startTime": 0, "endTime": 2, "name": "A",
            "mediaItemId": "m", "transform": {"x": 200, "scale": 1.2}, "volume": 50}}
    ]))
    .unwrap();
    let d = apply_batch(&ove_core::model::Document::new("p", "P", 1), &ops).unwrap().doc;
    let text = export(&d, None, Format::Xml, Rate::FPS30);
    assert!(text.contains("<parameterid>scale</parameterid><name>Scale</name><valuemin>0</valuemin><valuemax>1000</valuemax><value>120</value>"), "{text}");
    assert!(text.contains("<horiz>0.104167</horiz><vert>0</vert>"), "{text}");
    // −6 dB is half the amplitude, on the linked sound.
    assert!(text.contains("<parameterid>level</parameterid><name>Level</name><valuemin>0.00003</valuemin><valuemax>3.98109</valuemax><value>0.5</value>"), "{text}");
    let back = read(&text, Format::Xml, Rate::FPS30).unwrap();
    let a = clip(&back, "A");
    assert!((a.props.transform.scale - 1.2).abs() < 1e-6 && (a.props.transform.x - 200.0).abs() < 0.01);
    assert!((a.props.volume_db + 6.02).abs() < 0.01, "{}", a.props.volume_db);
    assert!(back.audio.is_empty(), "the linked sound folds back into the video clip");
}

#[test]
fn round_trips_within_tolerance_for_fcp7_xml_and_otio() {
    let d = rich();
    let (orig, _) = ove_interchange::model::build_with(&d, None, Rate::FPS30, false);
    for f in [Format::Xml, Format::Otio] {
        let back = read(&export(&d, None, f, Rate::FPS30), f, Rate::FPS30).unwrap();
        for name in ["Hero", "Spare", "Fast", "Room tone", "Score", "Title"] {
            let (mut a, b) = (clip(&orig, name).clone(), clip(&back, name));
            if f == Format::Xml {
                // FCP7 XML has no horizontal flip and no keyframe easing.
                a.props.transform.flip_x = b.props.transform.flip_x;
                for k in &mut a.props.keyframes {
                    k.easing = "linear".into();
                }
            }
            assert_within(&a, b, &format!("{f:?}"));
            assert_eq!((a.start, a.end, a.source_in), (b.start, b.end, b.source_in), "{f:?} {name}");
        }
        let tc = clip(&back, "Hero").source_tc.unwrap();
        assert!((tc.seconds() - 86_400.0).abs() < 1e-6, "{f:?}: {tc:?}");
    }
}

#[test]
fn import_turns_extended_properties_into_item_fields() {
    let d = rich();
    let fcp = ove_interchange::ExportOptions::new(Format::Fcpxml, Rate::FPS30).with_target(Some("fcp"), None).unwrap();
    for (f, text) in [
        (Format::Fcpxml, ove_interchange::export_with(&d, None, &fcp).text),
        (Format::Fcpxml, export(&d, None, Format::Fcpxml, Rate::FPS30)),
        (Format::Xml, export(&d, None, Format::Xml, Rate::FPS30)),
    ] {
        let t = read(&text, f, Rate::FPS30).unwrap();
        let blank = ove_core::model::Document::new("q", "New", 2);
        let (ops, _) = ove_interchange::to_ops(&blank, &t, 1_700_000_000_000);
        let back = apply_batch(&blank, &ops).unwrap_or_else(|e| panic!("{f:?}: {e:?}")).doc;
        let item = |name: &str| back.project.items.values().find(|i| i.name() == name).unwrap().clone();
        let near = |v: &serde_json::Value, want: f64, tol: f64| {
            assert!((v.as_f64().unwrap() - want).abs() <= tol, "{f:?}: {v} vs {want}")
        };
        let hero = item("Hero");
        let tr = &hero.fields["transform"];
        near(&tr["x"], 200.0, 0.5);
        near(&tr["y"], -40.0, 0.5);
        near(&tr["scale"], 1.2, 0.0012);
        near(&tr["rotation"], 10.0, 0.01);
        near(&hero.fields["crop"]["left"], 2.5, 0.01);
        near(&hero.fields["opacity"], 0.8, 0.001);
        near(&hero.fields["volume"], 50.0, 0.6);
        assert_eq!(hero.time_field("trimStart"), 1_500_000, "{f:?}");
        assert!(hero.fields["audioFadeIn"]["duration"].as_f64().is_some(), "{f:?}");
        let tracks = hero.fields["keyframeTracks"].as_array().unwrap();
        assert!(tracks.iter().any(|t| t["property"] == "scale"), "{f:?}: {tracks:?}");
        assert_eq!(item("Spare").fields.get("hidden"), Some(&json!(true)), "{f:?}");
        assert_eq!(item("Room tone").kind, "audio", "{f:?}");
        let media = &back.project.media[hero.media_id().unwrap()];
        let tc = ove_interchange::SourceTc::from_json(&media.data().unwrap()["sourceTimecode"]).unwrap();
        assert!((tc.seconds() - 86_400.0).abs() < 1e-6, "{f:?}: {tc:?}");
    }
}
