//! Lottie items (add-viewer-interaction-and-text-fills task 5.2): drawn from the vectors at the output size, the same
//! bytes every time, with `speed`, `loop`, `holdLast` and colour slots; sharp at 300 % in a 4K frame; and timed on
//! this machine.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::Path;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_render::{Renderer, Rgba};
use serde_json::{Value, json};

/// A 200x200, 30-frame (1 s) animation: a 40 px square whose fill is colour slot `fill` (red) slides from x 60 to 140.
const SLIDE: &str = r#"{"v":"5.7.0","fr":30,"ip":0,"op":30,"w":200,"h":200,"layers":[
    {"ty":4,"ind":1,"ip":0,"op":30,"st":0,"ks":{
        "o":{"a":0,"k":100},"r":{"a":0,"k":0},"s":{"a":0,"k":[100,100]},"a":{"a":0,"k":[0,0]},
        "p":{"a":1,"k":[{"t":0,"s":[60,100],"i":{"x":[1],"y":[1]},"o":{"x":[0],"y":[0]}},{"t":29,"s":[140,100]}]}},
     "shapes":[{"ty":"gr","it":[
        {"ty":"rc","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[40,40]},"r":{"a":0,"k":0}},
        {"ty":"fl","c":{"a":0,"k":[1,0,0,1],"sid":"fill"},"o":{"a":0,"k":100}},
        {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]}]}],
    "slots":{"fill":{"p":{"a":0,"k":[1,0,0,1]}}}}"#;

fn doc(dir: &Path, fields: Value) -> Document {
    let file = dir.join("slide.json");
    std::fs::write(&file, SLIDE).unwrap();
    let mut item = json!({"id": "L", "trackId": "t", "type": "lottie", "startTime": 0, "endTime": 5,
        "mediaItemId": "m"});
    item.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    let ops = vec![
        Op::AddTrack { track: json!({"id": "t", "name": "Overlay", "order": 0, "type": "video"}) },
        Op::AddMedia {
            media: json!({"id": "m", "data": {"type": "lottie", "fileName": "slide.json", "duration": 1,
                "width": 200, "height": 200, "frameRate": 30}}),
            entry: Some(json!({"mediaId": "m", "nativePath": file.display().to_string(), "ownedByBundle": false})),
        },
        Op::AddItem { item },
    ];
    apply_batch(&Document::new("p", "Lottie", 1), &ops).unwrap().doc
}

/// Mean x of the red pixels (`None` when there are none).
fn red_x(img: &Rgba) -> Option<f64> {
    let (mut n, mut sum) = (0.0, 0.0);
    for y in 0..img.h {
        for x in 0..img.w {
            let p = img.px(x, y);
            if p[0] > 200 && p[1] < 60 && p[2] < 60 {
                n += 1.0;
                sum += x as f64;
            }
        }
    }
    (n > 0.0).then(|| sum / n)
}

fn at(d: &Document, t: f64) -> Rgba {
    Renderer::new(None, 360).render(d, (t * 1e6) as i64)
}

#[test]
fn frames_repeat_byte_for_byte_and_follow_the_animation() {
    let dir = tempfile::tempdir().unwrap();
    let d = doc(dir.path(), json!({}));
    let a = at(&d, 0.5);
    assert!(a == at(&d, 0.5), "the same frame is the same bytes");
    let (x0, x1) = (red_x(&at(&d, 0.0)).unwrap(), red_x(&at(&d, 0.9)).unwrap());
    assert!(x1 > x0 + 100.0, "the square slides right: {x0} → {x1}");
}

#[test]
fn hold_last_loop_and_speed() {
    let dir = tempfile::tempdir().unwrap();
    // Held (the default): seconds 1 to 5 show the last frame.
    let held = doc(dir.path(), json!({}));
    let last = at(&held, 29.0 / 30.0 + 0.001);
    assert!(at(&held, 3.0) == last && at(&held, 4.9) == last);
    // Not held: nothing after the end.
    let gone = doc(dir.path(), json!({"holdLast": false}));
    assert_eq!(red_x(&at(&gone, 3.0)), None);
    // Looped: 1.5 s shows frame 15, as 0.5 s does.
    let looped = doc(dir.path(), json!({"loop": true}));
    assert!(at(&looped, 1.5) == at(&looped, 0.5));
    // Twice as fast: 0.25 s shows what 0.5 s shows at normal speed.
    let fast = doc(dir.path(), json!({"speed": 2}));
    assert!(at(&fast, 0.25) == at(&held, 0.5));
}

#[test]
fn colour_slots_change_the_fill() {
    let dir = tempfile::tempdir().unwrap();
    let blue = doc(dir.path(), json!({"colorSlots": {"fill": "#0000ff"}}));
    let img = at(&blue, 0.0);
    assert_eq!(red_x(&img), None);
    assert!(img.data.chunks(4).any(|p| p[2] > 200 && p[0] < 60), "the square is blue");
}

/// The widest run of partly covered pixels across the square's left edge on its middle row.
fn edge_width(img: &Rgba) -> usize {
    let y = (0..img.h).max_by_key(|&y| (0..img.w).filter(|&x| img.px(x, y)[0] > 200).count()).unwrap();
    let mut run = 0;
    let mut best = 0;
    for x in 0..img.w {
        let r = img.px(x, y)[0];
        if r > 20 && r < 235 {
            run += 1;
            best = best.max(run);
        } else {
            run = 0;
        }
    }
    best
}

#[test]
fn sharp_at_three_times_in_a_4k_frame() {
    let dir = tempfile::tempdir().unwrap();
    let normal = Renderer::new(None, 2160).render(&doc(dir.path(), json!({})), 0);
    let big = Renderer::new(None, 2160).render(&doc(dir.path(), json!({"transform": {"scale": 3}})), 0);
    let (e1, e3) = (edge_width(&normal), edge_width(&big));
    // Upscaling a 100 % image 3x would blur the edge over about 3 pixels; drawn from the vectors it stays 1 pixel.
    assert!(e1 <= 1 && e3 <= 1, "edge widths {e1} (100 %) and {e3} (300 %)");
}

#[test]
fn frame_time_at_1080p() {
    // Measured here (Windows debug-optimised test build); the 4 ms target is for a release build on an M1.
    let dir = tempfile::tempdir().unwrap();
    let d = doc(dir.path(), json!({"transform": {"scale": 5}}));
    let file = std::fs::read(dir.path().join("slide.json")).unwrap();
    let _ = ove_graphics::lottie::render_frame(&file, 0.0, 1080, 1080, &[]).unwrap();
    let started = std::time::Instant::now();
    for i in 0..30 {
        ove_graphics::lottie::render_frame(&file, i as f32, 1080, 1080, &[]).unwrap();
    }
    let per = started.elapsed().as_secs_f64() * 1000.0 / 30.0;
    eprintln!("LOTTIE 1080x1080 frame (kept player): {per:.2} ms");
    drop(d);
}
