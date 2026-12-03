//! Compositor, audio and export on real (synthetic) media. Needs the ffmpeg CLI to make the media
//! (`OVE_FIXTURE_FFMPEG` or `ffmpeg` on PATH): without it the tests fail, unless
//! `OVE_ALLOW_MISSING_MEDIA_TOOLS=1` makes them print "skipped".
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
use std::sync::atomic::AtomicBool;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_render::{ExportSettings, Renderer, audio::Mixer, export};
use serde_json::{Value, json};

/// The ffmpeg used to *generate* fixtures (needs lavfi sources and encoders): `OVE_FIXTURE_FFMPEG`, else the system
/// `ffmpeg`. Not `OVE_FFMPEG_CLI`, which is the decode-reference CLI of the LGPL build and has no generators.
fn ffmpeg() -> String {
    fixtures::fixture_ffmpeg()
}

fn make(dir: &Path, name: &str, args: &[&str]) -> PathBuf {
    let out = dir.join(name);
    let st = Command::new(ffmpeg()).args(["-loglevel", "error", "-y"]).args(args).arg(&out).status().unwrap();
    assert!(st.success(), "ffmpeg failed for {name}");
    out
}

struct Fixture {
    _dir: tempfile::TempDir,
    doc: Document,
}

/// Main track: red [0,1) then blue [1,2) with a 0.5 s crossfade; a text item on top [0,2); an adjustment
/// (fully desaturated) over [2,3) on a green still.
fn fixture() -> Option<Fixture> {
    if !fixtures::require_tool(&ffmpeg(), "it makes the render fixtures; set OVE_FIXTURE_FFMPEG") {
        return None;
    }
    let d = tempfile::tempdir().unwrap();
    let red = make(
        d.path(),
        "red.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=320x180:r=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000",
            "-t",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
    );
    let blue = make(
        d.path(),
        "blue.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=320x180:r=25",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
    );
    let green = make(d.path(), "green.png", &["-f", "lavfi", "-i", "color=c=0x30c030:s=320x180", "-frames:v", "1"]);
    let media = |id: &str, p: &Path, kind: &str| Op::AddMedia {
        media: json!({"id": id, "data": {"type": kind, "fileName": p.file_name().unwrap().to_string_lossy(), "duration": 2, "hasAudio": kind == "video"}}),
        entry: Some(json!({"mediaId": id, "nativePath": p.display().to_string(), "ownedByBundle": false})),
    };
    let ops = vec![
        Op::SetAspectRatio { aspect_ratio: "16:9".into() },
        Op::AddTrack { track: json!({"id": "text", "name": "Text", "order": 0, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "fx", "name": "FX", "order": 1, "type": "adjustment"}) },
        Op::AddTrack { track: json!({"id": "main", "name": "Main", "order": 2, "type": "video"}) },
        media("mr", &red, "video"),
        media("mb", &blue, "video"),
        media("mg", &green, "image"),
        Op::AddItem {
            item: json!({"id": "r", "trackId": "main", "type": "video", "startTime": 0, "endTime": 1, "mediaItemId": "mr"}),
        },
        Op::AddItem {
            item: json!({"id": "b", "trackId": "main", "type": "video", "startTime": 1, "endTime": 2, "mediaItemId": "mb", "transitionIn": {"type": "crossfade", "duration": 0.5}}),
        },
        Op::AddItem {
            item: json!({"id": "g", "trackId": "main", "type": "image", "startTime": 2, "endTime": 3, "mediaItemId": "mg"}),
        },
        Op::AddItem {
            item: json!({"id": "t", "trackId": "text", "type": "text", "startTime": 0, "endTime": 0.8, "textContent": "HELLO", "fontSize": 200, "fontWeight": 700, "color": "#ffffff"}),
        },
        Op::AddItem {
            item: json!({"id": "a", "trackId": "fx", "type": "adjustment", "startTime": 2, "endTime": 3, "colorGrading": {"saturation": -1}}),
        },
    ];
    let doc = apply_batch(&Document::new("p", "Render", 1), &ops).unwrap().doc;
    Some(Fixture { _dir: d, doc })
}

fn near(a: [u8; 4], b: [u8; 3], tol: i32) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= tol)
}

