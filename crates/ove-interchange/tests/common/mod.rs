//! Shared test documents.
#![allow(clippy::unwrap_used, dead_code, reason = "test helpers")]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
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
