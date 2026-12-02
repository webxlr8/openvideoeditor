//! Multicam planners (add-timelines-nesting-and-multicam tasks 3.1–3.3): group creation, angle switching with the
//! coverage refusal and joins only at planner seams, the program cut, and the properties that switching keeps program
//! timing and that a switch followed by the switch back restores the original items. `OVE_PROPTEST_CASES` sets the
//! case count (default 1,000).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_edit::multicam::{Member, Switch, create_group, program_cut, switch};
use proptest::prelude::*;
use serde_json::json;

const S: i64 = 1_000_000;

fn member(t: &str, video: bool, role: &str, label: &str, end: f64) -> Vec<Op> {
    let kind = if video { "video" } else { "audio" };
    vec![
        Op::AddTrack {
            track: json!({"id": t, "name": label, "order": 1, "type": kind, "timelineId": "tl_cam", "role": role, "label": label}),
        },
        Op::AddItem {
            item: json!({"id": format!("i_{t}"), "trackId": t, "type": kind, "startTime": 0, "endTime": end, "mediaItemId": format!("m_{t}")}),
        },
    ]
}

/// Group tl_cam: angles a and b (0–60 s), c stopped at 32 s, mic lav; program P over [0, 60) showing a.
fn doc() -> Document {
    let mut ops = vec![
        Op::AddTimeline { timeline: json!({"id": "tl_cam", "name": "Cams", "kind": "multicam"}) },
        Op::AddTrack { track: json!({"id": "v", "name": "Program", "order": 0, "type": "video"}) },
    ];
    for m in ["a", "b", "c", "lav"] {
        let kind = if m == "lav" { "audio" } else { "video" };
        ops.push(Op::AddMedia {
            media: json!({"id": format!("m_{m}"), "data": {"type": kind, "duration": 70}}),
            entry: None,
        });
    }
    ops.extend(member("a", true, "both", "Wide", 60.0));
    ops.extend(member("b", true, "both", "Close", 60.0));
    ops.extend(member("c", true, "angle", "Side", 32.0));
    ops.extend(member("lav", false, "mic", "Lav", 70.0));
    ops.push(Op::AddItem {
        item: json!({"id": "P", "trackId": "v", "type": "multicam", "startTime": 0, "endTime": 60, "timeline": "tl_cam",
            "angle": "a", "audio": ["lav"]}),
    });
    apply_batch(&Document::new("p", "P", 1), &ops).unwrap().doc
}

fn sw(angle: &str, from: f64, to: f64) -> Switch {
    Switch {
        angle: Some(angle.into()),
        from: (from * S as f64) as i64,
        to: Some((to * S as f64) as i64),
        ..Switch::default()
    }
}

#[test]
fn switching_for_four_seconds_splits_and_changes_one_field() {
    let d = doc();
    let p = switch(&d, &sw("b", 30.0, 34.0)).unwrap();
    let cut = program_cut(&p.result, "tl_main");
    let shown: Vec<(f64, f64, &str)> = cut.iter().map(|c| (c.start, c.end, c.angle.as_str())).collect();
    assert_eq!(shown, [(0.0, 30.0, "a"), (30.0, 34.0, "b"), (34.0, 60.0, "a")]);
    assert_eq!(cut[1].angle_label, "Close");
    assert_eq!(cut[1].audio_labels, ["Lav"]);
    // One batch, and the middle piece plays the group from 30 s.
    assert!(apply_batch(&d, &p.ops).is_ok());
    let mid = p.result.item(&cut[1].item).unwrap();
    assert_eq!(mid.time_field("trimStart"), 30 * S);
    // Labels and member numbers name angles too.
    let by_label = switch(&d, &sw("Close", 30.0, 34.0)).unwrap();
    assert!(by_label.result.content_eq(&p.result));
    let by_number = switch(&d, &sw("2", 30.0, 34.0)).unwrap();
    assert!(by_number.result.content_eq(&p.result));
}

#[test]
fn switching_back_restores_the_original_items() {
    let d = doc();
    let p = switch(&d, &sw("b", 30.0, 34.0)).unwrap();
    let back = switch(&p.result, &sw("a", 30.0, 34.0)).unwrap();
    assert!(back.result.content_eq(&d), "{:?}", back.ops);
    // A wider switch back joins every piece too.
    let wide = switch(&p.result, &sw("a", 20.0, 40.0)).unwrap();
    assert!(wide.result.content_eq(&d));
}

