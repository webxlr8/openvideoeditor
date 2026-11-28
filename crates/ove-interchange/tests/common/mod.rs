//! Shared test documents.
#![allow(clippy::unwrap_used, clippy::panic, dead_code, reason = "test helpers")]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_interchange::{Clip, KeyProp};
use serde_json::json;

/// A main clip with every extended property, a hidden clip, a retimed clip, the sound of a video file on its own, an
/// audio clip with level and fades, a title, a caption, an adjustment layer and a placeholder.
pub fn rich() -> Document {
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "t_cap", "name": "Captions", "order": 0, "type": "caption"}},
        {"op": "addTrack", "track": {"id": "t_fx", "name": "Look", "order": 1, "type": "adjustment"}},
        {"op": "addTrack", "track": {"id": "t_text", "name": "Text", "order": 2, "type": "video", "locked": true}},
        {"op": "addTrack", "track": {"id": "t_main", "name": "Main", "order": 3, "type": "video"}},
        {"op": "addTrack", "track": {"id": "t_audio", "name": "Music", "order": 4, "type": "audio", "muted": false}},
        {"op": "addMedia", "media": {"id": "m1", "data": {"type": "video", "fileName": "a001.mov", "duration": 20, "hasAudio": true,
            "width": 3840, "height": 2160, "thumbnailIds": ["th1"],
            "sourceTimecode": {"frames": 2_160_000, "rateNum": 25, "rateDen": 1, "dropFrame": false, "source": "container"}}},
         "entry": {"mediaId": "m1", "nativePath": "/Volumes/Footage/a001.mov", "ownedByBundle": false}},
        {"op": "addMedia", "media": {"id": "m2", "data": {"type": "audio", "fileName": "score.wav", "duration": 60}},
         "entry": {"mediaId": "m2", "nativePath": "/Volumes/Footage/score.wav", "ownedByBundle": false}},
        {"op": "addItem", "item": {"id": "a", "trackId": "t_main", "type": "video", "startTime": 0, "endTime": 4, "name": "Hero",
            "mediaItemId": "m1", "trimStart": 1.5,
            "transform": {"x": 200, "y": -40, "scale": 1.2, "rotation": 10, "flipX": true},
            "crop": {"top": 5, "right": 10, "bottom": 0, "left": 2.5}, "opacity": 0.8, "volume": 50,
            "audioFadeIn": {"duration": 1}, "audioFadeOut": {"duration": 0.5, "easing": "ease-out"},
            "keyframeTracks": [
                {"property": "scale", "keyframes": [{"time": 0, "value": 1.0}, {"time": 2, "value": 1.5}]},
                {"property": "opacity", "easing": "ease-in", "keyframes": [{"time": 1, "value": 1}, {"time": 3, "value": 0.25}]},
                {"property": "gaussianBlur", "keyframes": [{"time": 0, "value": 0}, {"time": 1, "value": 8}]}
            ],
            "effects": [{"id": "fx1", "type": "blur", "intensity": 0.4}],
            "colorGrading": {"exposure": 0.2, "saturation": -0.1},
            "colorGrade": {"wheels": {"gain": {"r": 0.1, "g": 0.0, "b": -0.05, "y": 0.0}}},
            "zExtra": {"kept": ["unknown", 1]}}},
        {"op": "addItem", "item": {"id": "b", "trackId": "t_main", "type": "video", "startTime": 4, "endTime": 6, "name": "Spare",
            "mediaItemId": "m1", "trimStart": 8, "hidden": true}},
        {"op": "addItem", "item": {"id": "f", "trackId": "t_main", "type": "video", "startTime": 6, "endTime": 8, "name": "Fast",
            "mediaItemId": "m1", "trimStart": 3, "playbackSpeed": 2}},
        {"op": "addItem", "item": {"id": "r", "trackId": "t_audio", "type": "audio", "startTime": 10, "endTime": 12, "name": "Room tone",
            "mediaItemId": "m1", "trimStart": 14}},
        {"op": "addItem", "item": {"id": "s", "trackId": "t_audio", "type": "audio", "startTime": 0, "endTime": 10, "name": "Score",
            "mediaItemId": "m2", "volume": 25, "audioFadeIn": {"duration": 2},
            "keyframeTracks": [{"property": "volume", "keyframes": [{"time": 0, "value": 25}, {"time": 5, "value": 100}]}]}},
        {"op": "addItem", "item": {"id": "t", "trackId": "t_text", "type": "text", "startTime": 0.5, "endTime": 2.5, "name": "Title",
            "textContent": "Hello", "fontFamily": "Inter", "fontSize": 96, "color": "#ffcc00"}},
        {"op": "addItem", "item": {"id": "c", "trackId": "t_cap", "type": "caption", "startTime": 0, "endTime": 3, "name": "Captions",
            "captionText": "hi there",
            "captionSegments": [{"id": "s1", "text": "hi there", "startTime": 0, "endTime": 3,
                "wordTimings": [{"word": "hi", "start": 0, "end": 1}, {"word": "there", "start": 1, "end": 3}]}]}},
        {"op": "addItem", "item": {"id": "g", "trackId": "t_fx", "type": "adjustment", "startTime": 0, "endTime": 6, "name": "Warm",
            "colorGrading": {"temperature": 0.3}}},
        {"op": "addItem", "item": {"id": "p", "trackId": "t_text", "type": "video", "startTime": 3, "endTime": 5, "name": "B-roll here",
            "pending": true, "pendingDescription": "city at night"}}
    ]))
    .unwrap();
    apply_batch(&Document::new("p", "Rich", 1), &ops).unwrap().doc
}

