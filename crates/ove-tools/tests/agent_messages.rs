//! What an agent is told, through the tool registry, headless: media named as the printed timeline names it works
//! in every media argument, filler candidates come only from transcribed media, and refusals say what was wrong
//! (an unsaid phrase, an argument of the wrong JSON type, a line past the end, a negative frame time, a pending
//! placeholder). Transcripts and speech masks are cached in the bundle, so no model or runtime is needed.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code: a failure here is a failed test")]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ove_core::ops::Op;
use ove_core::revision::Source;
use ove_tools::{BundleCtx, Fail, Receipt, Surface};
use ove_transcribe::cuts::Envelope;
use ove_transcribe::vad::{CELL_US, SpeechMask};
use ove_transcribe::{Transcript, Word};
use serde_json::{Map, Value, json};

fn clock() -> Arc<dyn ove_core::Clock> {
    Arc::new(ove_core::SystemClock)
}

fn w(t: &str, s: f64, e: f64) -> Word {
    Word { text: t.into(), start_us: (s * 1e6) as i64, end_us: (e * 1e6) as i64, confidence: 0.9 }
}

/// A speech mask of `secs` seconds: voiced where `voiced(t)` says so.
fn mask(secs: i64, voiced: impl Fn(i64) -> bool) -> SpeechMask {
    let cells = (secs * 1_000_000 / CELL_US) as usize;
    SpeechMask {
        cell_us: CELL_US,
        probs: (0..cells).map(|c| if voiced(c as i64 * CELL_US) { 0.9 } else { 0.05 }).collect(),
    }
}

/// "Talk": `talk.wav` (media `m`, transcribed: speech 0–2 s and 4–6 s, silence between) on the audio track, and
/// `crowd.wav` (media `m2`, never transcribed: half-second bursts of voice every second) after it. With `pending`,
/// also a pending placeholder on the main track.
fn fixture(pending: bool) -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, clock()).unwrap();
    let mut p = library.create("Talk").unwrap();
    let path = |f: &str| d.path().join(f).to_string_lossy().into_owned();
    let mut ops = json!([
        {"op": "addTrack", "track": {"id": "t_main", "name": "Main", "order": 0, "type": "video"}},
        {"op": "addTrack", "track": {"id": "t_audio", "name": "Audio", "order": 1, "type": "audio"}},
        {"op": "addMedia", "media": {"id": "m", "data": {"type": "audio", "fileName": "talk.wav", "duration": 8, "hasAudio": true}},
         "entry": {"mediaId": "m", "nativePath": path("talk.wav"), "ownedByBundle": false, "contentId": "cid"}},
        {"op": "addMedia", "media": {"id": "m2", "data": {"type": "audio", "fileName": "crowd.wav", "duration": 8, "hasAudio": true}},
         "entry": {"mediaId": "m2", "nativePath": path("crowd.wav"), "ownedByBundle": false, "contentId": "cid2"}},
        {"op": "addItem", "item": {"id": "a", "trackId": "t_audio", "type": "audio", "startTime": 0, "endTime": 8, "mediaItemId": "m"}},
        {"op": "addItem", "item": {"id": "b", "trackId": "t_audio", "type": "audio", "startTime": 8, "endTime": 16, "mediaItemId": "m2"}}
    ]);
    if pending {
        ops.as_array_mut().unwrap().push(json!(
            {"op": "addItem", "item": {"id": "p", "trackId": "t_main", "type": "video", "startTime": 0, "endTime": 2, "pending": true, "pendingDescription": "wide shot"}}
        ));
    }
    let ops: Vec<Op> = serde_json::from_value(ops).unwrap();
    p.apply(ops, Source::Gui, None).unwrap();
    let bundle = p.bundle().to_path_buf();
    p.close().unwrap();
    let t = Transcript {
        language: "en".into(),
        model: "base".into(),
        words: vec![w("Hello", 0.2, 0.6), w("everyone.", 0.8, 1.8), w("Thanks", 4.2, 4.8), w("again.", 5.0, 5.8)],
        duration_us: 8_000_000,
    };
    ove_transcribe::cache::store(&bundle, &ove_transcribe::cache::transcript_key("cid", "base", None, false), &t);
    ove_transcribe::vad::store(&bundle, "cid", &mask(8, |t| t < 2_000_000 || (4_000_000..6_000_000).contains(&t)));
    ove_transcribe::vad::store(&bundle, "cid2", &mask(8, |t| t % 1_000_000 < 500_000));
    let levels = |quiet: &dyn Fn(i64) -> bool| Envelope {
        cell_us: 10_000,
        db: (0..800).map(|c| if quiet(c * 10_000) { -90.0 } else { -20.0 }).collect(),
    };
    ove_transcribe::levels::store(&bundle, "cid", &levels(&|t| (2_000_000..4_000_000).contains(&t) || t >= 6_000_000));
    ove_transcribe::levels::store(&bundle, "cid2", &levels(&|t| t % 1_000_000 >= 500_000));
    (d, lib)
}

