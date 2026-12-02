//! The fidelity report per format, target and version (task 3.1).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_interchange::{ExportOptions, Format, Rate, export_report_with, export_with};
use serde_json::json;

fn project(items: serde_json::Value) -> Document {
    let mut ops = json!([
        {"op": "addTrack", "track": {"id": "v", "name": "Main", "order": 0, "type": "video"}},
        {"op": "addTrack", "track": {"id": "a", "name": "Music", "order": 1, "type": "audio"}},
        {"op": "addMedia", "media": {"id": "m", "data": {"type": "video", "fileName": "a.mov", "duration": 30, "width": 1920, "height": 1080}},
         "entry": {"mediaId": "m", "nativePath": "/m/a.mov", "ownedByBundle": false}},
        {"op": "addMedia", "media": {"id": "s", "data": {"type": "audio", "fileName": "s.wav", "duration": 30}},
         "entry": {"mediaId": "s", "nativePath": "/m/s.wav", "ownedByBundle": false}}
    ]);
    ops.as_array_mut().unwrap().extend(items.as_array().unwrap().iter().map(|i| json!({"op": "addItem", "item": i})));
    let ops: Vec<Op> = serde_json::from_value(ops).unwrap();
    apply_batch(&Document::new("p", "P", 1), &ops).unwrap().doc
}

fn opts(format: Format, target: Option<&str>) -> ExportOptions {
    ExportOptions::new(format, Rate::FPS30).with_target(target, None).unwrap()
}

#[test]
fn report_lists_effects_with_count_and_names() {
    let d = project(json!([
        {"id": "x", "trackId": "v", "type": "video", "startTime": 0, "endTime": 2, "name": "Street", "mediaItemId": "m",
         "effects": [{"id": "b1", "type": "blur"}]},
        {"id": "y", "trackId": "v", "type": "video", "startTime": 2, "endTime": 4, "name": "Market", "mediaItemId": "m",
         "effects": [{"id": "b2", "type": "blur"}]}
    ]));
    let r = export_report_with(&d, None, &opts(Format::Xml, None));
    let effects = r.lost.iter().find(|l| l.property == "effects").unwrap();
    assert_eq!((effects.count, effects.items.clone()), (2, vec!["Street".to_string(), "Market".to_string()]));
    assert!(r.lines().contains(&"not carried: effects: 2 items (Street, Market)".to_string()), "{:?}", r.lines());
    // The report is the one returned with the written file.
    assert_eq!(export_with(&d, None, &opts(Format::Xml, None)).report, r);
    assert_eq!(r.to_json()["lost"][0], json!({"property": "effects", "count": 2, "items": ["Street", "Market"]}));
}

#[test]
fn nothing_is_lost_with_cuts_scale_and_volume_for_final_cut_pro() {
    let d = project(json!([
        {"id": "x", "trackId": "v", "type": "video", "startTime": 0, "endTime": 2, "name": "A", "mediaItemId": "m",
         "transform": {"scale": 1.3}, "volume": 70},
        {"id": "y", "trackId": "v", "type": "video", "startTime": 2, "endTime": 5, "name": "B", "mediaItemId": "m", "trimStart": 4},
        {"id": "z", "trackId": "a", "type": "audio", "startTime": 0, "endTime": 5, "name": "S", "mediaItemId": "s", "volume": 40,
         "audioFadeIn": {"duration": 1}}
    ]));
    for target in ["fcp", "resolve"] {
        let r = export_report_with(&d, None, &opts(Format::Fcpxml, Some(target)));
        assert!(r.is_empty(), "{target}: {r:?}");
        assert_eq!(r.lines(), vec!["nothing will be lost"]);
    }
    // An EDL keeps the cuts but not the scale or the levels.
    let edl = export_report_with(&d, None, &opts(Format::Edl, None));
    assert!(edl.lost.iter().any(|l| l.property == "volume" && l.count == 2), "{edl:?}");
    assert!(edl.lost.iter().any(|l| l.property == "position, scale and rotation" && l.items == vec!["A".to_string()]));
}

#[test]
fn the_report_follows_the_format_and_target() {
    let d = project(json!([
        {"id": "x", "trackId": "v", "type": "video", "startTime": 0, "endTime": 2, "name": "Mirror", "mediaItemId": "m",
         "transform": {"flipX": true},
         "keyframeTracks": [{"property": "opacity", "easing": "ease-in", "keyframes": [{"time": 0, "value": 0}, {"time": 1, "value": 1}]},
                            {"property": "gaussianBlur", "keyframes": [{"time": 0, "value": 0}, {"time": 1, "value": 5}]}]}
    ]));
    let has = |f: Format, t: Option<&str>, p: &str| {
        export_report_with(&d, None, &opts(f, t)).not_carried.iter().any(|x| x == p)
    };
    // FCPXML keeps the flip and the easing; FCP7 XML keeps neither.
    assert!(!has(Format::Fcpxml, Some("fcp"), "horizontal flip"));
    assert!(has(Format::Xml, None, "horizontal flip"));
    assert!(!has(Format::Fcpxml, Some("resolve"), "keyframe easing"));
    assert!(has(Format::Xml, None, "keyframe easing"));
    // Blur keyframes are lost everywhere but OTIO; opacity keyframes only in an EDL.
    for (f, lost) in [(Format::Fcpxml, true), (Format::Xml, true), (Format::Edl, true), (Format::Otio, false)] {
        assert_eq!(has(f, None, "keyframes of blur, corners and effects"), lost, "{f:?}");
    }
    assert!(has(Format::Edl, None, "keyframes"));
    assert!(!has(Format::Xml, None, "keyframes"));
    // OTIO keeps everything.
    assert!(export_report_with(&common::rich(), None, &opts(Format::Otio, None)).not_carried.is_empty());
}
