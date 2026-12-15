//! A beat just before a reversed item's end must not round onto the end (the case the property test in
//! `beats_props.rs` found on CI: start 0, length 0.5 s, trim 12.161 s, 2.01× reversed, beats every 0.8107 s).
#![allow(clippy::unwrap_used, reason = "test code: a failure here is a failed test")]

use ove_analyze::beats::to_timeline;
use ove_core::model::Item;
use serde_json::json;

#[test]
fn a_beat_that_rounds_onto_the_end_is_left_out() {
    let item = Item::from_json(
        &json!({"id": "a", "trackId": "t", "type": "audio", "startTime": 0.0, "endTime": 0.5, "trimStart": 12.161,
                "playbackSpeed": 2.01, "playbackDirection": "reverse", "mediaItemId": "m"}),
        "a",
    )
    .unwrap();
    let period = 0.810733347010359;
    let source: Vec<f64> = (0..400).map(|k| k as f64 * period).collect();
    let tl = to_timeline(&item, &source);
    assert!(tl.iter().all(|t| *t >= 0.0 && *t < 0.5), "{tl:?}");
}