#[test]
fn an_angle_without_footage_in_the_range_is_refused() {
    let d = doc();
    let e = switch(&d, &sw("c", 30.0, 34.0)).unwrap_err();
    assert_eq!(e.code, "multicam.noCoverage");
    assert!(e.message.contains("32.000s–34.000s"), "{}", e.message);
    assert!(switch(&d, &sw("c", 10.0, 20.0)).is_ok());
    assert_eq!(switch(&d, &sw("nobody", 10.0, 20.0)).unwrap_err().code, "multicam.angle.exists");
}

#[test]
fn switching_at_the_playhead_runs_to_the_end_of_the_piece() {
    let d = doc();
    let p = switch(&d, &Switch { angle: Some("b".into()), from: 45 * S, ..Switch::default() }).unwrap();
    let cut = program_cut(&p.result, "tl_main");
    assert_eq!(cut.iter().map(|c| (c.start, c.angle.as_str())).collect::<Vec<_>>(), [(0.0, "a"), (45.0, "b")]);
    // Audio members switch the same way.
    let a = switch(&d, &Switch { audio: Some(vec!["a".into()]), from: 10 * S, to: Some(20 * S), ..Switch::default() })
        .unwrap();
    assert_eq!(program_cut(&a.result, "tl_main")[1].audio, ["a"]);
}

#[test]
fn creating_a_group_places_members_and_a_program_item() {
    let mut ops = vec![];
    for (m, kind) in [("x", "video"), ("y", "video"), ("z", "audio")] {
        ops.push(Op::AddMedia {
            media: json!({"id": m, "data": {"type": kind, "fileName": format!("{m}.mov"), "duration": 10, "hasAudio": true}}),
            entry: None,
        });
    }
    let d = apply_batch(&Document::new("p", "P", 1), &ops).unwrap().doc;
    let members: Vec<Member> = ["x", "y", "z"].iter().map(|m| Member::of(&d, m).unwrap()).collect();
    let g = create_group(&d, "Interview", &members, true).unwrap();
    let r = &g.plan.result;
    assert_eq!(g.timeline, "tl_interview");
    assert!(r.timeline("tl_interview").unwrap().is_multicam());
    let roles: Vec<&str> = r.timeline_tracks("tl_interview").iter().map(|t| t.role()).collect();
    assert_eq!(roles, ["both", "both", "mic"]);
    let cut = program_cut(r, "tl_main");
    assert_eq!(cut.len(), 1);
    assert_eq!(cut[0].angle_label, "x");
    assert_eq!(cut[0].audio_labels, ["z"]);
    assert_eq!(create_group(&d, "One", &members[..1], false).unwrap_err().code, "multicam.members");
}

// ------------------------------------------------------------------------------------------------ properties

fn cases() -> u32 {
    std::env::var("OVE_PROPTEST_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(1_000)
}

/// A switch on the 30 fps grid: angle a or b, from and to in frames within 0–60 s.
fn arb_switch() -> impl Strategy<Value = Switch> {
    (prop::sample::select(vec!["a", "b"]), 0i64..1800, 1i64..600).prop_map(|(a, f, len)| {
        let frame = S / 30;
        Switch { angle: Some(a.into()), from: f * frame, to: Some((f + len).min(1800) * frame), ..Switch::default() }
    })
}

/// The program pieces tile [0, 60) and every piece plays the group in sync (start − in point is 0).
fn keeps_timing(d: &Document) -> Result<(), TestCaseError> {
    let mut pieces: Vec<_> = d.timeline_items("tl_main").into_iter().filter(|i| i.kind == "multicam").collect();
    pieces.sort_by_key(|i| i.start);
    let mut at = 0;
    for p in pieces {
        prop_assert_eq!(p.start, at);
        prop_assert_eq!(p.start - p.time_field("trimStart"), 0);
        at = p.end;
    }
    prop_assert_eq!(at, 60 * S);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..ProptestConfig::default() })]

    /// Any sequence of switches keeps the program's timing: the pieces cover the same time and stay in sync.
    #[test]
    fn switching_keeps_program_timing(switches in proptest::collection::vec(arb_switch(), 1..8)) {
        let mut d = doc();
        for s in &switches {
            if let Ok(p) = switch(&d, s) {
                d = p.result;
            }
            keeps_timing(&d)?;
        }
    }

    /// A switch, then the switch back to the original angle over the same range, gives back the original items.
    #[test]
    fn switch_then_switch_back_restores_the_items(s in arb_switch()) {
        let d = doc();
        let there = switch(&d, &s).unwrap();
        let back = switch(&there.result, &Switch { angle: Some("a".into()), ..s.clone() }).unwrap();
        prop_assert!(back.result.content_eq(&d));
    }
}
