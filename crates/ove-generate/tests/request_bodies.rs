//! Every generation call the CLI and the MCP tools can make today, run against a local stand-in, with the request the
//! provider receives (method, path and JSON body) compared with `golden/request_bodies.json`. The golden file was
//! recorded from the hard-coded model list before the catalog replaced it, so the catalog must reproduce every body
//! exactly (extend-ai-generation-actions task 1.1). `UPDATE_GOLDEN=1` rewrites it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use std::path::PathBuf;

use ove_generate::keys::{KeyStore, MemoryKeyStore};
use ove_generate::providers::b64_encode;
use ove_generate::{Kind, Provider, Request, execute, new_job, plan};
use serde_json::{Value, json};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n-fake-png-bytes-for-tests-0123456789";

fn doc() -> ove_core::model::Document {
    let ops: Vec<ove_core::ops::Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "t_overlay", "name": "Overlay", "order": 0, "type": "video"}},
        {"op": "addTrack", "track": {"id": "t_audio", "name": "Audio", "order": 1, "type": "audio"}},
    ]))
    .unwrap();
    ove_core::ops::apply_batch(&ove_core::model::Document::new("p", "P", 1), &ops).unwrap().doc
}

/// The calls: (name, kind, request). `image` is replaced by the test's first-frame file.
fn cases(frame: &std::path::Path) -> Vec<(&'static str, Kind, Request)> {
    let r = |prompt: &str| Request { prompt: prompt.into(), ..Default::default() };
    let with = |model: &str, prompt: &str| Request { model: Some(model.into()), ..r(prompt) };
    let img = Some(frame.to_path_buf());
    vec![
        ("flux-dev default", Kind::Image, Request { aspect: Some("16:9".into()), ..r("a lighthouse") }),
        (
            "flux-dev seed negative portrait",
            Kind::Image,
            Request {
                aspect: Some("9:16".into()),
                seed: Some(42),
                negative: Some("blur".into()),
                ..with("fal:flux-dev", "a fox")
            },
        ),
        (
            "flux-dev reference square",
            Kind::Image,
            Request { aspect: Some("1:1".into()), image: img.clone(), ..with("fal:flux-dev", "the same fox") },
        ),
        (
            "flux-schnell 4:3",
            Kind::Image,
            Request { aspect: Some("4:3".into()), ..with("fal:flux-schnell", "a quick sketch") },
        ),
        (
            "flux-schnell 3:4",
            Kind::Image,
            Request { aspect: Some("3:4".into()), ..with("fal:flux-schnell", "a tall sketch") },
        ),
        ("imagen4", Kind::Image, Request { aspect: Some("16:9".into()), ..with("fal:imagen4", "a city at night") }),
        (
            "imagen4 reference seed",
            Kind::Image,
            Request { aspect: Some("1:1".into()), seed: Some(7), image: img.clone(), ..with("fal:imagen4", "again") },
        ),
        (
            "gpt-image-1 square",
            Kind::Image,
            Request { aspect: Some("1:1".into()), ..with("openai:gpt-image-1", "a poster") },
        ),
        (
            "gpt-image-1 portrait",
            Kind::Image,
            Request { aspect: Some("2:3".into()), ..with("openai:gpt-image-1", "a tall poster") },
        ),
        (
            "gpt-image-1 landscape",
            Kind::Image,
            Request { aspect: Some("3:2".into()), ..with("openai:gpt-image-1", "a wide poster") },
        ),
        ("kling text default", Kind::Video, Request { aspect: Some("16:9".into()), ..r("waves on rocks") }),
        (
            "kling first frame 10s",
            Kind::Video,
            Request {
                aspect: Some("9:16".into()),
                duration: Some(10.0),
                image: img.clone(),
                negative: Some("text".into()),
                seed: Some(3),
                ..with("fal:kling-2.1", "slow push in")
            },
        ),
        ("veo3 text", Kind::Video, Request { aspect: Some("16:9".into()), ..with("fal:veo3-fast", "a drummer") }),
        (
            "veo3 first frame",
            Kind::Video,
            Request { aspect: Some("9:16".into()), image: img, ..with("fal:veo3-fast", "the drummer plays") },
        ),
        (
            "voice default",
            Kind::Voice,
            Request { voice: Some("abcdefghijklmnopqrst".into()), ..r("Welcome to the show.") },
        ),
        (
            "voice v3 settings",
            Kind::Voice,
            Request {
                voice: Some("Narrator".into()),
                speed: Some(1.5),
                stability: Some(0.2),
                style: Some(0.4),
                ..with("elevenlabs:v3", "Hello again.")
            },
        ),
        ("music", Kind::Music, Request { duration: Some(12.0), instrumental: true, ..r("calm piano") }),
        ("music long", Kind::Music, Request { duration: Some(900.0), ..r("an anthem") }),
        ("sfx", Kind::Sfx, Request { duration: Some(4.0), ..r("door creak") }),
        ("sfx no duration", Kind::Sfx, r("thunder")),
    ]
}

