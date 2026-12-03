//! `ove generate action|transition|models --refresh` (extend-ai-generation-actions task 4.1) against a local stand-in
//! for fal's queue and storage: exit codes, the unknown-item error, the 15 s gap limit, an over-budget action that
//! waits for the person, and (with media support) an upscale that lands as a take.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use ove_core::ops::Op;
use serde_json::{Value, json};

/// A stand-in for fal: storage uploads, the queue and the output. Records each request's method and path.
fn fal() -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let (b2, s2) = (base.clone(), seen.clone());
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (base, seen) = (b2.clone(), s2.clone());
            std::thread::spawn(move || {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let mut parts = line.split_whitespace();
                let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
                let mut len = 0;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                seen.lock().unwrap().push(format!("{method} {target}"));
                let path = target.split('?').next().unwrap_or("").to_string();
                let out: Vec<u8> = match (method.as_str(), path.as_str()) {
                    ("POST", "/storage/upload/initiate") => serde_json::to_vec(
                        &json!({"upload_url": format!("{base}/put"), "file_url": "https://v3.fal.media/files/src.mp4"}),
                    )
                    .unwrap(),
                    ("POST", _) => serde_json::to_vec(&json!({"request_id": "r", "status_url": format!("{base}/q/status"), "response_url": format!("{base}/q/result")})).unwrap(),
                    ("GET", "/q/status") => br#"{"status":"COMPLETED"}"#.to_vec(),
                    ("GET", "/q/result") => serde_json::to_vec(&json!({"video": {"url": format!("{base}/out.mp4")}})).unwrap(),
                    _ => vec![7; 2048],
                };
                let mut w = c;
                let _ = write!(
                    w,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    out.len()
                );
                let _ = w.write_all(&out);
            });
        }
    });
    (base, seen)
}

fn ove(lib: &Path, config: &Path, env: &[(&str, &str)], args: &[&str]) -> (Option<i32>, Value, Value) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ove"));
    c.arg("--library").arg(lib).arg("--json").args(args).env_remove("OVE_LIBRARY").env_remove("FAL_KEY");
    c.env("OVE_CONFIG_DIR", config).env("OVE_GENERATE_POLL_MS", "10");
    for (k, v) in env {
        c.env(k, v);
    }
    let out = c.output().unwrap();
    let parse = |b: &[u8]| serde_json::from_slice(b).unwrap_or(Value::Null);
    (out.status.code(), parse(&out.stdout), parse(&out.stderr))
}

/// A project with a 4 s clip of a 60 s source on `t_v`, a 3 s gap, another clip, and a 20 s gap.
fn project(lib: &Path, footage: &Path) -> String {
    let l = ove_store::Library::open(lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = l.create("Promo").unwrap();
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addMedia", "media": {"id": "m_f", "createdAt": 1, "addedAt": 1,
            "data": {"type": "video", "fileName": "f.mp4", "width": 320, "height": 240, "duration": 60, "hasAudio": true}},
            "entry": {"mediaId": "m_f", "nativePath": footage.to_str().unwrap(), "ownedByBundle": false, "probeStatus": "probed"}},
        {"op": "addTrack", "track": {"id": "t_v", "name": "Video", "order": 0, "type": "video"}},
        {"op": "addItem", "item": {"id": "i_clip", "trackId": "t_v", "type": "video", "mediaItemId": "m_f",
            "startTime": 0, "endTime": 4, "trimStart": 10}},
        {"op": "addItem", "item": {"id": "i_b", "trackId": "t_v", "type": "video", "mediaItemId": "m_f", "startTime": 7, "endTime": 9}},
        {"op": "addItem", "item": {"id": "i_c", "trackId": "t_v", "type": "video", "mediaItemId": "m_f", "startTime": 29, "endTime": 31}},
    ]))
    .unwrap();
    p.apply(ops, ove_core::Source::Gui, None).unwrap();
    let id = p.doc().project.id.clone();
    p.close().unwrap();
    id
}