/// Tolerances of the spec: position ±0.5 px, scale ±0.1 %, rotation ±0.01°, volume ±0.1 dB, keyframes ±1 frame.
pub fn assert_within(orig: &Clip, back: &Clip, what: &str) {
    let (a, b) = (&orig.props, &back.props);
    let near =
        |x: f64, y: f64, tol: f64, p: &str| assert!((x - y).abs() <= tol, "{what} {}: {p} {x} vs {y}", orig.name);
    near(a.transform.x, b.transform.x, 0.5, "x");
    near(a.transform.y, b.transform.y, 0.5, "y");
    near(a.transform.scale, b.transform.scale, a.transform.scale * 0.001, "scale");
    near(a.transform.rotation, b.transform.rotation, 0.01, "rotation");
    assert_eq!(a.transform.flip_x, b.transform.flip_x, "{what} flip");
    for (x, y, p) in [
        (a.crop.left, b.crop.left, "crop left"),
        (a.crop.top, b.crop.top, "crop top"),
        (a.crop.right, b.crop.right, "crop right"),
        (a.crop.bottom, b.crop.bottom, "crop bottom"),
    ] {
        near(x, y, 0.01, p);
    }
    near(a.opacity, b.opacity, 0.001, "opacity");
    near(a.volume_db, b.volume_db, 0.1, "volume");
    near(a.fade_in as f64, b.fade_in as f64, 1.0, "fade in");
    near(a.fade_out as f64, b.fade_out as f64, 1.0, "fade out");
    assert_eq!(orig.enabled, back.enabled, "{what} enabled");
    for k in &a.keyframes {
        let got = b.keys(k.property).unwrap_or_else(|| panic!("{what} {}: {:?} keyframes lost", orig.name, k.property));
        assert_eq!(got.keys.len(), k.keys.len(), "{what} {:?}", k.property);
        for (x, y) in k.keys.iter().zip(&got.keys) {
            near(x.frame as f64, y.frame as f64, 1.0, "keyframe time");
            let tol = match k.property {
                KeyProp::X | KeyProp::Y => 0.5,
                KeyProp::Scale => x.value * 0.001,
                KeyProp::Rotation => 0.01,
                KeyProp::Opacity => 0.001,
                KeyProp::Volume => {
                    (ove_interchange::props::db_to_pct(ove_interchange::props::pct_to_db(x.value) + 0.1) - x.value)
                        .abs()
                }
            };
            near(x.value, y.value, tol, "keyframe value");
        }
        if k.easing != "linear" {
            assert_eq!(k.easing, got.easing, "{what} easing");
        }
    }
}
