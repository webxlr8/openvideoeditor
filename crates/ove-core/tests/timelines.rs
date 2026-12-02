//! Timelines in the document (add-timelines-nesting-and-multicam tasks 1.1, 2.1, 3.1): the implicit migration to
//! `tl_main`, timeline ops, and the refusals of the timeline, nest and multicam invariants.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_core::invariants::check_document;
use ove_core::migrate::{Opened, open_json};
use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_core::schema::{MAIN_TIMELINE, Severity};
use serde_json::{Value, json};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn open(text: &str) -> Document {
    match open_json(text).unwrap() {
        Opened::Current(d) => d,
        other => panic!("unexpected {other:?}"),
    }
}

fn set(v: Value) -> serde_json::Map<String, Value> {
    v.as_object().unwrap().clone()
}

fn code(doc: &Document, ops: Vec<Op>) -> &'static str {
    apply_batch(doc, &ops).expect_err("batch should be rejected").code
}

fn timelines() -> Document {
    open(&fixture("timelines.json"))
}

fn add_nest(id: &str, track: &str, timeline: &str) -> Op {
    Op::AddItem {
        item: json!({"id": id, "trackId": track, "type": "nest", "startTime": 0, "endTime": 1, "timeline": timeline}),
    }
}

// ------------------------------------------------------------------------------------------------ migration

#[test]
fn an_old_project_opens_with_one_main_timeline_holding_every_track() {
    for name in ["all-types.json", "unknown-fields.json"] {
        let text = fixture(name);
        let doc = open(&text);
        assert_eq!(doc.project.timelines.len(), 1, "{name}");
        let main = doc.timeline(MAIN_TIMELINE).unwrap();
        assert_eq!(main.name, "Main");
        assert_eq!(doc.timeline_aspect(MAIN_TIMELINE), doc.project.aspect_ratio);
        assert_eq!(doc.timeline_tracks(MAIN_TIMELINE).len(), doc.project.tracks.len(), "{name}");
        assert_eq!(doc.timeline_items(MAIN_TIMELINE).len(), doc.project.items.len(), "{name}");
        // The main view is the document itself, and nothing is written for the implicit main timeline.
        assert_eq!(doc.timeline_view(MAIN_TIMELINE), doc);
        assert_eq!(doc.to_string_pretty(), text, "{name}");
    }
}

#[test]
fn the_projection_corpus_opens_with_tl_main() {
    let dir = format!("{}/../ove-projection/tests/corpus/valid", env!("CARGO_MANIFEST_DIR"));
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let doc = open(&std::fs::read_to_string(&p).unwrap());
        assert!(doc.has_only_plain_main(), "{}", p.display());
        assert_eq!(doc.timeline_tracks(MAIN_TIMELINE).len(), doc.project.tracks.len());
        n += 1;
    }
    assert!(n >= 5);
}

#[test]
fn timelines_round_trip_and_are_valid() {
    let d = timelines();
    assert!(check_document(&d).iter().all(|i| i.severity != Severity::Error), "{:?}", check_document(&d));
    assert_eq!(
        d.timelines_in_order().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["tl_main", "tl_cams", "tl_intro"]
    );
    assert_eq!(d.timeline_aspect("tl_intro"), "9:16");
    assert_eq!(d.timeline_fps("tl_intro"), 25.0);
    assert_eq!(d.timeline_fps("tl_cams"), 30.0);
    assert_eq!(d.item_timeline("i_title"), Some("tl_intro"));
    assert_eq!(d.duration(), 30_000_000);
}

// ------------------------------------------------------------------------------------------------ ops

#[test]
fn timeline_ops_apply_and_invert() {
    let d = Document::new("p", "P", 1);
    let ops = vec![
        Op::AddTimeline { timeline: json!({"id": "tl_b", "name": "B"}) },
        Op::UpdateTimeline { id: "tl_b".into(), set: set(json!({"name": "Bee", "aspectRatio": "1:1"})), unset: vec![] },
    ];
    let a = apply_batch(&d, &ops).unwrap();
    assert_eq!(a.doc.timeline("tl_b").unwrap().name, "Bee");
    assert_eq!(a.doc.timeline_aspect("tl_b"), "1:1");
    let back = apply_batch(&a.doc, &a.inverse).unwrap().doc;
    assert!(back.content_eq(&d));
    assert!(back.has_only_plain_main());
    // Removing it again is its own batch.
    let removed = apply_batch(&a.doc, &[Op::RemoveTimeline { id: "tl_b".into() }]).unwrap().doc;
    assert!(removed.timeline("tl_b").is_none());
    // The diff oracle reproduces timeline changes.
    let ops = ove_core::diff::diff_documents(&d, &a.doc);
    assert!(apply_batch(&d, &ops).unwrap().doc.content_eq(&a.doc));
}

