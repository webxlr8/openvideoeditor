//! Nested timelines in rendering (add-timelines-nesting-and-multicam tasks 2.2 and 3.1): the frames inside a nest
//! match the child timeline rendered at the same times, a nest of another aspect ratio is fitted, a multicam program
//! item shows only its angle and plays only its audio members, nested sound lands at the mapped times, the nested
//! frame cache is used, and only the main timeline renders at the top level. The 3-level benchmark is
//! `cargo test -p ove-render --release --test nest -- --ignored --nocapture`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

#[path = "../../../tests/media/fixtures.rs"]
mod fixtures;

use std::path::{Path, PathBuf};
use std::process::Command;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_core::schema::MAIN_TIMELINE;
use ove_render::Renderer;
use ove_render::audio::Mixer;
use ove_render::canvas::Rgba;
use serde_json::{Value, json};

fn add(doc: &Document, ops: Vec<Op>) -> Document {
    apply_batch(doc, &ops).unwrap().doc
}

fn text(id: &str, track: &str, start: f64, end: f64, words: &str, color: &str, x: f64) -> Op {
    Op::AddItem {
        item: json!({"id": id, "trackId": track, "type": "text", "startTime": start, "endTime": end,
            "textContent": words, "color": color, "fontSize": 90, "backgroundColor": color, "backgroundOpacity": 1,
            "transform": {"x": x, "y": 0}}),
    }
}

fn track(id: &str, order: usize, kind: &str, timeline: &str) -> Op {
    let mut t = json!({"id": id, "name": id, "order": order, "type": kind});
    if timeline != MAIN_TIMELINE {
        t["timelineId"] = json!(timeline);
    }
    Op::AddTrack { track: t }
}

/// The main timeline nests tl_b over [1, 4) from its time 2; tl_b holds two titles.
fn nested(aspect_b: &str) -> Document {
    let d = Document::new("p", "Nest", 1);
    add(
        &d,
        vec![
            Op::AddTimeline { timeline: json!({"id": "tl_b", "name": "B", "aspectRatio": aspect_b}) },
            track("v", 0, "video", MAIN_TIMELINE),
            track("b1", 1, "video", "tl_b"),
            track("b2", 2, "video", "tl_b"),
            text("ti", "b1", 0.0, 6.0, "TOP", "#ff3030", -300.0),
            text("tj", "b2", 2.5, 6.0, "LOW", "#30ff30", 300.0),
            Op::AddItem {
                item: json!({"id": "n", "trackId": "v", "type": "nest", "startTime": 1, "endTime": 4, "trimStart": 2,
                "timeline": "tl_b"}),
            },
        ],
    )
}

/// A timeline's view as a project of its own (what the child looks like rendered alone).
fn alone(doc: &Document, timeline: &str) -> Document {
    let mut v = doc.timeline_view(timeline);
    v.project.timelines = ove_core::model::Timeline::main_only();
    v
}

fn max_diff(a: &Rgba, b: &Rgba) -> u8 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    a.data.iter().zip(&b.data).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
}

fn px(img: &Rgba, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.w + x) * 4) as usize;
    [img.data[i], img.data[i + 1], img.data[i + 2], img.data[i + 3]]
}

#[test]
fn frames_inside_a_nest_match_the_child_timeline_at_the_same_times() {
    let doc = nested("16:9");
    let child = alone(&doc, "tl_b");
    let mut r = Renderer::new(None, 180);
    let mut direct = Renderer::new(None, 180);
    for (t, child_t) in [(1_000_000, 2_000_000), (1_600_000, 2_600_000), (3_900_000, 4_900_000)] {
        let a = r.render(&doc, t);
        let b = direct.render(&child, child_t);
        assert!(a.data.chunks(4).filter(|p| p[..3] != [0, 0, 0]).count() > 500, "at {t}: the nest draws something");
        assert!(max_diff(&a, &b) <= 2, "at {t}: differs by {}", max_diff(&a, &b));
    }
    // Outside the nest the main timeline shows nothing of tl_b.
    let empty = r.render(&doc, 4_500_000);
    assert!(empty.data.chunks(4).all(|p| p[..3] == [0, 0, 0]));
    // And tl_b's tracks never draw at the top level.
    let none = r.render(&doc, 500_000);
    assert!(none.data.chunks(4).all(|p| p[..3] == [0, 0, 0]));
}

