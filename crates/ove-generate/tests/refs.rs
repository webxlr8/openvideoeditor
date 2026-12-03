//! References (task 2.2) against a stand-in for fal's queue and storage: two image references sent in order, a tag
//! without its reference refused before anything is spent, an upload reused until it expires, and lineage on the
//! generated media. Also the upload flow's contract (task 2.1): initiate with the key, PUT the bytes without it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_generate::keys::{KeyStore, MemoryKeyStore};
use ove_generate::refs::{Ref, Role};
use ove_generate::{Kind, Probed, Provider, Request, execute, finish_ops, new_job, plan};
use serde_json::{Value, json};

fn doc() -> Document {
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "t_overlay", "name": "Overlay", "order": 0, "type": "video"}},
        {"op": "addMedia", "media": {"id": "m_a", "createdAt": 1, "addedAt": 1, "data": {"type": "image", "fileName": "a.png"}},
            "entry": {"mediaId": "m_a", "nativePath": "media/a.png", "ownedByBundle": true}},
        {"op": "addMedia", "media": {"id": "m_b", "createdAt": 1, "addedAt": 1, "data": {"type": "image", "fileName": "b.png"}},
            "entry": {"mediaId": "m_b", "nativePath": "media/b.png", "ownedByBundle": true}},
    ]))
    .unwrap();
    apply_batch(&Document::new("p", "P", 1), &ops).unwrap().doc
}

fn image(media: &str) -> Ref {
    Ref { role: Some(Role::Image), media: Some(media.into()), ..Default::default() }
}