fn mcp(lib: &Path) -> BundleCtx {
    BundleCtx::open(Some(lib), Surface::Mcp, Source::Mcp).unwrap()
}

fn call(ctx: &mut BundleCtx, name: &str, a: Value) -> Result<Receipt, Fail> {
    let m: Map<String, Value> = a.as_object().cloned().unwrap_or_default();
    ove_tools::call(ctx, name, &m)
}

/// `talk` is the name the printed timeline's media table and `src` use; every media argument takes it.
#[test]
fn media_named_as_the_timeline_names_it_is_found_by_transcription_and_dead_air() {
    let (_d, lib) = fixture(false);
    let mut ctx = mcp(&lib);
    let r = call(&mut ctx, "transcribe_media", json!({"project": "Talk", "media": "talk"})).unwrap();
    assert_eq!((r.json["media"].clone(), r.json["cached"].clone()), (json!("m"), json!(true)), "{}", r.json);
    let r = call(&mut ctx, "transcribe_media", json!({"project": "Talk", "media": "talk.wav"})).unwrap();
    assert_eq!(r.json["media"], "m", "the file name still works");
    let r = call(&mut ctx, "detect_silence", json!({"project": "Talk", "media": "talk", "mode": "speech"})).unwrap();
    assert_eq!(r.json["media"][0]["media"], "m", "{}", r.json);
    let e =
        call(&mut ctx, "detect_silence", json!({"project": "Talk", "media": "nobody", "mode": "speech"})).unwrap_err();
    assert_eq!(e.code, "media.notFound");
}

/// Media with no transcript has no words to cover its speech: its voice is not a list of filler candidates.
#[test]
fn filler_candidates_come_only_from_transcribed_media() {
    let (_d, lib) = fixture(false);
    let mut ctx = mcp(&lib);
    let r = call(&mut ctx, "find_fillers", json!({"project": "Talk"})).unwrap();
    assert_eq!(r.json["untranscribed"], json!(["m2"]));
    let on_b: Vec<&Value> = r.json["fillers"].as_array().unwrap().iter().filter(|f| f["clipId"] == "b").collect();
    assert!(on_b.is_empty(), "voiced candidates on the untranscribed clip: {on_b:?}");
}

#[test]
fn a_phrase_that_is_never_said_is_named() {
    let (_d, lib) = fixture(false);
    let mut ctx = mcp(&lib);
    let e = call(&mut ctx, "remove_words", json!({"project": "Talk", "match": ["zebra crossing"]})).unwrap_err();
    assert_eq!(e.code, "transcript.phraseMissing", "{}", e.message);
    assert!(e.message.contains("\"zebra crossing\""), "{}", e.message);
    // A phrase that is said is cut as before.
    let r = call(&mut ctx, "remove_words", json!({"project": "Talk", "match": ["thanks again"], "apply": false}));
    assert!(r.is_ok(), "{:?}", r.err());
}

