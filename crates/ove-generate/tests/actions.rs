//! AI actions and transitions against a stand-in for fal (tasks 3.1–3.4): each action sends the prepared clip to its
//! catalog endpoint and its result lands as a take, a replacement or on an audio lane, in one revision with one undo
//! step; a provider failure removes the placeholder; a voice clone needs consent; transitions fit their gap.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_generate::actions::{self, ActionRequest};
use ove_generate::keys::{KeyStore, MemoryKeyStore};
use ove_generate::prep::{PrepSpec, Preparer};
use ove_generate::refs::{Ref, Role};
use ove_generate::{GenError, Job, Kind, Probed, Provider, Request, Status, execute_with, finish_ops, new_job};
use serde_json::{Value, json};

/// Writes a small file per step and remembers the steps.
struct TestPrep(Mutex<Vec<PrepSpec>>);

impl Preparer for TestPrep {
    fn prepare(&self, _: &Path, spec: &PrepSpec, out: &Path) -> Result<(), GenError> {
        self.0.lock().unwrap().push(spec.clone());
        std::fs::write(out, format!("prepared {}", serde_json::to_string(spec).unwrap())).unwrap();
        Ok(())
    }
}

fn doc() -> Document {
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "t_v", "name": "Video", "order": 0, "type": "video"}},
        {"op": "addTrack", "track": {"id": "t_a", "name": "Audio", "order": 1, "type": "audio"}},
        {"op": "addMedia", "media": {"id": "m_v", "createdAt": 1, "addedAt": 1,
            "data": {"type": "video", "fileName": "v.mp4", "width": 1920, "height": 1080, "duration": 60, "hasAudio": true}},
            "entry": {"mediaId": "m_v", "nativePath": "media/v.mp4", "ownedByBundle": true}},
        {"op": "addMedia", "media": {"id": "m_i", "createdAt": 1, "addedAt": 1, "data": {"type": "image", "fileName": "i.png"}},
            "entry": {"mediaId": "m_i", "nativePath": "media/i.png", "ownedByBundle": true}},
        {"op": "addMedia", "media": {"id": "m_s", "createdAt": 1, "addedAt": 1, "data": {"type": "audio", "fileName": "s.wav", "duration": 5}},
            "entry": {"mediaId": "m_s", "nativePath": "media/s.wav", "ownedByBundle": true}},
        // A clip showing 4 s of the 60 s source from 10 s, at speed 1.5, moved and with an effect.
        {"op": "addItem", "item": {"id": "clip", "trackId": "t_v", "type": "video", "mediaItemId": "m_v",
            "startTime": 2, "endTime": 6, "trimStart": 10, "playbackSpeed": 1.5, "name": "Shot",
            "transform": {"x": 40, "y": -20, "scale": 1.2}, "volume": 80}},
        {"op": "addItem", "item": {"id": "still", "trackId": "t_v", "type": "image", "mediaItemId": "m_i",
            "startTime": 6, "endTime": 9}},
        // A gap of 3.2 s (9 to 12.2), then a clip.
        {"op": "addItem", "item": {"id": "after", "trackId": "t_v", "type": "video", "mediaItemId": "m_v",
            "startTime": 12.2, "endTime": 16}},
        // Another gap of 20 s (16 to 36), then a clip.
        {"op": "addItem", "item": {"id": "far", "trackId": "t_v", "type": "video", "mediaItemId": "m_v",
            "startTime": 36, "endTime": 40}},
    ]))
    .unwrap();
    apply_batch(&Document::new("p", "P", 1), &ops).unwrap().doc
}

/// The tests share the provider addresses in the environment, so they run one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

struct Env {
    _serial: std::sync::MutexGuard<'static, ()>,
    dir: tempfile::TempDir,
    keys: MemoryKeyStore,
    prep: TestPrep,
    seen: common::Seen,
    n: Mutex<u32>,
}

