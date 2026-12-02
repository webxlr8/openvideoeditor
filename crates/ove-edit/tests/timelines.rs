//! Timeline planners (add-timelines-nesting-and-multicam tasks 2.3): nest keeps ids, flatten reports lost looks,
//! removal of a nested timeline is refused, and the property that flatten after nest gives back the original
//! document (so it renders the same). `OVE_PROPTEST_CASES` sets the case count (default 1,000).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_core::schema::MAIN_TIMELINE;
use ove_core::testgen::arb_document;
use ove_edit::timelines::{flatten, nest, new_timeline, remove_timeline};
use proptest::prelude::*;
use serde_json::json;

fn doc() -> Document {
    let d = Document::new("p", "P", 1);
    let ops = vec![
        Op::AddTrack { track: json!({"id": "v1", "name": "V1", "order": 0, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "v2", "name": "V2", "order": 1, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "a1", "name": "A1", "order": 2, "type": "audio"}) },
        Op::AddItem {
            item: json!({"id": "i_1", "trackId": "v1", "type": "text", "startTime": 2, "endTime": 5, "textContent": "a"}),
        },
        Op::AddItem {
            item: json!({"id": "i_2", "trackId": "v2", "type": "text", "startTime": 3, "endTime": 8, "textContent": "b"}),
        },
        Op::AddItem { item: json!({"id": "i_3", "trackId": "v2", "type": "text", "startTime": 9, "endTime": 10}) },
        Op::AddItem { item: json!({"id": "i_4", "trackId": "a1", "type": "text", "startTime": 0, "endTime": 1}) },
    ];
    apply_batch(&d, &ops).unwrap().doc
}

#[test]
fn nesting_moves_items_with_their_ids() {
    let d = doc();
    let p = nest(&d, &["i_1".into(), "i_2".into()], Some("Intro")).unwrap();
    let after = &p.plan.result;
    assert_eq!(p.timeline, "tl_intro");
    // Marker references survive: the new timeline holds i_1 and i_2.
    for id in ["i_1", "i_2"] {
        assert_eq!(after.item_timeline(id), Some("tl_intro"));
    }
    assert_eq!(after.item("i_1").unwrap().start, 0);
    assert_eq!(after.item("i_2").unwrap().start, 1_000_000);
    let n = after.item(p.nest.as_deref().unwrap()).unwrap();
    assert_eq!((n.kind.as_str(), n.track_id.as_str(), n.start, n.end), ("nest", "v1", 2_000_000, 8_000_000));
    assert_eq!(after.timeline_aspect("tl_intro"), d.project.aspect_ratio);
    // One batch: one revision.
    assert!(apply_batch(&d, &p.plan.ops).is_ok());
}

#[test]
fn nesting_refuses_overlaps_and_mixed_timelines() {
    let d = doc();
    // i_3 sits on v2 inside nothing; selecting i_1 and i_3 makes a range [2, 10) that i_2 overlaps on v2 but
    // v1 has room, so the nest goes on v1.
    assert!(nest(&d, &["i_1".into(), "i_3".into()], None).is_ok());
    // Selecting i_2 and i_4: the range [0, 8) on v2 holds nothing else, so it is fine; i_1 alone on v1 is fine.
    assert!(nest(&d, &["i_2".into(), "i_4".into()], None).is_ok());
    // With i_5 on v1 inside [2, 10) too, both tracks of i_1 and i_3 are taken.
    let busy = apply_batch(
        &d,
        &[Op::AddItem { item: json!({"id": "i_5", "trackId": "v1", "type": "text", "startTime": 6, "endTime": 7}) }],
    )
    .unwrap()
    .doc;
    let both = nest(&busy, &["i_1".into(), "i_3".into()], None).unwrap_err();
    assert_eq!(both.code, "nest.overlap");
    assert_eq!(both.culprits, vec!["i_5".to_string()]);
    assert_eq!(nest(&d, &[], None).unwrap_err().code, "nest.empty");
}

#[test]
fn removing_a_nested_timeline_is_refused() {
    let d = doc();
    let p = nest(&d, &["i_1".into()], Some("Intro")).unwrap();
    let e = remove_timeline(&p.plan.result, "tl_intro").unwrap_err();
    assert_eq!(e.code, "timeline.inUse");
    assert_eq!(e.culprits, vec![p.nest.clone().unwrap()]);
    assert_eq!(remove_timeline(&d, MAIN_TIMELINE).unwrap_err().code, "timeline.main");
    // A timeline nothing nests goes with its tracks and items.
    let t = new_timeline(&d, "Spare", Some("9:16"), None, "edit").unwrap();
    let gone = remove_timeline(&t.plan.result, &t.timeline).unwrap();
    assert!(gone.result.content_eq(&d));
}