#[test]
fn an_argument_of_the_wrong_json_type_names_the_type() {
    let (_d, lib) = fixture(false);
    let mut ctx = mcp(&lib);
    let e = call(&mut ctx, "organize_media", json!({"project": "Talk", "ops": "move"})).unwrap_err();
    assert_eq!((e.code.as_str(), e.message.as_str()), ("argument.invalid", "`ops` must be an array"));
    let e = call(&mut ctx, "check_code", json!({"project": "Talk", "composition": "<div/>"})).unwrap_err();
    assert_eq!(e.message, "`composition` must be an object");
}

#[test]
fn printing_from_past_the_last_line_says_so() {
    let (_d, lib) = fixture(false);
    let mut ctx = mcp(&lib);
    let r = call(&mut ctx, "print_timeline", json!({"project": "Talk", "from": 999, "lines": 3})).unwrap();
    let text = ove_tools::find("print_timeline").unwrap().model_text(&r);
    assert!(text.contains("`from` 999 is past the end"), "{text}");
    let r = call(&mut ctx, "print_timeline", json!({"project": "Talk", "from": 1, "lines": 2})).unwrap();
    let text = ove_tools::find("print_timeline").unwrap().model_text(&r);
    assert!(text.contains("\n[lines 1–2 of "), "unchanged inside the text: {text}");
}

#[cfg(feature = "media")]
#[test]
fn a_negative_frame_time_is_refused() {
    let (_d, lib) = fixture(false);
    let mut ctx = mcp(&lib);
    let e = call(&mut ctx, "grab_frame", json!({"project": "Talk", "media": "talk", "at": -1})).unwrap_err();
    assert_eq!(e.code, "argument.invalid", "{}", e.message);
    assert!(e.message.contains("0 seconds or later"), "{}", e.message);
}

#[cfg(feature = "media")]
#[test]
fn one_pending_placeholder_is_counted_in_the_singular() {
    let (d, lib) = fixture(true);
    let mut ctx = mcp(&lib);
    let out = d.path().join("cut.mp4").to_string_lossy().into_owned();
    let e = call(&mut ctx, "export_video", json!({"project": "Talk", "out": out})).unwrap_err();
    assert_eq!(e.message, "1 pending placeholder still needs media; fill or remove it before exporting");
}

/// An output folder that cannot be made is refused when the export is asked for, not after the render.
#[cfg(feature = "media")]
#[test]
fn an_output_folder_that_cannot_be_made_is_refused_at_once() {
    // A title alone: nothing offline, nothing pending, so only the folder can be wrong.
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, clock()).unwrap();
    let mut p = library.create("Title").unwrap();
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "t", "name": "Text", "order": 0, "type": "video"}},
        {"op": "addItem", "item": {"id": "x", "trackId": "t", "type": "text", "startTime": 0, "endTime": 1, "textContent": "Hi"}}
    ]))
    .unwrap();
    p.apply(ops, Source::Gui, None).unwrap();
    p.close().unwrap();
    let mut ctx = mcp(&lib);
    std::fs::write(d.path().join("notes.txt"), "a file, not a folder").unwrap();
    let out = d.path().join("notes.txt").join("renders").join("cut.mp4").to_string_lossy().into_owned();
    let e = call(&mut ctx, "export_video", json!({"project": "Title", "out": out})).unwrap_err();
    assert_eq!(e.code, "file.unwritable", "{}", e.message);
    assert!(e.message.contains("could not make the folder"), "{}", e.message);
}

/// A frame past the end of the timeline would be an empty picture: refused, with the timeline's length, as
/// `layer_geometry` and `inspect_color` refuse it.
#[cfg(feature = "media")]
#[test]
fn a_look_past_the_end_of_the_timeline_is_refused() {
    let (_d, lib) = fixture(false);
    let mut ctx = mcp(&lib);
    let e = call(&mut ctx, "look", json!({"project": "Talk", "at": "1,99"})).unwrap_err();
    assert_eq!(e.code, "time.pastEnd", "{}", e.message);
    assert!(e.message.contains("99 s is outside the timeline, which runs from 0 to 16 s"), "{}", e.message);
}