#[test]
fn references_are_uploaded_once_sent_in_order_and_recorded() {
    // SAFETY: this binary has one test, so nothing reads the environment concurrently.
    unsafe { std::env::set_var("OVE_GENERATE_POLL_MS", "5") };
    let (base, seen) = common::serve(move |m, path, body, seen| {
        let host = std::env::var("OVE_FAL_QUEUE_URL").unwrap();
        match (m, path) {
            ("POST", "/storage/upload/initiate") => {
                let b: Value = serde_json::from_str(body).unwrap();
                let n = seen.lock().unwrap().iter().filter(|s| s.1.starts_with("/storage/upload/initiate")).count();
                let name = b["file_name"].as_str().unwrap().to_string();
                let v = json!({"upload_url": format!("{host}/put/{n}-{name}"), "file_url": format!("https://v3.fal.media/files/{n}-{name}")});
                (200, "application/json", serde_json::to_vec(&v).unwrap())
            }
            ("PUT", p) if p.starts_with("/put/") => (200, "text/plain", vec![]),
            ("POST", p) if p.starts_with("/fal-ai/") => {
                let v = json!({"request_id": "r1", "status_url": format!("{host}/q/status"), "response_url": format!("{host}/q/result")});
                (200, "application/json", serde_json::to_vec(&v).unwrap())
            }
            ("GET", "/q/status") => (200, "application/json", br#"{"status":"COMPLETED"}"#.to_vec()),
            ("GET", "/q/result") => (
                200,
                "application/json",
                serde_json::to_vec(&json!({"video": {"url": format!("{host}/out.mp4")}})).unwrap(),
            ),
            ("GET", "/out.mp4") => (200, "video/mp4", vec![7; 2048]),
            _ => (404, "application/json", b"{}".to_vec()),
        }
    });
    // SAFETY: as above.
    unsafe {
        std::env::set_var("OVE_FAL_QUEUE_URL", &base);
        std::env::set_var("OVE_FAL_REST_URL", &base);
    }
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path();
    std::fs::create_dir_all(bundle.join("media")).unwrap();
    std::fs::write(bundle.join("media/a.png"), b"\x89PNG first reference").unwrap();
    std::fs::write(bundle.join("media/b.png"), b"\x89PNG second reference").unwrap();
    let keys = MemoryKeyStore::default();
    keys.set(Provider::Fal, "fal-test-key-0123456789").unwrap();
    let d = doc();
    let model = Some("fal:vidu-q1-references".to_string());

    // Missing reference: refused at the plan, before a placeholder, an upload or a spend.
    let missing = Request {
        prompt: "@Image1 meets @Video1".into(),
        model: model.clone(),
        refs: vec![image("m_a")],
        ..Default::default()
    };
    let e = plan(&d, Kind::Video, &missing, "i_x").unwrap_err();
    assert!(e.contains("@Video1") && e.contains("nothing was spent"), "{e}");
    let too_many = Request {
        refs: (0..8).map(|_| image("m_a")).collect(),
        prompt: "x".into(),
        model: model.clone(),
        ..Default::default()
    };
    assert!(plan(&d, Kind::Video, &too_many, "i_x").unwrap_err().contains("at most 7"));
    assert!(seen.lock().unwrap().is_empty(), "nothing was sent");

    // Two references, in the order they were added.
    let req = Request {
        prompt: "@Image1 walks into @Image2".into(),
        model: model.clone(),
        refs: vec![image("m_a"), image("m_b")],
        seed: Some(11),
        ..Default::default()
    };
    let p = plan(&d, Kind::Video, &req, "i_gen").unwrap();
    assert_eq!(p.estimate_usd, Some(0.4));
    let d1 = apply_batch(&d, &p.ops).unwrap().doc;
    let mut job = new_job(&p, &req, "g_1", 1);
    execute(bundle, &mut job, &keys, &|| false).unwrap();
    let calls = seen.lock().unwrap().clone();
    let initiates: Vec<_> = calls.iter().filter(|c| c.1.starts_with("/storage/upload/initiate")).collect();
    assert_eq!(initiates.len(), 2);
    for i in &initiates {
        assert_eq!(i.1, "/storage/upload/initiate?storage_type=fal-cdn-v3");
        assert_eq!(i.2.get("authorization").map(String::as_str), Some("Key fal-test-key-0123456789"));
        let lifecycle: Value = serde_json::from_str(i.2.get("x-fal-object-lifecycle").unwrap()).unwrap();
        assert_eq!(lifecycle["expiration_duration_seconds"], ove_generate::refs::UPLOAD_TTL_S);
        let b: Value = serde_json::from_str(&i.3).unwrap();
        assert_eq!(b["content_type"], "image/png");
    }
    let puts: Vec<_> = calls.iter().filter(|c| c.0 == "PUT").collect();
    assert_eq!(puts.len(), 2);
    assert!(puts.iter().all(|c| !c.2.contains_key("authorization")), "the bytes go without the key");
    assert_eq!(puts[0].3, "\u{89}PNG first reference".replace('\u{89}', "\u{FFFD}"));
    let submit = calls.iter().find(|c| c.1 == "/fal-ai/vidu/q1/reference-to-video").unwrap();
    let body: Value = serde_json::from_str(&submit.3).unwrap();
    assert_eq!(body["prompt"], "@Image1 walks into @Image2");
    assert_eq!(
        body["reference_image_urls"],
        json!(["https://v3.fal.media/files/1-a.png", "https://v3.fal.media/files/2-b.png"]),
        "both images, in order"
    );

    // Lineage: model, prompt and both reference media ids.
    let fin = finish_ops(&d1, &job, job.output.as_deref().unwrap(), &Probed::default(), 2);
    let d2 = apply_batch(&d1, &fin).unwrap().doc;
    let media = d2.item("i_gen").unwrap().media_id().unwrap().to_string();
    let g = d2.project.media[&media].to_json()["data"]["generated"].clone();
    assert_eq!(g["model"], "fal:vidu-q1-references");
    assert_eq!(g["prompt"], "@Image1 walks into @Image2");
    assert_eq!(g["seed"], 11);
    let ids: Vec<&str> = g["refs"].as_array().unwrap().iter().map(|r| r["media"].as_str().unwrap()).collect();
    assert_eq!(ids, ["m_a", "m_b"]);

    // The same files again before the uploads expire: no new upload.
    seen.lock().unwrap().clear();
    let mut again = new_job(&p, &req, "g_2", 1);
    execute(bundle, &mut again, &keys, &|| false).unwrap();
    assert!(!seen.lock().unwrap().iter().any(|c| c.1.starts_with("/storage") || c.0 == "PUT"), "uploaded once");

    // After expiry: uploaded again.
    let later = 2 * ove_generate::refs::UPLOAD_TTL_S * 1000;
    let url = ove_generate::refs::upload(
        bundle,
        Provider::Fal,
        "fal-test-key-0123456789",
        &bundle.join("media/a.png"),
        later + ove_core::Clock::now_ms(&ove_core::SystemClock),
    )
    .unwrap();
    assert!(url.starts_with("https://v3.fal.media/files/"));
    assert_eq!(seen.lock().unwrap().iter().filter(|c| c.0 == "PUT").count(), 1);
    assert!(!bundle.join("cache/prep/g_1").exists(), "temporary files are gone");
}