#[test]
fn timeline_refusals() {
    let d = timelines();
    assert_eq!(code(&d, vec![Op::RemoveTimeline { id: MAIN_TIMELINE.into() }]), "timeline.main");
    assert_eq!(
        code(&d, vec![Op::AddTimeline { timeline: json!({"id": "tl_intro", "name": "x"}) }]),
        "timeline.id.unique"
    );
    assert_eq!(
        code(&d, vec![Op::AddTimeline { timeline: json!({"id": "tl_x", "name": "x", "kind": "story"}) }]),
        "enum.known"
    );
    assert_eq!(
        code(
            &d,
            vec![Op::UpdateTimeline {
                id: MAIN_TIMELINE.into(),
                set: set(json!({"aspectRatio": "1:1"})),
                unset: vec![]
            }]
        ),
        "timeline.main.fields"
    );
    assert_eq!(
        code(&d, vec![Op::UpdateTrack { id: "v1".into(), set: set(json!({"timelineId": "tl_gone"})) }]),
        "track.timeline.exists"
    );
    assert_eq!(
        code(
            &d,
            vec![
                Op::AddTimeline { timeline: json!({"id": "tl_x", "name": "x"}) },
                Op::AddTrack {
                    track: json!({"id": "x1", "name": "X", "order": 0, "type": "video", "timelineId": "tl_x"})
                },
                Op::RemoveTimeline { id: "tl_x".into() }
            ]
        ),
        "timeline.notEmpty"
    );
}

// ------------------------------------------------------------------------------------------------ nest invariants

#[test]
fn removing_a_nested_timeline_is_refused_and_lists_the_nests() {
    let d = timelines();
    let e = apply_batch(
        &d,
        &[
            Op::RemoveItems { ids: vec!["i_title".into()] },
            Op::RemoveTrack { id: "t_intro".into() },
            Op::RemoveTimeline { id: "tl_intro".into() },
        ],
    )
    .expect_err("in use");
    assert_eq!(e.code, "timeline.inUse");
    assert!(e.message.contains("i_nest"), "{}", e.message);
}

#[test]
fn a_nest_must_name_an_existing_timeline() {
    let d = timelines();
    assert_eq!(code(&d, vec![add_nest("n2", "v1", "tl_nowhere")]), "nest.timeline.exists");
    assert_eq!(
        code(&d, vec![Op::UnsetItemFields { id: "i_nest".into(), fields: vec!["timeline".into()] }]),
        "nest.timeline.exists"
    );
}

#[test]
fn a_cycle_is_refused() {
    let d = timelines();
    // Main nests intro; intro nesting main closes a loop.
    assert_eq!(code(&d, vec![add_nest("n_loop", "t_intro", MAIN_TIMELINE)]), "nest.acyclic");
    // A timeline nesting itself.
    assert_eq!(code(&d, vec![add_nest("n_self", "t_intro", "tl_intro")]), "nest.acyclic");
    // Moving a nest so that it loops.
    assert_eq!(
        code(&d, vec![Op::UpdateItem { id: "i_nest".into(), set: set(json!({"trackId": "t_intro"})) }]),
        "nest.acyclic"
    );
}

#[test]
fn nesting_deeper_than_eight_levels_is_refused() {
    let d = Document::new("p", "P", 1);
    let mut ops = vec![Op::AddTrack { track: json!({"id": "t0", "name": "T0", "order": 0, "type": "video"}) }];
    // tl_main → l1 → l2 → … → lN.
    let chain = |n: usize, ops: &mut Vec<Op>| {
        for k in 1..=n {
            ops.push(Op::AddTimeline { timeline: json!({"id": format!("l{k}"), "name": format!("L{k}")}) });
            ops.push(Op::AddTrack {
                track: json!({"id": format!("t{k}"), "name": "T", "order": k, "type": "video", "timelineId": format!("l{k}")}),
            });
            let parent = format!("t{}", k - 1);
            ops.push(add_nest(&format!("n{k}"), &parent, &format!("l{k}")));
        }
    };
    let mut eight = ops.clone();
    chain(8, &mut eight);
    assert!(apply_batch(&d, &eight).is_ok());
    chain(9, &mut ops);
    assert_eq!(code(&d, ops), "nest.depth");
}

// ------------------------------------------------------------------------------------------------ multicam invariants

#[test]
fn multicam_items_reference_members() {
    let d = timelines();
    let upd = |v: Value| vec![Op::UpdateItem { id: "i_prog".into(), set: set(v) }];
    assert!(apply_batch(&d, &upd(json!({"angle": "cam_a"}))).is_ok());
    // A mic is not an angle; a track of another timeline is not a member.
    assert_eq!(code(&d, upd(json!({"angle": "lav1"}))), "multicam.angle.exists");
    assert_eq!(code(&d, upd(json!({"angle": "v1"}))), "multicam.angle.exists");
    assert_eq!(code(&d, upd(json!({"audio": ["cam_a", "t_intro"]}))), "multicam.audio.exists");
    // The group must be a multicam timeline.
    assert_eq!(code(&d, upd(json!({"timeline": "tl_intro"}))), "multicam.timeline.exists");
    // Removing a member track that the program shows is refused.
    assert_eq!(
        code(&d, vec![Op::RemoveItems { ids: vec!["i_b".into()] }, Op::RemoveTrack { id: "cam_b".into() }]),
        "multicam.angle.exists"
    );
    // Changing a member's role away from angle is refused while the program shows it.
    assert_eq!(
        code(&d, vec![Op::UpdateTrack { id: "cam_b".into(), set: set(json!({"role": "mic"})) }]),
        "multicam.angle.exists"
    );
}