#[test]
fn action_and_transition_commands_check_before_spending() {
    let d = tempfile::tempdir().unwrap();
    let (lib, config) = (d.path().join("lib"), d.path().join("config"));
    let project_id = project(&lib, &d.path().join("missing.mp4"));
    let (base, seen) = fal();
    let env = [
        ("OVE_FAL_QUEUE_URL", base.as_str()),
        ("OVE_FAL_REST_URL", base.as_str()),
        ("FAL_KEY", "fal-test-key-0123456789"),
    ];

    // Dry run: the plan and the estimate (4 s at $0.08/s), nothing placed.
    let (code, v, e) =
        ove(&lib, &config, &env, &["generate", "action", "upscale", "Promo", "--item", "i_clip", "--dry-run"]);
    assert_eq!(code, Some(0), "{e}");
    assert_eq!(v["plan"]["estimateUsd"], 0.32);
    assert_eq!(v["plan"]["model"]["id"], "fal:topaz-upscale");
    // Without --yes: refused.
    let (code, _, e) = ove(&lib, &config, &env, &["generate", "action", "upscale", "Promo", "--item", "i_clip"]);
    assert_eq!((code, e["error"]["code"].as_str()), (Some(1), Some("confirm.required")));
    // An unknown item: the error names it.
    let (code, _, e) =
        ove(&lib, &config, &env, &["generate", "action", "upscale", "Promo", "--item", "i_nope", "--yes"]);
    assert_eq!(code, Some(1));
    assert!(e["error"]["message"].as_str().unwrap().contains("i_nope"), "{e}");
    // An action that does not fit the clip.
    let (code, _, e) = ove(&lib, &config, &env, &["generate", "action", "dub", "Promo", "--item", "i_clip", "--yes"]);
    assert_eq!(code, Some(1));
    assert!(e["error"]["message"].as_str().unwrap().contains("language"), "{e}");
    // The command line sends only the project's own media or files in its folder.
    let outside = d.path().join("private.png");
    std::fs::write(&outside, b"\x89PNG private").unwrap();
    let (code, _, e) = ove(
        &lib,
        &config,
        &env,
        &["generate", "video", "Promo", "x", "--image", outside.to_str().unwrap(), "--dry-run"],
    );
    assert_eq!((code, e["error"]["code"].as_str()), (Some(1), Some("file.outsideProject")), "{e}");
    let (code, _, e) = ove(
        &lib,
        &config,
        &env,
        &[
            "generate",
            "action",
            "lipsync",
            "Promo",
            "--item",
            "i_clip",
            "--audio",
            outside.to_str().unwrap(),
            "--dry-run",
        ],
    );
    assert_eq!((code, e["error"]["code"].as_str()), (Some(1), Some("file.outsideProject")), "{e}");
    // A voice clone needs --consent, and even with --yes it only waits for the person in the app: an agent with a
    // shell cannot clone a voice by itself.
    let (code, _, e) =
        ove(&lib, &config, &env, &["generate", "action", "voiceclone", "Promo", "--item", "i_clip", "--yes"]);
    assert_eq!((code, e["error"]["code"].as_str()), (Some(1), Some("consent.required")), "{e}");
    let el = [("ELEVENLABS_API_KEY", "el-test-key-0123456789abcdef"), ("OVE_ELEVENLABS_URL", base.as_str())];
    let (code, v, e) = ove(
        &lib,
        &config,
        &el,
        &["generate", "action", "voiceclone", "Promo", "--item", "i_clip", "--consent", "--yes", "--name", "Host"],
    );
    assert_eq!(code, Some(0), "{e}");
    assert_eq!(v["needsConfirmation"], true, "{v}");
    assert_eq!(v["model"], "elevenlabs:voice-clone");
    assert!(v["awaiting"]["reasons"][0].as_str().unwrap().contains("confirmation"));
    let bundle = lib.join("Promo.ove");
    let waiting = ove_generate::job::load(&bundle, v["id"].as_str().unwrap()).unwrap();
    assert!(waiting.awaiting.is_some() && waiting.request.action.as_ref().unwrap().consent);
    assert!(seen.lock().unwrap().is_empty(), "nothing sent to the provider");
    // A 20 s gap is too long.
    let (code, _, e) =
        ove(&lib, &config, &env, &["generate", "transition", "Promo", "--track", "t_v", "--at", "20", "--yes"]);
    assert_eq!(code, Some(1));
    assert!(e["error"]["message"].as_str().unwrap().contains("15 s"), "{e}");
    // The 3 s gap: the plan asks the transition model for 5 s, fitted by trim.
    let (code, v, _) =
        ove(&lib, &config, &env, &["generate", "transition", "Promo", "--track", "t_v", "--at", "5", "--dry-run"]);
    assert_eq!(code, Some(0));
    assert_eq!(
        (v["plan"]["seconds"].as_f64(), v["plan"]["model"]["id"].as_str()),
        (Some(5.0), Some("fal:kling-2.1-pro"))
    );
    assert!(seen.lock().unwrap().is_empty(), "nothing sent so far");

    // Over the project's budget: the job waits for the person in the app; nothing placed or sent.
    ove_generate::spend::ledger::set_project_budget(&config, &project_id, Some(0.1)).unwrap();
    let (code, v, e) =
        ove(&lib, &config, &env, &["generate", "action", "upscale", "Promo", "--item", "i_clip", "--yes"]);
    assert_eq!(code, Some(0), "{e}");
    assert_eq!(v["needsConfirmation"], true);
    assert!(v["awaiting"]["reasons"][0].as_str().unwrap().contains("budget"));
    assert!(seen.lock().unwrap().is_empty(), "nothing sent");
    let (_, src, _) = ove(&lib, &config, &[], &["source", "print", "Promo"]);
    assert!(!src["text"].as_str().unwrap().contains("pending={true}"), "no placeholder");
    let (_, list, _) = ove(&lib, &config, &[], &["generate", "list", "Promo"]);
    assert_eq!(list["jobs"][0]["awaiting"]["reasons"].as_array().unwrap().len(), 1);

    // models --refresh with no catalog source set: says so, keeps the embedded catalog.
    let (code, m, e) = ove(&lib, &config, &[], &["generate", "models", "--refresh"]);
    assert_eq!(code, Some(0), "{e}");
    assert_eq!(m["refresh"]["status"], "noSource");
    assert!(m["models"].as_array().unwrap().iter().any(|x| x["actions"].as_array().is_some_and(|a| !a.is_empty())));
}