#[test]
fn a_nest_of_another_aspect_ratio_is_fitted_into_the_frame() {
    let doc = add(
        &nested("9:16"),
        vec![Op::UpdateItem {
            id: "ti".into(),
            set: json!({"transform": {"x": 0, "y": 0}, "fontSize": 300}).as_object().unwrap().clone(),
        }],
    );
    let mut r = Renderer::new(None, 180);
    let f = r.render(&doc, 1_500_000);
    // Pillarboxed: a 9:16 frame 180 high is 102 wide in the middle of 320.
    assert_eq!(px(&f, 5, 90)[..3], [0, 0, 0]);
    assert_eq!(px(&f, 314, 90)[..3], [0, 0, 0]);
    assert!(f.data.chunks(4).any(|p| p[0] > 200 && p[1] < 100), "the title shows inside the nest");
}

#[test]
fn nested_frames_are_cached_by_time_and_subtree() {
    let doc = nested("16:9");
    let mut r = Renderer::new(None, 180);
    r.render(&doc, 2_000_000);
    r.render(&doc, 2_000_000);
    assert_eq!((r.nests.drawn, r.nests.reused), (1, 1));
    // An edit inside the child timeline changes its subtree: drawn again.
    let edited = add(
        &doc,
        vec![Op::UpdateItem { id: "ti".into(), set: json!({"color": "#3030ff"}).as_object().unwrap().clone() }],
    );
    r.render(&edited, 2_000_000);
    assert_eq!(r.nests.drawn, 2);
    // An edit in the main timeline only does not.
    let main_only = add(&edited, vec![track("v2", 3, "video", MAIN_TIMELINE)]);
    r.render(&main_only, 2_000_000);
    assert_eq!(r.nests.drawn, 2);
}

/// A multicam group with two angles (titles at different places) and a program item showing angle a2.
fn multicam() -> Document {
    let d = Document::new("p", "Multicam", 1);
    add(
        &d,
        vec![
            Op::AddTimeline { timeline: json!({"id": "tl_cam", "name": "Cams", "kind": "multicam"}) },
            track("v", 0, "video", MAIN_TIMELINE),
            track("a1", 1, "video", "tl_cam"),
            track("a2", 2, "video", "tl_cam"),
            Op::UpdateTrack { id: "a1".into(), set: json!({"role": "angle"}).as_object().unwrap().clone() },
            Op::UpdateTrack { id: "a2".into(), set: json!({"role": "both"}).as_object().unwrap().clone() },
            text("c1", "a1", 0.0, 10.0, "ONE", "#ff3030", -300.0),
            text("c2", "a2", 0.0, 10.0, "TWO", "#30ff30", 300.0),
            Op::AddItem {
                item: json!({"id": "prog", "trackId": "v", "type": "multicam", "startTime": 0, "endTime": 5,
                "timeline": "tl_cam", "angle": "a2"}),
            },
        ],
    )
}

#[test]
fn a_program_item_shows_only_its_angle() {
    let doc = multicam();
    let mut r = Renderer::new(None, 180);
    let f = r.render(&doc, 1_000_000);
    assert!(f.data.chunks(4).any(|p| p[1] > 200 && p[0] < 100), "angle a2's green title shows");
    assert!(!f.data.chunks(4).any(|p| p[0] > 200 && p[1] < 100), "angle a1's red title does not");
    let mut only = alone(&doc, "tl_cam");
    only.project.items.remove("c1");
    let want = Renderer::new(None, 180).render(&only, 1_000_000);
    assert!(max_diff(&f, &want) <= 2);
    let switched =
        add(&doc, vec![Op::UpdateItem { id: "prog".into(), set: json!({"angle": "a1"}).as_object().unwrap().clone() }]);
    let g = r.render(&switched, 1_000_000);
    assert!(max_diff(&f, &g) > 50, "switching the angle changes the picture");
}

// ------------------------------------------------------------------------------------------------ sound