#[test]
fn composites_cuts_crossfades_text_and_adjustments() {
    let Some(f) = fixture() else { return };
    let mut r = Renderer::new(None, 180);
    let frame = r.render(&f.doc, 900_000);
    assert_eq!((frame.w, frame.h), (320, 180));
    assert!(near(frame.px(10, 10), [255, 0, 0], 30), "red at 0.9 s: {:?}", frame.px(10, 10));
    // Crossfade midpoint: half red, half blue.
    let mid = r.render(&f.doc, 1_250_000).px(10, 10);
    assert!(near(mid, [128, 0, 128], 35), "crossfade midpoint {mid:?}");
    let after = r.render(&f.doc, 1_600_000).px(10, 10);
    assert!(near(after, [0, 0, 255], 30), "blue after the crossfade {after:?}");
    // Text: white ink in the middle while the text item is on screen.
    let with_text = r.render(&f.doc, 300_000);
    let white = with_text.data.chunks(4).filter(|p| p[0] > 230 && p[1] > 230 && p[2] > 230).count();
    assert!(white > 500, "text pixels {white}");
    // Adjustment desaturates the green still to grey.
    let graded = r.render(&f.doc, 2_500_000).px(160, 90);
    assert!(
        (graded[0] as i32 - graded[1] as i32).abs() <= 3 && (graded[1] as i32 - graded[2] as i32).abs() <= 3,
        "{graded:?}"
    );
    // Past the end: black.
    assert_eq!(r.render(&f.doc, 3_500_000).px(5, 5), [0, 0, 0, 255]);
}

#[test]
fn decoders_of_clips_left_behind_are_closed_and_reopen_when_needed() {
    let Some(f) = fixture() else { return };
    let mut r = Renderer::new(None, 180);
    // Play 0..3 s at 25 fps: red [0,1), blue [1,2) (crossfade), the green still [2,3).
    let mut open_at_0_9 = 0;
    for i in 0..75 {
        r.render(&f.doc, i * 40_000);
        if i == 22 {
            open_at_0_9 = r.sources.len();
        }
    }
    assert!(open_at_0_9 >= 1, "the red clip's decoder is open while it plays");
    // Hold on the still until the blue clip ended more than KEEP_DECODER_FRAMES frames ago: only the still is open.
    for _ in 0..10 {
        r.render(&f.doc, 2_960_000);
    }
    assert_eq!(r.sources.len(), 1, "decoders of clips no longer used are closed");
    // Going back reopens the red clip's decoder and shows its frame.
    assert!(near(r.render(&f.doc, 500_000).px(10, 10), [255, 0, 0], 30));
    // An idle preview gives everything back; the next frame is still right.
    r.release_media();
    assert!(r.sources.is_empty());
    assert!(near(r.render(&f.doc, 1_600_000).px(10, 10), [0, 0, 255], 30));
    assert_eq!(ove_render::render::KEEP_DECODER_FRAMES, 30);
}

#[test]
fn preview_render_speed() {
    let Some(f) = fixture() else { return };
    let mut r = Renderer::new(None, 540);
    let t = std::time::Instant::now();
    let n = 50;
    for i in 0..n {
        r.render(&f.doc, i * 40_000);
    }
    let fps = n as f64 / t.elapsed().as_secs_f64();
    eprintln!("PERF render 960x540 (1 video layer + text): {fps:.0} fps");
}

fn rms(v: &[f32]) -> f32 {
    (v.iter().map(|s| s * s).sum::<f32>() / v.len().max(1) as f32).sqrt()
}

#[test]
fn audio_mix_levels_and_mutes() {
    let Some(f) = fixture() else { return };
    let mut m = Mixer::new(None);
    let base = rms(&m.mix(&f.doc, 200_000, 4800));
    assert!(base > 0.05, "sine audible: {base}");
    let louder = apply_batch(
        &f.doc,
        &[Op::UpdateItem { id: "r".into(), set: json!({"volume": 200}).as_object().unwrap().clone() }],
    )
    .unwrap()
    .doc;
    let mut m2 = Mixer::new(None);
    let l = rms(&m2.mix(&louder, 200_000, 4800));
    assert!((l / base - 2.0).abs() < 0.1, "200 % doubles the level: {base} → {l}");
    let muted = apply_batch(
        &f.doc,
        &[Op::UpdateTrack { id: "main".into(), set: json!({"muted": true}).as_object().unwrap().clone() }],
    )
    .unwrap()
    .doc;
    assert_eq!(rms(&Mixer::new(None).mix(&muted, 200_000, 4800)), 0.0);
    // Blue clip carries silence.
    assert!(rms(&Mixer::new(None).mix(&f.doc, 1_600_000, 4800)) < 1e-3);
    // Sequential blocks continue seamlessly (no restart clicks): consecutive reads equal one long read.
    let mut a = Mixer::new(None);
    let mut joined = a.mix(&f.doc, 100_000, 1024);
    joined.extend(a.mix(&f.doc, 100_000 + 1024 * 1_000_000 / 48_000, 1024));
    let one = Mixer::new(None).mix(&f.doc, 100_000, 2048);
    let diff = joined.iter().zip(&one).map(|(x, y)| (x - y).abs()).fold(0f32, f32::max);
    assert!(diff < 0.02, "block joins differ by {diff}");
}

