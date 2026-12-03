//! Every mode of every catalog entry turned into its request (task 1.3): the provider adapter sends it to a local
//! stand-in, which records the path and body and answers with an output at every usual place; the output pointer must
//! find the file. The requests are compared with `golden/catalog_templates.json` (`UPDATE_GOLDEN=1` rewrites it).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use std::path::PathBuf;

use ove_generate::Request;
use ove_generate::build::Inputs;
use ove_generate::catalog::{self, ModeKind, Provider};
use ove_generate::providers::{self, Run, b64_encode};
use serde_json::{Value, json};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n-fake-png-bytes-for-tests-0123456789";

fn inputs(mode: ModeKind) -> Inputs {
    let u = |s: &str| format!("https://v3.fal.media/files/test/{s}");
    match mode {
        ModeKind::Text => Inputs::default(),
        ModeKind::FirstFrame => Inputs { first: Some(u("first.png")), ..Default::default() },
        ModeKind::FirstLast => Inputs { first: Some(u("first.png")), last: Some(u("last.png")), ..Default::default() },
        ModeKind::References => Inputs { images: vec![u("ref1.png")], ..Default::default() },
        ModeKind::SourceVideo => {
            Inputs { source_video: Some(u("source.mp4")), audios: vec![u("speech.wav")], ..Default::default() }
        }
        ModeKind::SourceAudio => Inputs { source_audio: Some(u("source.m4a")), ..Default::default() },
    }
}

#[test]
fn each_catalog_mode_becomes_its_request() {
    // SAFETY: this binary has one test, so nothing reads the environment concurrently.
    unsafe { std::env::set_var("OVE_GENERATE_POLL_MS", "5") };
    let (base, seen) = common::serve(move |m, path, _body, _| {
        let host = std::env::var("OVE_FAL_QUEUE_URL").unwrap();
        let file = format!("{host}/files/out");
        match (m, path) {
            ("GET", "/q/r1/status") => (200, "application/json", br#"{"status":"COMPLETED"}"#.to_vec()),
            ("GET", "/q/r1") => {
                let v = json!({
                    "images": [{"url": file}], "video": {"url": file}, "audio": {"url": file},
                    "audios": [{"url": file}]
                });
                // Mirelo answers with a list of audio files.
                let mut v = v;
                v["audio"] = if std::env::var("OVE_TEST_AUDIO_LIST").is_ok() {
                    json!([{"url": file}])
                } else {
                    v["audio"].clone()
                };
                (200, "application/json", serde_json::to_vec(&v).unwrap())
            }
            ("GET", "/files/out") => (200, "application/octet-stream", PNG.to_vec()),
            ("POST", "/v1/images/generations") => (
                200,
                "application/json",
                serde_json::to_vec(&json!({"data": [{"b64_json": b64_encode(PNG)}]})).unwrap(),
            ),
            ("GET", "/v2/voices") => (
                200,
                "application/json",
                br#"{"voices":[{"voice_id":"zyxwvutsrqponmlkjihg","name":"Narrator","category":"premade"}]}"#.to_vec(),
            ),
            ("POST", p) if p.starts_with("/v1/") => (200, "audio/mpeg", vec![0xFF; 4096]),
            ("POST", _) => {
                let v = json!({"request_id": "r1", "status_url": format!("{host}/q/r1/status"), "response_url": format!("{host}/q/r1")});
                (200, "application/json", serde_json::to_vec(&v).unwrap())
            }
            _ => (404, "application/json", b"{}".to_vec()),
        }
    });
    // SAFETY: as above.
    unsafe {
        std::env::set_var("OVE_FAL_QUEUE_URL", &base);
        std::env::set_var("OVE_OPENAI_URL", &base);
        std::env::set_var("OVE_ELEVENLABS_URL", &base);
    }
    let dir = tempfile::tempdir().unwrap();
    let mut got = serde_json::Map::new();
    for model in catalog::embedded().models.iter() {
        if model.has_action("voiceclone") {
            // Sent as a multipart form by the voice clone call (tests/voice_clone.rs), not from a template.
            continue;
        }
        for mode in &model.modes {
            seen.lock().unwrap().clear();
            // SAFETY: as above.
            unsafe {
                if mode.output.as_deref() == Some("/audio/0/url") {
                    std::env::set_var("OVE_TEST_AUDIO_LIST", "1");
                } else {
                    std::env::remove_var("OVE_TEST_AUDIO_LIST");
                }
            }
            let req = Request {
                prompt: "a test prompt".into(),
                seed: Some(1),
                duration: model.durations.first().copied().or(Some(4.0)),
                resolution: model.caps.resolutions.first().cloned(),
                language: Some("es".into()),
                voice: Some("Narrator".into()),
                ..Default::default()
            };
            let aspect = model.aspects.first().cloned().unwrap_or_else(|| "16:9".into());
            let mut progress = |_: Option<f64>, _: Option<&str>| {};
            let mut run = Run {
                key: "test-key-0123456789abcdef",
                cancelled: &|| false,
                progress: &mut progress,
                out_dir: dir.path(),
            };
            let name = format!("{} {}", model.id, mode.mode.as_str());
            let out = providers::run_with(model, &req, &aspect, &inputs(mode.mode), &mut run)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!out.data.is_empty(), "{name}: no output");
            let calls: Vec<Value> = seen
                .lock()
                .unwrap()
                .iter()
                .filter(|(m, ..)| m == "POST")
                .map(|(_, target, _, body)| json!({"target": target, "body": serde_json::from_str::<Value>(body).unwrap_or(Value::Null)}))
                .collect();
            assert_eq!(calls.len(), 1, "{name}: one request");
            if model.provider == Provider::Fal {
                assert_eq!(calls[0]["target"], format!("/{}", mode.endpoint), "{name}");
            }
            got.insert(name, calls[0].clone());
        }
    }
    let got = Value::Object(got);
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "golden", "catalog_templates.json"].iter().collect();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&got).unwrap() + "\n").unwrap();
    }
    let want: Value =
        serde_json::from_slice(&std::fs::read(&path).expect("golden file; run with UPDATE_GOLDEN=1")).unwrap();
    assert_eq!(got, want, "a catalog request changed; review it and run with UPDATE_GOLDEN=1");
}