fn tone(dir: &Path, name: &str, freq: u32, secs: u32) -> Option<PathBuf> {
    let ff = fixtures::fixture_ffmpeg();
    if !fixtures::require_tool(&ff, "it makes the test tones; set OVE_FIXTURE_FFMPEG") {
        return None;
    }
    let out = dir.join(name);
    let wave = format!("0.25*sin(2*PI*{freq}*t)");
    let src = format!("aevalsrc={wave}|{wave}:s=48000:d={secs}");
    let st = Command::new(ff)
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", &src, "-c:a", "pcm_s16le"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(st.success());
    Some(out)
}

fn media(id: &str, path: &Path) -> Op {
    Op::AddMedia {
        media: json!({"id": id, "data": {"type": "audio", "fileName": format!("{id}.wav"), "duration": 8, "hasAudio": true}}),
        entry: Some(json!({"mediaId": id, "nativePath": path.display().to_string(), "ownedByBundle": false})),
    }
}

fn rms(v: &[f32]) -> f32 {
    (v.iter().map(|s| s * s).sum::<f32>() / v.len().max(1) as f32).sqrt()
}

#[test]
fn nested_sound_plays_at_the_mapped_times() {
    let dir = tempfile::tempdir().unwrap();
    let Some(a) = tone(dir.path(), "a.wav", 440, 8) else { return };
    let d = Document::new("p", "Nested sound", 1);
    let doc = add(
        &d,
        vec![
            media("ma", &a),
            Op::AddTimeline { timeline: json!({"id": "tl_b", "name": "B"}) },
            track("v", 0, "video", MAIN_TIMELINE),
            track("bt", 1, "audio", "tl_b"),
            Op::AddItem {
                item: json!({"id": "s", "trackId": "bt", "type": "audio", "startTime": 1, "endTime": 7, "trimStart": 0.5, "mediaItemId": "ma"}),
            },
            Op::AddItem {
                item: json!({"id": "n", "trackId": "v", "type": "nest", "startTime": 2, "endTime": 5, "trimStart": 1.5,
                "timeline": "tl_b", "volume": 50}),
            },
        ],
    );
    let child = alone(&doc, "tl_b");
    let n = 4_800;
    // Main 3.0 s is tl_b 2.5 s.
    let got = Mixer::new(None).mix_raw(&doc, 3_000_000, n);
    let want = Mixer::new(None).mix_raw(&child, 2_500_000, n);
    let diff = got.iter().zip(&want).map(|(g, w)| (g - w * 0.5).abs()).fold(0f32, f32::max);
    assert!(rms(&got) > 0.05 && diff < 1e-4, "rms {} diff {diff}", rms(&got));
    // Before the nest, and at the top level, tl_b is silent.
    assert!(rms(&Mixer::new(None).mix_raw(&doc, 1_000_000, n)) < 1e-6);
    // The child item starts at tl_b 1 s = main 1.5 s, but the nest starts at 2 s: the first half second is cut.
    assert!(rms(&Mixer::new(None).mix_raw(&doc, 1_600_000, n)) < 1e-6);
}