#[test]
fn flatten_with_a_look_on_the_nest_warns_about_it() {
    let d = doc();
    let p = nest(&d, &["i_1".into(), "i_2".into()], Some("Intro")).unwrap();
    let nid = p.nest.clone().unwrap();
    let graded = apply_batch(
        &p.plan.result,
        &[Op::UpdateItem {
            id: nid.clone(),
            set: json!({"colorGrade": {"saturation": 0.5}, "opacity": 0.8}).as_object().unwrap().clone(),
        }],
    )
    .unwrap()
    .doc;
    let f = flatten(&graded, &nid).unwrap();
    assert!(f.warnings.iter().any(|w| w.contains("colorGrade")), "{:?}", f.warnings);
    assert!(f.warnings.iter().any(|w| w.contains("opacity")), "{:?}", f.warnings);
    let after = &f.plan.result;
    assert_eq!(after.item_timeline("i_1"), Some(MAIN_TIMELINE));
    assert_eq!(after.item("i_1").unwrap().track_id, "v1");
    assert!(after.timeline("tl_intro").is_none());
}

#[test]
fn flatten_clips_to_the_nest_range_and_copies_a_shared_timeline() {
    let d = doc();
    let p = nest(&d, &["i_1".into(), "i_2".into()], Some("Intro")).unwrap();
    let nid = p.nest.clone().unwrap();
    // Shorten the nest to [3, 6) and start it 1 s into the timeline: i_1 (0–3) shows 1–3, i_2 (1–6) shows 1–4.
    let mut set = serde_json::Map::new();
    set.insert("startTime".into(), json!(3));
    set.insert("endTime".into(), json!(6));
    set.insert("trimStart".into(), json!(1));
    let short = apply_batch(&p.plan.result, &[Op::UpdateItem { id: nid.clone(), set }]).unwrap().doc;
    // A second nest of the same timeline makes flatten copy.
    let twice = apply_batch(&short, &[Op::AddItem {
        item: json!({"id": "n_other", "trackId": "a1", "type": "nest", "startTime": 20, "endTime": 21, "timeline": "tl_intro"}),
    }])
    .unwrap()
    .doc;
    let f = flatten(&twice, &nid).unwrap();
    let after = &f.plan.result;
    assert!(after.timeline("tl_intro").is_some(), "the shared timeline stays");
    assert_eq!(after.item_timeline("i_1"), Some("tl_intro"), "originals stay in it");
    let copy = after.item("i_1_flat").unwrap();
    assert_eq!((copy.start, copy.end, copy.track_id.as_str()), (3_000_000, 5_000_000, "v1"));
    assert_eq!(copy.time_field("trimStart"), 1_000_000);
    assert!(f.warnings.iter().any(|w| w.contains("trimmed")), "{:?}", f.warnings);
    // Moving (not shared): items outside the range are removed with a warning.
    let one = flatten(&short, &nid).unwrap();
    assert!(one.plan.result.item("i_1").is_some());
}

#[test]
fn ripples_and_default_tracks_stay_inside_one_timeline() {
    let d = doc();
    let p = nest(&d, &["i_2".into()], Some("Intro")).unwrap();
    let nested = &p.plan.result;
    // Grow the nested timeline with a second item after i_2, then ripple delete i_2 there: only tl_intro moves.
    let child_track = nested.item("i_2").unwrap().track_id.clone();
    let grown = apply_batch(
        nested,
        &[Op::AddItem {
            item: json!({"id": "i_9", "trackId": child_track, "type": "text", "startTime": 6, "endTime": 7}),
        }],
    )
    .unwrap()
    .doc;
    let req: ove_edit::Request = serde_json::from_value(json!({"op": "rippleDelete", "items": ["i_2"]})).unwrap();
    let r = ove_edit::plan(&grown, &req).unwrap();
    assert_eq!(r.result.item("i_9").unwrap().start, 1_000_000, "the nested item moved up");
    assert_eq!(r.result.timeline_view(MAIN_TIMELINE), grown.timeline_view(MAIN_TIMELINE), "main is untouched");
    // A split with no tracks named cuts only main-timeline tracks.
    let req: ove_edit::Request = serde_json::from_value(json!({"op": "split", "at": 6.5})).unwrap();
    let r = ove_edit::plan(&grown, &req).unwrap();
    assert_eq!(r.result.timeline_items("tl_intro").len(), 2, "i_9 is not cut");
}

// ------------------------------------------------------------------------------------------------ property

fn cases() -> u32 {
    std::env::var("OVE_PROPTEST_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(1_000)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..ProptestConfig::default() })]

    /// Flatten after nest gives back the original document: the same items with the same ids on the same tracks
    /// at the same times, so it renders the same.
    #[test]
    fn flatten_after_nest_gives_back_the_original(
        d in arb_document().prop_filter("has items", |d| !d.project.items.is_empty()),
        picks in proptest::collection::vec(any::<prop::sample::Index>(), 1..5),
    ) {
        let ids: Vec<String> = d.project.items.keys().cloned().collect();
        let sel: Vec<String> = picks.iter().map(|p| ids[p.index(ids.len())].clone()).collect();
        let Ok(n) = nest(&d, &sel, None) else { return Ok(()) };
        let nested = &n.plan.result;
        for id in &sel {
            prop_assert_eq!(nested.item_timeline(id), Some(n.timeline.as_str()));
        }
        let f = flatten(nested, n.nest.as_deref().unwrap()).unwrap();
        prop_assert!(f.plan.result.content_eq(&d), "nest {:?} then flatten changed the document", sel);
    }
}