fn ffprobe() -> String {
    let ff = ffmpeg();
    match ff.rsplit_once("ffmpeg") {
        Some((dir, rest)) => format!("{dir}ffprobe{rest}"),
        None => "ffprobe".into(),
    }
}

fn probe(path: &Path) -> Value {
    let bin = ffprobe();
    let out = Command::new(bin)
        .args(["-v", "error", "-show_entries", "format=duration:stream=codec_type,width,height", "-of", "json"])
        .arg(path)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn export_round_trip() {
    let Some(f) = fixture() else { return };
    if !fixtures::require_tool(&ffprobe(), "it checks exported files") {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("out.mp4");
    let mut last = 0.0;
    let res =
        export(&f.doc, None, &out, &ExportSettings::h264(180, 25), &AtomicBool::new(false), |p| last = p.fraction)
            .unwrap();
    assert_eq!(last, 1.0);
    assert_eq!((res.width, res.height, res.frames), (320, 180, 75));
    eprintln!(
        "PERF export 320x180 3 s with {:?}: {:.2} s ({:.0}× real time)",
        res.video_encoder,
        res.seconds_taken,
        3.0 / res.seconds_taken
    );
    let p = probe(&out);
    let dur: f64 = p["format"]["duration"].as_str().unwrap().parse().unwrap();
    assert!((dur - 3.0).abs() < 0.1, "duration {dur}");
    let streams = p["streams"].as_array().unwrap();
    assert!(streams.iter().any(|s| s["codec_type"] == "audio"));
    let v = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!((v["width"].as_u64(), v["height"].as_u64()), (Some(320), Some(180)));
    // Frame at 1.7 s is blue.
    let raw = Command::new(ffmpeg())
        .args(["-v", "error", "-ss", "1.7", "-i"])
        .arg(&out)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap()
        .stdout;
    let px = [raw[0], raw[1], raw[2], 255];
    assert!(near(px, [0, 0, 255], 40), "exported frame at 1.7 s: {px:?}");
    // Pending placeholders refuse export.
    let pending = apply_batch(
        &f.doc,
        &[Op::AddItem {
            item: json!({"id": "p", "trackId": "main", "type": "video", "startTime": 3, "endTime": 4, "pending": true}),
        }],
    )
    .unwrap()
    .doc;
    let e =
        export(&pending, None, &d.path().join("x.mp4"), &ExportSettings::default(), &AtomicBool::new(false), |_| {})
            .unwrap_err();
    assert!(e.to_string().contains("pending"), "{e}");
    // Cancel removes the partial file.
    let cancel = AtomicBool::new(true);
    let c = export(&f.doc, None, &d.path().join("c.mp4"), &ExportSettings::h264(180, 25), &cancel, |_| {});
    assert!(matches!(c, Err(ove_render::ExportError::Cancelled)));
    assert!(!d.path().join("c.mp4").exists());
}

fn with(doc: &Document, ops: Vec<Op>) -> Document {
    apply_batch(doc, &ops).unwrap().doc
}

fn set(id: &str, v: Value) -> Op {
    Op::UpdateItem { id: id.into(), set: v.as_object().unwrap().clone() }
}

#[test]
fn transitions_effects_layouts_shaders_and_grades() {
    let Some(f) = fixture() else { return };
    let mut r = Renderer::new(None, 180);
    // Wipe left half way: the right side already shows the incoming blue, the left still the outgoing red.
    let wipe = with(&f.doc, vec![set("b", json!({"transitionIn": {"type": "wipe-left", "duration": 0.5}}))]);
    let fr = r.render(&wipe, 1_250_000);
    assert!(
        near(fr.px(310, 90), [0, 0, 255], 40) && near(fr.px(10, 90), [255, 0, 0], 40),
        "wipe {:?} {:?}",
        fr.px(310, 90),
        fr.px(10, 90)
    );
    // Push left half way: incoming on the right half, outgoing pushed to the left half.
    let push =
        with(&f.doc, vec![set("b", json!({"transitionIn": {"type": "push", "direction": "left", "duration": 0.5}}))]);
    let fr = r.render(&push, 1_250_000);
    assert!(near(fr.px(250, 90), [0, 0, 255], 40) && near(fr.px(60, 90), [255, 0, 0], 40), "push");
    // Film burn adds light at the middle of the transition.
    let burn = with(&f.doc, vec![set("b", json!({"transitionIn": {"type": "film-burn", "duration": 0.5}}))]);
    let lit: u32 = r.render(&burn, 1_250_000).data.chunks(4).map(|p| p[1] as u32).sum();
    assert!(lit > 320 * 180 * 10, "film burn brightens: {lit}");
    // Layout: the red clip in the right slot of a side-by-side split leaves the left half black.
    let lay = with(&f.doc, vec![set("r", json!({"layout": {"preset": "split-horizontal", "slot": 1}}))]);
    let fr = r.render(&lay, 900_000);
    assert!(near(fr.px(10, 90), [0, 0, 0], 5) && near(fr.px(240, 90), [255, 0, 0], 40), "layout");
    // Per-item effect: duotone maps the red's dark luma to the bluish shadow colour.
    let fx = with(&f.doc, vec![set("r", json!({"effects": [{"id": "e", "type": "duotone"}]}))]);
    let p = r.render(&fx, 900_000).px(160, 90);
    assert!(p[2] > p[0], "duotone {p:?}");
    // Shader item over everything: a background generator replaces the picture.
    let sh = with(
        &f.doc,
        vec![
            Op::AddTrack { track: json!({"id": "sh", "name": "Shader", "order": 0, "type": "video"}) },
            Op::AddItem {
                item: json!({"id": "s", "trackId": "sh", "type": "shader", "startTime": 0, "endTime": 1,
                    "shaderComposition": {"template": "stripes", "amount": 100,
                        "params": {"colorA": [0, 1, 0], "colorB": [0, 1, 0]}}}),
            },
        ],
    );
    assert!(near(r.render(&sh, 900_000).px(160, 90), [0, 255, 0], 5), "shader item");
    // Grade: a black-and-white look LUT on the green still (with the adjustment layer's own grade removed).
    let g = with(
        &f.doc,
        vec![
            set("a", json!({"colorGrading": {"saturation": 0}})),
            set("g", json!({"colorGrade": {"lut": {"preset": "black-and-white", "intensity": 1}}})),
        ],
    );
    let p = r.render(&g, 2_500_000).px(160, 90);
    assert!((p[0] as i32 - p[2] as i32).abs() <= 4 && p[1] < 200, "black and white {p:?}");
    // audio-fade ramps the sound in, and leaves the picture alone.
    let af = with(&f.doc, vec![set("r", json!({"transitionIn": {"type": "audio-fade", "duration": 1}}))]);
    let quiet = rms(&Mixer::new(None).mix(&af, 50_000, 2400));
    let full = rms(&Mixer::new(None).mix(&f.doc, 50_000, 2400));
    assert!(quiet < full * 0.2, "audio fade {quiet} vs {full}");
    assert!(near(r.render(&af, 100_000).px(10, 170), [255, 0, 0], 30));
}

/// A timeline holding one HDR clip from the test-media matrix.
fn hdr_doc(name: &str) -> Option<Document> {
    if !fixtures::media_ready() {
        return None;
    }
    let path = fixtures::media(name);
    let ops = vec![
        Op::SetAspectRatio { aspect_ratio: "16:9".into() },
        Op::AddTrack { track: json!({"id": "main", "name": "Main", "order": 0, "type": "video"}) },
        Op::AddMedia {
            media: json!({"id": "m", "data": {"type": "video", "fileName": name, "duration": 1, "hasAudio": false}}),
            entry: Some(json!({"mediaId": "m", "nativePath": path.display().to_string(), "ownedByBundle": false})),
        },
        Op::AddItem {
            item: json!({"id": "v", "trackId": "main", "type": "video", "startTime": 0, "endTime": 1, "mediaItemId": "m"}),
        },
    ];
    Some(apply_batch(&Document::new("p", "HDR", 1), &ops).unwrap().doc)
}

#[test]
fn hdr_clips_are_tone_mapped_in_preview_and_export_frames() {
    // The compositor (preview, `look`, export) decodes through ove-media's RGBA output, which tone-maps PQ and HLG.
    for name in ["hevc_hlg_patches.mov", "hevc_pq_patches.mov"] {
        let Some(doc) = hdr_doc(name) else { return };
        let frame = Renderer::new(None, 360).render(&doc, 100_000);
        assert_eq!((frame.w, frame.h), (640, 360));
        let (grey, white) = (frame.px(106, 180), frame.px(533, 180));
        eprintln!("{name}: grey card {grey:?}, reference white {white:?}");
        // Shown as plain BT.2020 video (no tone mapping) reference white came out dull grey: code ~148 (PQ), ~191 (HLG).
        assert!(grey[..3].iter().all(|v| (96..=112).contains(v)), "{name}: grey {grey:?}");
        assert!(white[..3].iter().all(|v| (215..=240).contains(v)), "{name}: white {white:?}");
        let skin = frame.px(320, 180);
        assert!(skin[0] > skin[1] && skin[1] > skin[2], "{name}: skin {skin:?}");
    }
}