#[test]
fn a_program_item_plays_its_audio_members() {
    let dir = tempfile::tempdir().unwrap();
    let Some(a) = tone(dir.path(), "a.wav", 440, 8) else { return };
    let Some(b) = tone(dir.path(), "b.wav", 1000, 8) else { return };
    let d = Document::new("p", "Multicam sound", 1);
    let doc = add(
        &d,
        vec![
            media("ma", &a),
            media("mb", &b),
            Op::AddTimeline { timeline: json!({"id": "tl_cam", "name": "Cams", "kind": "multicam"}) },
            track("v", 0, "video", MAIN_TIMELINE),
            track("cam", 1, "audio", "tl_cam"),
            track("lav", 2, "audio", "tl_cam"),
            Op::UpdateTrack { id: "lav".into(), set: json!({"role": "mic"}).as_object().unwrap().clone() },
            Op::AddItem {
                item: json!({"id": "x", "trackId": "cam", "type": "audio", "startTime": 0, "endTime": 8, "mediaItemId": "ma"}),
            },
            Op::AddItem {
                item: json!({"id": "y", "trackId": "lav", "type": "audio", "startTime": 0, "endTime": 8, "mediaItemId": "mb"}),
            },
            Op::AddItem {
                item: json!({"id": "p", "trackId": "v", "type": "multicam", "startTime": 0, "endTime": 8,
                "timeline": "tl_cam", "angle": "cam", "audio": ["lav"]}),
            },
        ],
    );
    let n = 4_800;
    let got = Mixer::new(None).mix_raw(&doc, 1_000_000, n);
    let mut lav_only = alone(&doc, "tl_cam");
    lav_only.project.items.remove("x");
    let want = Mixer::new(None).mix_raw(&lav_only, 1_000_000, n);
    let diff = got.iter().zip(&want).map(|(g, w)| (g - w).abs()).fold(0f32, f32::max);
    assert!(rms(&got) > 0.05 && diff < 1e-4, "only the lav plays");
    // Without an audio list the angle's sound plays.
    let mut set = serde_json::Map::new();
    set.insert("audio".into(), Value::Array(vec![]));
    let angle = add(&doc, vec![Op::UnsetItemFields { id: "p".into(), fields: vec!["audio".into()] }]);
    let got = Mixer::new(None).mix_raw(&angle, 1_000_000, n);
    let mut cam_only = alone(&doc, "tl_cam");
    cam_only.project.items.remove("y");
    let want = Mixer::new(None).mix_raw(&cam_only, 1_000_000, n);
    assert!(got.iter().zip(&want).all(|(g, w)| (g - w).abs() < 1e-4));
}

// ------------------------------------------------------------------------------------------------ benchmark

/// Three levels of nesting: main → l1 → l2 → l3, each level a title plus the next nest, against the same titles
/// flat on one timeline. Prints ms per frame for both, at 1080 lines on the CPU backend.
#[test]
#[ignore = "benchmark; run with --release --ignored --nocapture"]
fn bench_three_levels_of_nesting() {
    let d = Document::new("p", "Bench", 1);
    let mut ops = vec![track("v", 0, "video", MAIN_TIMELINE), track("v_t", 1, "video", MAIN_TIMELINE)];
    let mut flat = vec![];
    for (lvl, name) in ["l1", "l2", "l3"].iter().enumerate() {
        ops.push(Op::AddTimeline { timeline: json!({"id": name, "name": name}) });
        ops.push(track(&format!("{name}_n"), 2 + lvl * 2, "video", name));
        ops.push(track(&format!("{name}_t"), 3 + lvl * 2, "video", name));
        ops.push(text(
            &format!("{name}_title"),
            &format!("{name}_t"),
            0.0,
            60.0,
            name,
            "#ff8030",
            -200.0 + 150.0 * lvl as f64,
        ));
        flat.push(text(&format!("{name}_title"), "v_t", 0.0, 60.0, name, "#ff8030", -200.0 + 150.0 * lvl as f64));
        let parent = if lvl == 0 { "v".to_string() } else { format!("{}_n", ["l1", "l2", "l3"][lvl - 1]) };
        ops.push(Op::AddItem {
            item: json!({"id": format!("n_{name}"), "trackId": parent, "type": "nest", "startTime": 0, "endTime": 60, "timeline": name}),
        });
    }
    let doc = add(&d, ops);
    let flat_doc = add(&d, [vec![track("v_t", 0, "video", MAIN_TIMELINE)], flat].concat());
    let frames = 30;
    let time = |doc: &Document| {
        let mut r = Renderer::new(None, 1080);
        r.render(doc, 0);
        let t = std::time::Instant::now();
        for f in 1..=frames {
            r.render(doc, f * 40_000);
        }
        (t.elapsed().as_secs_f64() * 1000.0 / frames as f64, r.nests.drawn, r.nests.reused)
    };
    let (nested, drawn, reused) = time(&doc);
    let (flat, _, _) = time(&flat_doc);
    println!(
        "3-level nest: {nested:.2} ms/frame; flat: {flat:.2} ms/frame; nested frames drawn {drawn}, reused {reused}"
    );
}