#[test]
fn every_current_call_sends_the_same_request_as_before() {
    // SAFETY: this binary has one test, so nothing reads the environment concurrently.
    unsafe { std::env::set_var("OVE_GENERATE_POLL_MS", "5") };
    let (base, seen) = common::serve(move |m, path, _body, _| match (m, path) {
        ("POST", p) if p.starts_with("/fal-ai/") => {
            let host = std::env::var("OVE_FAL_QUEUE_URL").unwrap();
            let v = json!({"request_id": "r1", "status_url": format!("{host}/q/r1/status"), "response_url": format!("{host}/q/r1")});
            (200, "application/json", serde_json::to_vec(&v).unwrap())
        }
        ("GET", "/q/r1/status") => (200, "application/json", br#"{"status":"COMPLETED"}"#.to_vec()),
        ("GET", "/q/r1") => {
            let host = std::env::var("OVE_FAL_QUEUE_URL").unwrap();
            let v = json!({"images": [{"url": format!("{host}/files/o.png")}], "video": {"url": format!("{host}/files/o.png")}});
            (200, "application/json", serde_json::to_vec(&v).unwrap())
        }
        ("GET", "/files/o.png") => (200, "image/png", PNG.to_vec()),
        ("POST", "/v1/images/generations") => {
            (200, "application/json", serde_json::to_vec(&json!({"data": [{"b64_json": b64_encode(PNG)}]})).unwrap())
        }
        ("GET", "/v2/voices") => (
            200,
            "application/json",
            br#"{"voices":[{"voice_id":"zyxwvutsrqponmlkjihg","name":"Narrator","category":"premade"}]}"#.to_vec(),
        ),
        ("POST", _) => (200, "audio/mpeg", vec![0xFF; 4096]),
        _ => (404, "application/json", b"{}".to_vec()),
    });
    // SAFETY: as above.
    unsafe {
        std::env::set_var("OVE_FAL_QUEUE_URL", &base);
        std::env::set_var("OVE_OPENAI_URL", &base);
        std::env::set_var("OVE_ELEVENLABS_URL", &base);
    }
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path();
    let frame = bundle.join("first.png");
    std::fs::write(&frame, PNG).unwrap();
    let keys = MemoryKeyStore::default();
    keys.set(Provider::Fal, "fal-test-key-0123456789").unwrap();
    keys.set(Provider::OpenAi, "sk-test-0123456789abcdef").unwrap();
    keys.set(Provider::ElevenLabs, "el-test-key-0123456789").unwrap();
    let d = doc();

    let mut got = serde_json::Map::new();
    for (n, (name, kind, req)) in cases(&frame).into_iter().enumerate() {
        seen.lock().unwrap().clear();
        let p = plan(&d, kind, &req, "i_gen").unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut job = new_job(&p, &req, &format!("g_{n}"), 1);
        execute(bundle, &mut job, &keys, &|| false).unwrap_or_else(|e| panic!("{name}: {e}"));
        let calls: Vec<Value> = seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, ..)| m == "POST")
            .map(|(m, target, _, body)| {
                let body: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                json!({"method": m, "target": target, "body": body})
            })
            .collect();
        got.insert(name.to_string(), json!({"estimateUsd": p.estimate_usd, "calls": calls}));
    }
    // The first-frame file's bytes are fixed, so its data URI is too.
    let got = Value::Object(got);
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "golden", "request_bodies.json"].iter().collect();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_string_pretty(&got).unwrap() + "\n").unwrap();
    }
    let want: Value = serde_json::from_slice(&std::fs::read(&path).expect("golden file; run with UPDATE_GOLDEN=1"))
        .unwrap();
    for (name, w) in want.as_object().unwrap() {
        assert_eq!(&got[name], w, "{name}: the request differs from the recorded one");
    }
    assert_eq!(got.as_object().unwrap().len(), want.as_object().unwrap().len());
}