fn env() -> Env {
    let serial = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: the tests of this binary set the same values; nothing else reads the environment.
    unsafe { std::env::set_var("OVE_GENERATE_POLL_MS", "5") };
    let (base, seen) = common::serve(move |m, path, _body, _| {
        let host = std::env::var("OVE_FAL_QUEUE_URL").unwrap();
        match (m, path) {
            ("POST", "/storage/upload/initiate") => {
                let v = json!({"upload_url": format!("{host}/put"), "file_url": "https://v3.fal.media/files/src.mp4"});
                (200, "application/json", serde_json::to_vec(&v).unwrap())
            }
            ("PUT", "/put") => (200, "text/plain", vec![]),
            ("POST", p) => {
                let id = if p.contains("lipsync") { "fail" } else { "ok" };
                let v = json!({"request_id": id, "status_url": format!("{host}/q/{id}/status"), "response_url": format!("{host}/q/{id}")});
                (200, "application/json", serde_json::to_vec(&v).unwrap())
            }
            ("GET", "/q/fail/status") => {
                (200, "application/json", br#"{"status":"COMPLETED","error":"no face found in the clip"}"#.to_vec())
            }
            ("GET", "/q/ok/status") => (200, "application/json", br#"{"status":"COMPLETED"}"#.to_vec()),
            ("GET", "/q/ok") => {
                let f = format!("{host}/out.mp4");
                let v = json!({"video": {"url": f}, "audio": {"url": f}, "images": [{"url": f}]});
                (200, "application/json", serde_json::to_vec(&v).unwrap())
            }
            ("GET", "/out.mp4") => (200, "video/mp4", vec![9; 4096]),
            _ => (404, "application/json", b"{}".to_vec()),
        }
    });
    // SAFETY: as above.
    unsafe {
        std::env::set_var("OVE_FAL_QUEUE_URL", &base);
        std::env::set_var("OVE_FAL_REST_URL", &base);
    }
    let keys = MemoryKeyStore::default();
    keys.set(Provider::Fal, "fal-test-key-0123456789").unwrap();
    Env {
        _serial: serial,
        dir: tempfile::tempdir().unwrap(),
        keys,
        prep: TestPrep(Mutex::default()),
        seen,
        n: Mutex::new(0),
    }
}

fn action(kind: &str, item: &str) -> ActionRequest {
    ActionRequest { kind: kind.into(), item_id: item.into(), ..Default::default() }
}

/// The submitted body for the last request.
fn last_submit(e: &Env) -> (String, Value) {
    let s = e.seen.lock().unwrap();
    let c = s.iter().rev().find(|c| c.0 == "POST" && !c.1.starts_with("/storage")).unwrap();
    (c.1.clone(), serde_json::from_str(&c.3).unwrap())
}

/// Plans (one revision), runs and finishes (one revision) an action. Returns the document after the placement, after
/// the finish, the job, and the placement's inverse (its undo).
fn run(e: &Env, d: &Document, req: Request, probed_secs: Option<f64>) -> (Document, Document, Job, Vec<Op>) {
    let mut n = e.n.lock().unwrap();
    *n += 1;
    let job_id = format!("g_{}", *n);
    let item_id = format!("i_{}", *n);
    let p = ove_generate::place::plan_job(d, Kind::Video, &req, &item_id).unwrap();
    let placed = apply_batch(d, &p.ops).unwrap();
    let mut job = new_job(&p, &p.request, &job_id, 1);
    let res = execute_with(e.dir.path(), &mut job, &e.keys, &|| false, &e.prep);
    let ops = match res {
        Ok(()) => finish_ops(
            &placed.doc,
            &job,
            job.output.as_deref().unwrap(),
            &Probed { duration_us: probed_secs.map(|s| (s * 1e6) as i64), ..Default::default() },
            2,
        ),
        Err(_) => ove_generate::place::failed_ops(&placed.doc, &job),
    };
    let finished = apply_batch(&placed.doc, &ops).unwrap().doc;
    (placed.doc, finished, job, placed.inverse)
}

#[test]
fn an_upscale_lands_as_a_take_above_and_the_clip_is_unchanged() {
    let e = env();
    let d = doc();
    let req = Request { action: Some(action("upscale", "clip")), ..Default::default() };
    let (placed, done, job, undo) = run(&e, &d, req, Some(6.0));
    assert_eq!(job.status, Status::Succeeded, "{:?}", job.error);
    let take = placed.item(job.item_id.as_deref().unwrap()).unwrap();
    assert!(take.is_pending());
    assert_eq!((take.start, take.end), (2_000_000, 6_000_000), "same span");
    let above = &placed.project.tracks[0];
    assert_eq!(take.track_id, above.id, "on the lane directly above");
    assert_eq!(placed.project.tracks[1].id, "t_v");
    // The trimmed range was sent: 10 s to 10 + 4 × 1.5 s of the media, at most the model's short side.
    let steps = e.prep.0.lock().unwrap().clone();
    assert_eq!(steps.len(), 1);
    assert_eq!(
        serde_json::to_value(&steps[0].source).unwrap(),
        json!({"from": "media", "media": "m_v", "range": [10.0, 16.0]})
    );
    assert_eq!(steps[0].max_short_side, 1080);
    let (path, body) = last_submit(&e);
    assert_eq!(path, "/fal-ai/topaz/upscale/video");
    assert_eq!(body["video_url"], "https://v3.fal.media/files/src.mp4");
    let filled = done.item(&take.id).unwrap();
    assert!(!filled.is_pending());
    assert_eq!(done.item("clip").unwrap(), d.item("clip").unwrap(), "the original clip is unchanged");
    let g = done.project.media[filled.media_id().unwrap()].to_json()["data"]["generated"].clone();
    assert_eq!((g["action"].as_str(), g["sourceItemId"].as_str()), (Some("upscale"), Some("clip")));
    // One undo step removes the placement.
    assert_eq!(apply_batch(&placed, &undo).unwrap().doc.project.tracks, d.project.tracks);
    assert!(apply_batch(&placed, &undo).unwrap().doc.item(&take.id).is_none());
    assert!(!e.dir.path().join("cache/prep").join(&job.id).exists(), "temporary files removed");
}

#[test]
fn a_reframe_with_replace_keeps_the_clips_edits() {
    let e = env();
    let d = doc();
    let mut a = action("reframe", "clip");
    a.replace = true;
    let req = Request { action: Some(a), aspect: Some("9:16".into()), ..Default::default() };
    let (placed, done, job, undo) = run(&e, &d, req, Some(6.0));
    assert_eq!(job.status, Status::Succeeded, "{:?}", job.error);
    assert_eq!(placed, d, "nothing placed while it runs");
    assert!(undo.is_empty());
    let (path, body) = last_submit(&e);
    assert_eq!(path, "/fal-ai/wan-vace-14b/reframe");
    assert_eq!(body["aspect_ratio"], "9:16");
    assert!(!body["prompt"].as_str().unwrap().is_empty(), "our reframe prompt");
    let before = d.item("clip").unwrap();
    let after = done.item("clip").unwrap();
    assert_ne!(after.media_id(), before.media_id(), "new media");
    for k in ["startTime", "endTime", "playbackSpeed", "transform", "volume", "trackId"] {
        assert_eq!(after.get(k), before.get(k), "{k} kept");
    }
    assert_eq!(after.get("playbackSpeed"), Some(json!(1.5)));
    assert_eq!(after.time_field("trimStart"), 0, "the new media is the visible range");
    // One revision: undoing the finish restores the clip.
    let fin_ops = finish_ops(&placed, &job, job.output.as_deref().unwrap(), &Probed::default(), 3);
    let fin = apply_batch(&placed, &fin_ops).unwrap();
    assert_eq!(apply_batch(&fin.doc, &fin.inverse).unwrap().doc.item("clip").unwrap(), before);
}

#[test]
fn a_lip_sync_that_fails_at_the_provider_leaves_the_clip_and_removes_the_placeholder() {
    let e = env();
    let d = doc();
    let missing = Request { action: Some(action("lipsync", "clip")), ..Default::default() };
    let err = ove_generate::place::plan_job(&d, Kind::Video, &missing, "i_x").unwrap_err();
    assert!(err.contains("audio reference"), "{err}");
    let req = Request {
        action: Some(action("lipsync", "clip")),
        refs: vec![Ref { role: Some(Role::Audio), media: Some("m_s".into()), ..Default::default() }],
        ..Default::default()
    };
    std::fs::create_dir_all(e.dir.path().join("media")).unwrap();
    std::fs::write(e.dir.path().join("media/s.wav"), b"RIFF speech").unwrap();
    let (placed, done, job, _) = run(&e, &d, req, None);
    assert_eq!(job.status, Status::Failed);
    assert!(job.error.as_deref().unwrap().contains("no face found"));
    assert!(placed.item(job.item_id.as_deref().unwrap()).unwrap().is_pending());
    assert!(done.item(job.item_id.as_deref().unwrap()).is_none(), "placeholder removed");
    assert_eq!(done.item("clip").unwrap(), d.item("clip").unwrap(), "clip unchanged");
    let (path, body) = last_submit(&e);
    assert_eq!(path, "/fal-ai/sync-lipsync/v2");
    assert!(body["audio_url"].is_string() && body["video_url"].is_string());
}

#[test]
fn edit_rerun_and_draft_to_enhance() {
    let e = env();
    let d = doc();
    // Prompt edit, as a 480p draft.
    let req = Request {
        action: Some(action("edit", "clip")),
        prompt: "make it snow".into(),
        draft: true,
        resolution: Some("480p".into()),
        seed: Some(5),
        ..Default::default()
    };
    let p = ove_generate::place::plan_job(&d, Kind::Video, &req, "i_q").unwrap();
    assert_eq!(p.estimate_usd, Some(0.16), "draft rate 0.04/s × 4 s");
    let (_, done, job, _) = run(&e, &d, req, Some(6.0));
    assert_eq!(job.status, Status::Succeeded, "{:?}", job.error);
    let (path, body) = last_submit(&e);
    assert_eq!(path, "/fal-ai/wan/v2.2-a14b/video-to-video");
    assert_eq!(
        (body["prompt"].as_str(), body["resolution"].as_str(), body["seed"].as_u64()),
        (Some("make it snow"), Some("480p"), Some(5))
    );
    assert_eq!(body["strength"], 0.7, "the setting's default");
    let take = done.item(job.item_id.as_deref().unwrap()).unwrap().clone();
    // The take is a draft: enhance is offered for it, lip sync is not offered on an image.
    let av = actions::available(&done, &take.id).unwrap();
    let get = |k: &str| av.iter().find(|a| a.kind == k).unwrap().clone();
    assert!(get("enhance").available, "{:?}", get("enhance"));
    let still = actions::available(&done, "still").unwrap();
    let lip = still.iter().find(|a| a.kind == "lipsync").unwrap();
    assert!(!lip.available);
    assert_eq!(lip.reason.as_deref(), Some("needs a video clip"));
    assert!(still.iter().find(|a| a.kind == "rerun").unwrap().reason.as_deref() == Some("the clip was not generated"));
    // Rerun: the same model, prompt and seed as a new take.
    let (_, _, rerun, _) =
        run(&e, &done, Request { action: Some(action("rerun", &take.id)), ..Default::default() }, Some(6.0));
    assert_eq!(rerun.status, Status::Succeeded, "{:?}", rerun.error);
    assert_eq!(rerun.model, "fal:wan-2.2-edit");
    let (_, body) = last_submit(&e);
    assert_eq!(
        (body["prompt"].as_str(), body["seed"].as_u64(), body["resolution"].as_str()),
        (Some("make it snow"), Some(5), Some("480p"))
    );
    // Draft to enhance: rerun at the full resolution with the same seed.
    let (_, _, enh, _) =
        run(&e, &done, Request { action: Some(action("enhance", &take.id)), ..Default::default() }, Some(6.0));
    assert_eq!(enh.status, Status::Succeeded, "{:?}", enh.error);
    let (_, body) = last_submit(&e);
    assert_eq!((body["seed"].as_u64(), body["resolution"].as_str()), (Some(5), Some("720p")));
    assert!(!enh.request.draft);
}

#[test]
fn audio_actions_land_on_an_audio_lane() {
    let e = env();
    let d = doc();
    for (kind, endpoint, field) in [
        ("v2sfx", "/mirelo-ai/sfx-v1/video-to-audio", "video_url"),
        ("v2music", "/sonilo/v1.1/video-to-music", "video_url"),
        ("dub", "/fal-ai/elevenlabs/dubbing", "audio_url"),
        ("cleanup", "/fal-ai/elevenlabs/audio-isolation", "audio_url"),
        ("voicechange", "/fal-ai/elevenlabs/voice-changer", "audio_url"),
    ] {
        let req = Request {
            action: Some(action(kind, "clip")),
            language: (kind == "dub").then(|| "es".into()),
            voice: (kind == "voicechange").then(|| "Rachel".into()),
            ..Default::default()
        };
        e.prep.0.lock().unwrap().clear();
        let (placed, done, job, undo) = run(&e, &d, req, Some(4.0));
        assert_eq!(job.status, Status::Succeeded, "{kind}: {:?}", job.error);
        let (path, body) = last_submit(&e);
        assert_eq!(path, endpoint, "{kind}");
        assert!(body[field].is_string(), "{kind}: {body}");
        let step = e.prep.0.lock().unwrap()[0].clone();
        assert_eq!(step.audio_only(), field == "audio_url", "{kind}: the clip's sound is sent for audio models");
        let it = done.item(job.item_id.as_deref().unwrap()).unwrap();
        assert_eq!(done.track(&it.track_id).unwrap().kind, "audio", "{kind}");
        assert_eq!((it.start, it.end), (2_000_000, 6_000_000), "{kind}: same span");
        assert!(!it.is_pending());
        assert_eq!(apply_batch(&placed, &undo).unwrap().doc.item(&it.id), None, "{kind}: one undo");
        if kind == "dub" {
            assert_eq!(body["target_lang"], "es");
        }
        if kind == "v2sfx" {
            assert_eq!(body["duration"], 4.0, "the clip's length");
        }
    }
    let no_lang = Request { action: Some(action("dub", "clip")), ..Default::default() };
    assert!(ove_generate::place::plan_job(&d, Kind::Voice, &no_lang, "i").unwrap_err().contains("language"));
}

#[test]
fn a_voice_clone_needs_consent_and_uploads_nothing_without_it() {
    let e = env();
    let d = doc();
    let (base, seen) = common::serve(|m, path, _, _| match (m, path) {
        ("POST", "/v1/voices/add") => {
            (200, "application/json", br#"{"voice_id":"vc_123456789012345678","requires_verification":false}"#.to_vec())
        }
        _ => (404, "application/json", b"{}".to_vec()),
    });
    // SAFETY: as in `env`.
    unsafe { std::env::set_var("OVE_ELEVENLABS_URL", &base) };
    let no = actions::voice_clone(
        e.dir.path(),
        &d,
        &action("voiceclone", "clip"),
        "Host",
        "el-key-0123456789abcdef",
        &e.prep,
        None,
        None,
        5,
    )
    .unwrap_err();
    assert_eq!(no.code, "consent.required");
    assert!(seen.lock().unwrap().is_empty() && e.prep.0.lock().unwrap().is_empty(), "nothing prepared or uploaded");
    let mut yes = action("voiceclone", "clip");
    yes.consent = true;
    let v = actions::voice_clone(e.dir.path(), &d, &yes, "Host", "el-key-0123456789abcdef", &e.prep, None, None, 6)
        .unwrap();
    assert_eq!(v.id, "vc_123456789012345678");
    assert_eq!(e.prep.0.lock().unwrap()[0].encoding, "wav");
    let rec = ove_generate::job::list(e.dir.path()).into_iter().find(|j| j.model == "elevenlabs:voice-clone").unwrap();
    assert_eq!(rec.details["consent"], true, "the consent is recorded in the ledger");
    assert_eq!(rec.status, Status::Succeeded);
}

#[test]
fn transitions_fit_their_gap() {
    let e = env();
    let d = doc();
    let mut a = action("transition", "");
    a.track_id = Some("t_v".into());
    a.at = Some(10.0);
    // Too long: 20 s.
    let mut far = a.clone();
    far.at = Some(20.0);
    let e20 = ove_generate::place::plan_job(&d, Kind::Video, &Request { action: Some(far), ..Default::default() }, "i")
        .unwrap_err();
    assert!(e20.contains("15 s"), "{e20}");
    // 3.2 s gap, fit trim: asks for 5 s (the smallest that covers it) from the first and last frames.
    let req = Request { action: Some(a.clone()), ..Default::default() };
    let p = ove_generate::place::plan_job(&d, Kind::Video, &req, "i_t").unwrap();
    assert_eq!((p.model.id.as_str(), p.seconds), ("fal:kling-2.1-pro", 5.0));
    let (placed, done, job, _) = run(&e, &d, req, Some(4.0));
    assert_eq!(job.status, Status::Succeeded, "{:?}", job.error);
    let (path, body) = last_submit(&e);
    assert_eq!(path, "/fal-ai/kling-video/v2.1/pro/image-to-video");
    assert!(body["image_url"].is_string() && body["tail_image_url"].is_string());
    assert_eq!(body["duration"], "5");
    let frames = e.prep.0.lock().unwrap().clone();
    let ats: Vec<Value> = frames.iter().map(|f| serde_json::to_value(&f.source).unwrap()["at"].clone()).collect();
    assert!((ats[0].as_f64().unwrap() - (9.0 - 1.0 / 30.0)).abs() < 1e-9 && ats[1] == json!(12.2), "{ats:?}");
    let t = done.item(job.item_id.as_deref().unwrap()).unwrap();
    assert_eq!(t.track_id, "t_v", "in the gap");
    assert_eq!((t.start, t.end), (9_000_000, 12_200_000), "exactly the gap");
    assert_eq!(t.end - t.start, 3_200_000, "3.2 s to the frame");
    assert_eq!(t.get("playbackSpeed"), Some(json!(1)), "trimmed, at speed 1");
    assert!(placed.item(&t.id).unwrap().is_pending());

    // Fit by speed: the result is sped up to fill the gap exactly.
    let mut s = a.clone();
    s.fit = Some("speed".into());
    let (_, done, job, _) = run(&e, &d, Request { action: Some(s), ..Default::default() }, Some(5.0));
    let t = done.item(job.item_id.as_deref().unwrap()).unwrap();
    assert_eq!(t.end - t.start, 3_200_000);
    assert_eq!(t.get("playbackSpeed"), Some(json!(1.5625)), "5 s into 3.2 s");

    // Filled meanwhile: the person drags a clip into the gap while the job runs; the result goes above.
    let p = ove_generate::place::plan_job(&d, Kind::Video, &Request { action: Some(a), ..Default::default() }, "i_m")
        .unwrap();
    let placed = apply_batch(&d, &p.ops).unwrap().doc;
    let dragged: Vec<Op> = serde_json::from_value(json!([{"op": "addItem", "item": {"id": "mine", "trackId": "t_v",
        "type": "video", "mediaItemId": "m_v", "startTime": 9, "endTime": 12.2}}]))
    .unwrap();
    let meanwhile = apply_batch(&placed, &dragged).unwrap().doc;
    let mut job = new_job(&p, &p.request, "g_meanwhile", 1);
    execute_with(e.dir.path(), &mut job, &e.keys, &|| false, &e.prep).unwrap();
    let fin = finish_ops(
        &meanwhile,
        &job,
        job.output.as_deref().unwrap(),
        &Probed { duration_us: Some(5_000_000), ..Default::default() },
        3,
    );
    let after = apply_batch(&meanwhile, &fin).unwrap().doc;
    let t = after.item("i_m").unwrap();
    assert_ne!(t.track_id, "t_v", "on the lane above");
    assert_eq!(
        after.project.tracks.iter().position(|x| x.id == t.track_id).unwrap() + 1,
        after.project.tracks.iter().position(|x| x.id == "t_v").unwrap()
    );
    assert_eq!(after.item("mine").unwrap(), meanwhile.item("mine").unwrap(), "the person's clip is unchanged");

    // A cut: the handles are taken from each side.
    let cut: Vec<Op> = serde_json::from_value(json!([{"op": "addItem", "item": {"id": "c2", "trackId": "t_v",
        "type": "video", "mediaItemId": "m_v", "startTime": 40, "endTime": 44}}]))
    .unwrap();
    let d2 = apply_batch(&d, &cut).unwrap().doc;
    let mut c = action("transition", "");
    c.track_id = Some("t_v".into());
    c.at = Some(40.0);
    let p = ove_generate::place::plan_job(&d2, Kind::Video, &Request { action: Some(c), ..Default::default() }, "i_c")
        .unwrap();
    let after = apply_batch(&d2, &p.ops).unwrap().doc;
    assert_eq!(after.item("far").unwrap().end, 39_500_000);
    assert_eq!(after.item("c2").unwrap().start, 40_500_000);
    assert_eq!((after.item("i_c").unwrap().start, after.item("i_c").unwrap().end), (39_500_000, 40_500_000));
    // If that job fails, the placeholder goes and the handles go back: the cut is as it was.
    let mut failed = new_job(&p, &p.request, "g_cut", 1);
    failed.status = Status::Failed;
    let back = apply_batch(&after, &ove_generate::place::failed_ops(&after, &failed)).unwrap().doc;
    assert!(back.item("i_c").is_none());
    assert_eq!(back.item("far").unwrap(), d2.item("far").unwrap());
    let c2 = back.item("c2").unwrap();
    assert_eq!((c2.start, c2.end, c2.time_field("trimStart")), (40_000_000, 44_000_000, 0));
    let _ = Arc::new(());
}
