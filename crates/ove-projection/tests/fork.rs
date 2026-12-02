//! Fork and port (add-timelines-nesting-and-multicam task 4.1): a port with no fork edits changes nothing, even after
//! the source changed; fork edits land on the source with source edits kept; conflicts follow the chosen preference.
//! `OVE_PROPTEST_CASES` sets the case count (default 1,000).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_core::schema::MAIN_TIMELINE;
use ove_core::testgen::{arb_document, arb_op};
use ove_projection::fork::{fork_ops, port_text};
use ove_projection::{ApplyInput, Plan, Prefer, Refusal, plan};
use proptest::prelude::*;
use serde_json::json;

/// Forks `version` (saved at its own rev) into `tl_fork` of `current`.
fn fork(current: &Document, version: &Document) -> Document {
    let ops = fork_ops(current, version, "v1", version.project.rev, MAIN_TIMELINE, "tl_fork", "Fork").unwrap();
    apply_batch(current, &ops).unwrap().doc
}

fn port(current: &Document, version: &Document, prefer: Prefer) -> Result<Plan, Refusal> {
    let text = port_text(current, "tl_fork")?;
    plan(&ApplyInput {
        text: &text,
        current,
        base_for: &|r| {
            if r == version.project.rev {
                Ok(version.clone())
            } else {
                Err(ove_projection::BaseError { code: "rev.pruned".into(), message: "x".into() })
            }
        },
        bundle: None,
        prefer,
        now_ms: 3,
    })
}

fn base() -> Document {
    let d = Document::new("p", "P", 5);
    let ops = vec![
        Op::AddTrack { track: json!({"id": "t", "name": "T", "order": 0, "type": "video"}) },
        Op::AddItem {
            item: json!({"id": "a", "trackId": "t", "type": "text", "startTime": 0, "endTime": 4, "opacity": 0.5}),
        },
        Op::AddItem { item: json!({"id": "b", "trackId": "t", "type": "text", "startTime": 4, "endTime": 8}) },
    ];
    apply_batch(&d, &ops).unwrap().doc
}

fn update(d: &Document, id: &str, v: serde_json::Value) -> Document {
    apply_batch(d, &[Op::UpdateItem { id: id.into(), set: v.as_object().unwrap().clone() }]).unwrap().doc
}

#[test]
fn a_fork_copies_with_new_ids_and_remembers_them() {
    let v = base();
    let f = fork(&v, &v);
    assert_eq!(f.timeline_items("tl_fork").len(), 2);
    assert!(f.item("tl_fork_a").is_some());
    let (source, rev, name, map) = ove_projection::fork::forked_from(&f, "tl_fork").unwrap();
    assert_eq!((source.as_str(), rev, name.as_str()), (MAIN_TIMELINE, 5, "v1"));
    assert_eq!(map["tl_fork_a"], "a");
    assert!(port(&f, &v, Prefer::File).unwrap().ops.is_empty());
}

#[test]
fn fork_edits_port_back_and_source_edits_stay() {
    let v = base();
    let f = fork(&v, &v);
    // The fork moves b; the source meanwhile renamed a.
    let f = update(&f, "tl_fork_b", json!({"startTime": 5, "endTime": 9}));
    let f = update(&f, "a", json!({"name": "Title"}));
    let p = port(&f, &v, Prefer::File).unwrap();
    let after = apply_batch(&f, &p.ops).unwrap().doc;
    assert_eq!(after.item("b").unwrap().start, 5_000_000);
    assert_eq!(after.item("a").unwrap().name(), "Title");
    assert_eq!(after.timeline_items("tl_fork").len(), 2, "the fork stays");
}

#[test]
fn conflicts_follow_the_chosen_preference() {
    let v = base();
    let f = fork(&v, &v);
    let f = update(&f, "tl_fork_a", json!({"opacity": 0.9}));
    let f = update(&f, "a", json!({"opacity": 0.2}));
    for (prefer, want) in [(Prefer::File, 0.9), (Prefer::Editor, 0.2)] {
        let p = port(&f, &v, prefer).unwrap();
        assert_eq!(p.conflicts.len(), 1, "{:?}", p.conflicts);
        assert_eq!(p.conflicts[0].kept, prefer);
        let after = if p.ops.is_empty() { f.clone() } else { apply_batch(&f, &p.ops).unwrap().doc };
        assert_eq!(after.item("a").unwrap().fields["opacity"], json!(want));
    }
}

fn cases() -> u32 {
    std::env::var("OVE_PROPTEST_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(1_000)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..ProptestConfig::default() })]

    /// A port with no fork edits creates no revision, whatever the source did since the version.
    #[test]
    fn a_port_without_fork_edits_changes_nothing(
        (v, editor) in arb_document().prop_flat_map(|d| { let ops = proptest::collection::vec(arb_op(&d), 0..5); (Just(d), ops) })
    ) {
        let forked = fork(&v, &v);
        let current = editor.into_iter().fold(forked, |d, op| apply_batch(&d, &[op]).map(|a| a.doc).unwrap_or(d));
        prop_assume!(current.timeline("tl_fork").is_some());
        let p = port(&current, &v, Prefer::File).unwrap();
        prop_assert!(p.ops.is_empty(), "{:?}", p.ops);
    }
}