/// Task 4.4: every `ove … # exit N` example in docs/cli/generate.md runs against the stand-ins with its exit code.
#[test]
fn the_generate_page_examples_run_with_their_exit_codes() {
    let d = tempfile::tempdir().unwrap();
    let (lib, config) = (d.path().join("lib"), d.path().join("config"));
    project(&lib, &d.path().join("missing.mp4"));
    let (base, seen) = fal();
    let env = [
        ("OVE_FAL_QUEUE_URL", base.as_str()),
        ("OVE_FAL_REST_URL", base.as_str()),
        ("FAL_KEY", "fal-test-key-0123456789"),
    ];
    let page =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli/generate.md")).unwrap();
    let mut in_sh = false;
    let mut ran = 0;
    for line in page.lines() {
        if line.starts_with("```") {
            in_sh = line == "```sh";
            continue;
        }
        if !in_sh || !line.starts_with("ove ") || !line.contains("# exit") {
            continue;
        }
        let (cmd, comment) = line.split_once('#').unwrap();
        let want: i32 = comment.trim().strip_prefix("exit ").unwrap().parse().unwrap();
        let args: Vec<&str> = cmd.split_whitespace().skip(1).filter(|a| *a != "--json").collect();
        let (code, out, err) = ove(&lib, &config, &env, &args);
        assert_eq!(code, Some(want), "`{}`\n{out}\n{err}", cmd.trim());
        ran += 1;
    }
    assert_eq!(ran, 9);
    assert!(seen.lock().unwrap().is_empty(), "no example sends anything");
}

#[cfg(feature = "media")]
#[test]
fn an_upscale_from_the_command_line_lands_as_a_take() {
    let d = tempfile::tempdir().unwrap();
    let footage = d.path().join("footage.mp4");
    let bin = std::env::var("OVE_FIXTURE_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    let made = Command::new(bin)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=320x240:r=10:d=60"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&footage)
        .status()
        .is_ok_and(|s| s.success());
    if !made {
        eprintln!("skipped: no ffmpeg CLI to make fixtures (set OVE_FIXTURE_FFMPEG)");
        return;
    }
    let (lib, config) = (d.path().join("lib"), d.path().join("config"));
    project(&lib, &footage);
    let (base, seen) = fal();
    let env = [
        ("OVE_FAL_QUEUE_URL", base.as_str()),
        ("OVE_FAL_REST_URL", base.as_str()),
        ("FAL_KEY", "fal-test-key-0123456789"),
    ];
    let (code, v, e) =
        ove(&lib, &config, &env, &["generate", "action", "upscale", "Promo", "--item", "i_clip", "--yes"]);
    assert_eq!(code, Some(0), "{e}");
    assert_eq!(v["status"], "succeeded", "{v}");
    assert!(v["id"].as_str().unwrap().starts_with("g_"), "the job id");
    let calls = seen.lock().unwrap().clone();
    assert!(calls.iter().any(|c| c.starts_with("POST /storage/upload/initiate")), "{calls:?}");
    assert!(calls.iter().any(|c| c == "PUT /put"));
    assert!(calls.iter().any(|c| c == "POST /fal-ai/topaz/upscale/video"));
    let (_, src, _) = ove(&lib, &config, &[], &["source", "print", "Promo"]);
    let text = src["text"].as_str().unwrap();
    assert!(text.contains("AI takes"), "a take lane above: {text}");
    assert!(!text.contains("pending={true}"), "filled: {text}");
}
