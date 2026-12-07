//! Per-timeline projection files and scoped apply (add-timelines-nesting-and-multicam task 1.2): golden files for
//! multi-file print, the scoped-apply scenarios, and the property that applying one timeline's file never changes
//! another timeline (10,000 cases; `OVE_PROPTEST_CASES` lowers it for quick runs).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::{Path, PathBuf};

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_core::schema::MAIN_TIMELINE;
use ove_core::testgen::{arb_document, arb_op};
use ove_projection::{ApplyInput, Plan, Prefer, Refusal, file_for, plan, print, print_timeline};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use serde_json::json;

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus/timelines")
}

fn load() -> Document {
    let text = std::fs::read_to_string(corpus().join("timelines.json")).unwrap();
    ove_core::migrate::open_json(&text).unwrap().doc().unwrap().clone()
}

fn golden(path: &Path, got: &str) {
    if std::env::var("OVE_UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(path)
        .unwrap_or_else(|_| panic!("missing {}; run with OVE_UPDATE_GOLDEN=1", path.display()));
    assert_eq!(got, want, "{} differs", path.display());
}

fn apply(text: &str, base: &Document, current: &Document, prefer: Prefer) -> Result<(Plan, Document), Refusal> {
    let p = plan(&ApplyInput {
        text,
        current,
        base_for: &|rev| {
            if rev == base.project.rev {
                Ok(base.clone())
            } else {
                Err(ove_projection::BaseError { code: "rev.missing".into(), message: "x".into() })
            }
        },
        bundle: None,
        prefer,
        now_ms: 7,
    })?;
    let after = if p.ops.is_empty() { current.clone() } else { apply_batch(current, &p.ops).unwrap().doc };
    Ok((p, after))
}

#[test]
fn every_timeline_prints_to_its_golden_file() {
    let doc = load();
    for t in doc.timelines_in_order() {
        let text = print_timeline(&doc, &t.id, &Default::default());
        golden(&corpus().join(file_for(&t.id)), &text);
        // Each file applies onto its own document as a no-op.
        let (p, _) = apply(&text, &doc, &doc, Prefer::File).unwrap();
        assert!(p.ops.is_empty(), "{}: {:?}", t.id, p.ops);
    }
    // `print` is the main timeline's file.
    assert_eq!(print(&doc, &Default::default()), print_timeline(&doc, MAIN_TIMELINE, &Default::default()));
}

#[test]
fn applying_a_timeline_file_with_all_items_removed_changes_only_that_timeline() {
    let doc = load();
    let text = print_timeline(&doc, "tl_intro", &Default::default());
    let edited: String =
        text.lines().filter(|l| !l.trim_start().starts_with("<text")).map(|l| format!("{l}\n")).collect();
    let (p, after) = apply(&edited, &doc, &doc, Prefer::File).unwrap();
    assert_eq!(p.removed.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["i_title"]);
    assert!(after.item("i_title").is_none());
    for other in [MAIN_TIMELINE, "tl_cams"] {
        assert_eq!(after.timeline_view(other), doc.timeline_view(other).clone_with_rev(&after), "{other}");
    }
    // Removing everything, tracks included, still leaves other timelines alone.
    let bare = "/*\n * rev: REV\n */\nexport default (\n  <timeline id=\"tl_intro\" name=\"Intro\" aspect=\"9:16\" fps={25}>\n  </timeline>\n);\n"
        .replace("REV", &doc.project.rev.to_string());
    let (_, after) = apply(&bare, &doc, &doc, Prefer::File).unwrap();
    assert!(after.timeline_tracks("tl_intro").is_empty());
    assert_eq!(after.timeline_view("tl_cams"), doc.timeline_view("tl_cams").clone_with_rev(&after));
    assert_eq!(after.project.items.len(), doc.project.items.len() - 1);
}

#[test]
fn root_attributes_edit_the_timeline() {
    let doc = load();
    let text = print_timeline(&doc, "tl_intro", &Default::default())
        .replace("name=\"Intro\" aspect=\"9:16\" fps={25}", "name=\"Opening\" aspect=\"1:1\" fps={24}");
    let (_, after) = apply(&text, &doc, &doc, Prefer::File).unwrap();
    assert_eq!(after.timeline_name("tl_intro"), "Opening");
    assert_eq!(after.timeline_aspect("tl_intro"), "1:1");
    assert_eq!(after.timeline_fps("tl_intro"), 24.0);
    // The project (main timeline) aspect and frame rate are unchanged.
    assert_eq!(after.project.aspect_ratio, doc.project.aspect_ratio);
    assert_eq!(after.fps(), doc.fps());
}

#[test]
fn a_scoped_file_cannot_take_items_of_another_timeline() {
    let doc = load();
    // The file adds an item with the id of an item in the main timeline: it gets a new id instead.
    let text = print_timeline(&doc, "tl_intro", &Default::default())
        .replace("    </track>", "      <text id=\"i_nest\" start={5} end={6} textContent=\"x\" />\n    </track>");
    let (_, after) = apply(&text, &doc, &doc, Prefer::File).unwrap();
    assert_eq!(after.item("i_nest"), doc.item("i_nest"));
    assert_eq!(after.timeline_items("tl_intro").len(), 2);
}

#[test]
fn a_new_item_on_a_track_the_editor_gave_to_another_timeline_stays_out_of_it() {
    let base = load();
    // The file adds a clip to tl_intro's track. Meanwhile the editor removed that track and added a main-timeline
    // track with the same id (the property test's shrunk case, seed in timelines.proptest-regressions).
    let text = print_timeline(&base, "tl_intro", &Default::default())
        .replace("    </track>", "      <text id=\"i_new\" start={5} end={6} textContent=\"x\" />\n    </track>");
    let current = apply_batch(
        &base,
        &[
            Op::RemoveTrack { id: "t_intro".into() },
            Op::AddTrack { track: json!({"id": "t_intro", "name": "New", "order": 0, "type": "video"}) },
        ],
    )
    .unwrap()
    .doc;
    for prefer in [Prefer::File, Prefer::Editor] {
        let (p, after) = apply(&text, &base, &current, prefer).unwrap();
        assert_eq!(content(&after, MAIN_TIMELINE), content(&current, MAIN_TIMELINE), "{prefer:?}");
        assert!(after.item("i_new").is_none(), "{prefer:?}: the clip has no track of tl_intro to go on");
        assert!(p.conflicts.iter().any(|c| c.id == "t_intro"), "{prefer:?}: {:?}", p.conflicts);
    }
}

#[test]
fn markers_belong_to_the_main_file_and_unknown_timelines_are_refused() {
    let doc = load();
    let text = print_timeline(&doc, "tl_intro", &Default::default())
        .replace("fps={25}>", "fps={25}>\n    <marker at={1} name=\"x\" />");
    let e = apply(&text, &doc, &doc, Prefer::File).unwrap_err();
    assert_eq!(e.diagnostics[0].code, "structure.element");
    let text = print_timeline(&doc, "tl_intro", &Default::default()).replace("id=\"tl_intro\"", "id=\"tl_gone\"");
    assert_eq!(apply(&text, &doc, &doc, Prefer::File).unwrap_err().code, "timeline.missing");
}

#[test]
fn existing_callers_edit_the_main_timeline_as_before() {
    let doc = load();
    let text = print(&doc, &Default::default());
    assert!(!text.contains("i_title"), "the main file holds only main items");
    let edited = text.replace("end={4} timeline=\"tl_intro\"", "end={5} timeline=\"tl_intro\"");
    let (p, after) = apply(&edited, &doc, &doc, Prefer::File).unwrap();
    assert_eq!(p.counts.updated, 1, "{}", edited);
    assert_eq!(after.item("i_nest").unwrap().end, 5_000_000);
    for other in ["tl_intro", "tl_cams"] {
        assert_eq!(after.timeline_view(other), doc.timeline_view(other).clone_with_rev(&after));
    }
}

/// Test helper: a document equal to this one with another document's revision bookkeeping.
trait WithRev {
    fn clone_with_rev(&self, other: &Document) -> Document;
}

impl WithRev for Document {
    fn clone_with_rev(&self, other: &Document) -> Document {
        let mut d = self.clone();
        d.project.rev = other.project.rev;
        d.project.updated_at = other.project.updated_at;
        d
    }
}

// ------------------------------------------------------------------------------------------------ property

type Content = (
    Vec<ove_core::model::Track>,
    Vec<ove_core::model::Item>,
    Option<ove_core::model::Timeline>,
    String,
    u64,
    Vec<ove_core::model::Marker>,
);

/// Everything that makes up one timeline: its tracks in order, its items, its entity, its effective aspect ratio
/// and frame rate, and (for the main timeline) the markers.
fn content(d: &Document, t: &str) -> Content {
    let v = d.timeline_view(t);
    (
        v.project.tracks.clone(),
        v.project.items.values().map(|i| (**i).clone()).collect(),
        d.timeline(t).cloned(),
        d.timeline_aspect(t),
        d.timeline_fps(t).to_bits(),
        v.project.markers.values().map(|m| (**m).clone()).collect(),
    )
}

fn cases() -> u32 {
    std::env::var("OVE_PROPTEST_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(10_000)
}

const TIMELINES: [&str; 3] = [MAIN_TIMELINE, "tl_b", "tl_c"];

/// A random document whose tracks are spread over three timelines, with a nest of tl_b in the main timeline when
/// the main timeline has a track.
fn arb_multi() -> impl Strategy<Value = Document> {
    arb_document().prop_flat_map(|d| {
        let n = d.project.tracks.len();
        (Just(d), proptest::collection::vec(0usize..3, n), any::<bool>())
    })
    .prop_map(|(d, owners, nest)| {
        let mut ops = vec![
            Op::AddTimeline { timeline: json!({"id": "tl_b", "name": "B", "aspectRatio": "1:1"}) },
            Op::AddTimeline { timeline: json!({"id": "tl_c", "name": "C", "aspectRatio": "16:9", "fps": 25}) },
        ];
        for (t, o) in d.project.tracks.iter().zip(&owners) {
            if *o > 0 {
                let mut set = serde_json::Map::new();
                set.insert("timelineId".into(), TIMELINES[*o].into());
                ops.push(Op::UpdateTrack { id: t.id.clone(), set });
            }
        }
        if nest && let Some(t) = d.project.tracks.iter().zip(&owners).find(|(_, o)| **o == 0).map(|(t, _)| t) {
            ops.push(Op::AddItem {
                item: json!({"id": "nest1", "trackId": t.id, "type": "nest", "startTime": 30, "endTime": 31, "timeline": "tl_b"}),
            });
        }
        apply_batch(&d, &ops).expect("spreading tracks over timelines is valid").doc
    })
}

/// Ops a projection can express (no media, project or timeline ops).
fn representable(ops: Vec<Op>) -> Vec<Op> {
    ops.into_iter()
        .filter(|o| {
            !matches!(
                o,
                Op::AddMedia { .. } | Op::UpdateMedia { .. } | Op::RemoveMedia { .. } | Op::UpdateProject { .. }
            )
        })
        .collect()
}

/// (document, timeline the file edits, the file's text, the editor's concurrent edits)
fn arb_scoped() -> impl Strategy<Value = (Document, String, String, Vec<Op>)> {
    arb_multi()
        .prop_flat_map(|d| (Just(d), proptest::sample::select(&TIMELINES[..])))
        .prop_flat_map(|(d, t)| {
            let mut view = d.timeline_view(t);
            view.project.timelines = ove_core::model::Timeline::main_only();
            let file_ops = proptest::collection::vec(arb_op(&view), 0..=6);
            let editor_ops = proptest::collection::vec(arb_op(&d), 0..=3);
            (Just(d), Just(t.to_string()), Just(view), file_ops, editor_ops)
        })
        .prop_map(|(d, t, view, file_ops, editor_ops)| {
            // Ops one at a time, skipping the ones the generator made invalid on purpose.
            let edited = representable(file_ops)
                .into_iter()
                .fold(view, |d, op| apply_batch(&d, &[op]).map(|a| a.doc).unwrap_or(d));
            let mut text = print(&edited, &Default::default());
            if t != MAIN_TIMELINE {
                text = text.replacen("  <timeline ", &format!("  <timeline id=\"{t}\" "), 1);
            }
            (d, t, text, representable(editor_ops))
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..ProptestConfig::default() })]

    /// Applying one timeline's file never changes another timeline: its tracks, their order, its items, its
    /// settings, and (for a file other than the main one) the markers.
    #[test]
    fn a_scoped_apply_never_changes_another_timeline((base, t, text, editor) in arb_scoped()) {
        let current = apply_batch(&base, &editor).map(|a| a.doc).unwrap_or_else(|_| base.clone());
        for prefer in [Prefer::File, Prefer::Editor] {
            let Ok((_, after)) = apply(&text, &base, &current, prefer) else { continue };
            for other in TIMELINES.iter().filter(|o| **o != t) {
                prop_assert_eq!(content(&after, other), content(&current, other), "timeline {} changed by a file of {}", other, t);
            }
            if t != MAIN_TIMELINE {
                prop_assert_eq!(&after.project.markers, &current.project.markers);
                prop_assert_eq!(&after.project.aspect_ratio, &current.project.aspect_ratio);
            }
        }
    }
}

/// The property above is not vacuous: most generated files apply, and many change their timeline.
#[test]
fn the_scoped_property_exercises_real_edits() {
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let (mut applied, mut changed, n) = (0, 0, 300);
    for _ in 0..n {
        let (base, _t, text, editor) = arb_scoped().new_tree(&mut runner).unwrap().current();
        let current = apply_batch(&base, &editor).map(|a| a.doc).unwrap_or_else(|_| base.clone());
        if let Ok((p, _)) = apply(&text, &base, &current, Prefer::File) {
            applied += 1;
            changed += usize::from(!p.ops.is_empty());
        }
    }
    assert!(applied * 10 >= n * 7, "only {applied} of {n} applied");
    assert!(changed * 10 >= n * 5, "only {changed} of {n} changed something");
}
