//! AI clip actions and transitions over `ove mcp` (extend-ai-generation-actions tasks 4.2 and 5.2a), against a local
//! stand-in for fal's queue and storage. A client without confirmation prompts cannot spend; an unknown item is
//! refused with its id; an action within budget runs once the person approves the price; an action over the session's
//! budget waits for the person in the app, with nothing placed or sent. No real keys; nothing leaves the machine.
#![cfg(feature = "media")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ove_core::ops::Op;
use ove_core::revision::Source;
use serde_json::{Value, json};

/// The fal stand-in: storage uploads, the queue (each request completes at once) and the output. Returns its address
/// and the paths of the submissions it received.
fn stand_in() -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let posts: Arc<Mutex<Vec<String>>> = Arc::default();
    let (b2, p2) = (base.clone(), posts.clone());
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (base, posts) = (b2.clone(), p2.clone());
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
                    if let Some((k, v)) = h.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let path = target.split('?').next().unwrap_or("").to_string();
                let out: Vec<u8> = match (method.as_str(), path.as_str()) {
                    ("POST", "/storage/upload/initiate") => {
                        json!({"upload_url": format!("{base}/put"), "file_url": "https://v3.fal.media/files/src.mp4"})
                            .to_string()
                            .into_bytes()
                    }
                    ("PUT", _) => vec![],
                    ("POST", p) => {
                        posts.lock().unwrap().push(p.to_string());
                        json!({"request_id": "r1", "status_url": format!("{base}/q/status"), "response_url": format!("{base}/q/result")}).to_string().into_bytes()
                    }
                    ("GET", "/q/status") => br#"{"status":"COMPLETED"}"#.to_vec(),
                    ("GET", "/q/result") => {
                        json!({"video": {"url": format!("{base}/out.mp4")}}).to_string().into_bytes()
                    }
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
    (base, posts)
}

/// A library with project "Demo": a clip showing 4 s of a 60 s source (made with the ffmpeg CLI), a 3 s gap and
/// another clip. `None` when no ffmpeg CLI is available.
fn setup() -> Option<(tempfile::TempDir, PathBuf, PathBuf)> {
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
        return None;
    }
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Demo").unwrap();
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addMedia", "media": {"id": "m_f", "createdAt": 1, "addedAt": 1,
            "data": {"type": "video", "fileName": "f.mp4", "width": 320, "height": 240, "duration": 60, "hasAudio": false}},
            "entry": {"mediaId": "m_f", "nativePath": footage.to_str().unwrap(), "ownedByBundle": false, "probeStatus": "probed"}},
        {"op": "addTrack", "track": {"id": "t_v", "name": "Video", "order": 0, "type": "video"}},
        {"op": "addItem", "item": {"id": "i_clip", "trackId": "t_v", "type": "video", "mediaItemId": "m_f",
            "startTime": 0, "endTime": 4, "trimStart": 10}},
        {"op": "addItem", "item": {"id": "i_b", "trackId": "t_v", "type": "video", "mediaItemId": "m_f", "startTime": 7, "endTime": 9}},
    ]))
    .unwrap();
    p.apply(ops, Source::Gui, None).unwrap();
    p.close().unwrap();
    let config = d.path().join("config");
    Some((d, lib, config))
}

struct Mcp {
    child: std::process::Child,
    out: BufReader<std::process::ChildStdout>,
    id: i64,
}

impl Mcp {
    fn start(lib: &Path, config: &Path, fal: &str, elicitation: bool) -> Mcp {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ove"))
            .arg("--library")
            .arg(lib)
            .args(["mcp", "--project", "Demo"])
            .env_remove("OVE_LIBRARY")
            .env("OVE_CONFIG_DIR", config)
            .env("OVE_FAL_QUEUE_URL", fal)
            .env("OVE_FAL_REST_URL", fal)
            .env("OVE_GENERATE_POLL_MS", "10")
            .env("FAL_KEY", "fal-stand-in-key-0123456789")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let mut m = Mcp { child, out, id: 0 };
        let caps = if elicitation { json!({"elicitation": {}}) } else { json!({}) };
        let init = m.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": caps, "clientInfo": {"name": "stand-in agent", "version": "1"}}),
        );
        assert!(init["result"].is_object(), "{init}");
        m
    }

    fn send(&mut self, v: &Value) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    fn read(&mut self) -> Value {
        let mut reply = String::new();
        self.out.read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap_or_else(|e| panic!("{e}: {reply}"))
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params}));
        self.read()
    }

    fn call(&mut self, tool: &str, args: Value) -> Value {
        self.request("tools/call", json!({"name": tool, "arguments": args}))["result"].clone()
    }

    /// A confirmed call whose price the person approves in the client (MCP elicitation). Returns the result and
    /// whether the person was asked.
    fn confirm_approving(&mut self, tool: &str, args: Value) -> (Value, bool) {
        self.id += 1;
        let call_id = self.id;
        self.send(&json!({"jsonrpc": "2.0", "id": call_id, "method": "tools/call", "params": {"name": tool, "arguments": args}}));
        let mut asked = false;
        loop {
            let msg = self.read();
            if msg["method"] == "elicitation/create" {
                asked = true;
                self.send(&json!({"jsonrpc": "2.0", "id": msg["id"], "result": {"action": "accept", "content": {"approve": true}}}));
                continue;
            }
            if msg["id"] == call_id {
                return (msg["result"].clone(), asked);
            }
        }
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn bundle(lib: &Path) -> PathBuf {
    ove_store::Library::open(lib, Arc::new(ove_core::SystemClock)).unwrap().find("Demo").unwrap()
}

fn project(lib: &Path) -> ove_store::Project {
    ove_store::Project::open(&bundle(lib), ove_store::Mode::ReadOnly, Arc::new(ove_core::SystemClock)).unwrap()
}

fn error_code(r: &Value) -> &str {
    r["structuredContent"]["error"]["code"].as_str().unwrap_or_else(|| panic!("not an error: {r}"))
}

#[test]
fn actions_need_a_person_and_refuse_unknown_items() {
    let Some((_d, lib, config)) = setup() else { return };
    let (fal, posts) = stand_in();
    let mut m = Mcp::start(&lib, &config, &fal, false);
    // The catalog's capabilities: which models do which action.
    let l = m.call("list_models", json!({"action": "upscale"}));
    let models = l["structuredContent"]["models"].as_array().unwrap();
    assert!(models.iter().all(|x| x["actions"].as_array().unwrap().iter().any(|a| a == "upscale")));
    assert!(models.iter().any(|x| x["modes"][0]["mode"] == "sourceVideo"), "{l}");
    // Unknown item: refused with its id, nothing spent.
    let r = m.call("ai_clip_action", json!({"action": "upscale", "item": "i_nope"}));
    assert_eq!(error_code(&r), "item.notFound");
    assert!(r["content"][0]["text"].as_str().unwrap().contains("i_nope"));
    // A quote, then a confirm from a client that cannot ask the person: refused, nothing spent.
    let q = m.call("ai_clip_action", json!({"action": "upscale", "item": "i_clip"}));
    assert_eq!(q["isError"], false, "{q}");
    assert_eq!(q["structuredContent"]["estimateUsd"], 0.32);
    let quote = q["structuredContent"]["quoteId"].as_str().unwrap().to_string();
    let r = m.call("ai_clip_action", json!({"action": "upscale", "item": "i_clip", "confirm": quote}));
    assert_eq!(error_code(&r), "confirm.required");
    // A transition quote and its limit.
    let t = m.call("generate_transition", json!({"track": "t_v", "at": 5}));
    assert_eq!(t["structuredContent"]["plan"]["model"], "fal:kling-2.1-pro", "{t}");
    let r = m.call("generate_transition", json!({"track": "t_v", "at": 30}));
    assert!(r["isError"] == true, "{r}");
    // Voice clones need the person's own consent.
    assert_eq!(
        error_code(&m.call("ai_clip_action", json!({"action": "voiceclone", "item": "i_clip"}))),
        "action.personOnly"
    );
    assert!(posts.lock().unwrap().is_empty());
    assert!(ove_generate::job::list(&bundle(&lib)).is_empty());
}

#[test]
fn within_budget_it_runs_and_over_budget_it_waits_for_the_person() {
    let Some((_d, lib, config)) = setup() else { return };
    let (fal, posts) = stand_in();
    // The session's budget: one upscale of the 4 s clip ($0.32) fits; one of the 2 s clip ($0.16) more does not.
    ove_tools::session::set_spend_cap_usd(&config, 0.4).unwrap();
    let mut m = Mcp::start(&lib, &config, &fal, true);

    // 1. Within budget: quote, confirm, the person approves the price, the job runs and the take fills.
    let args = json!({"action": "upscale", "item": "i_clip"});
    let q = m.call("ai_clip_action", args.clone());
    assert_eq!(q["structuredContent"]["needsConfirmation"], false, "{q}");
    let mut c = args.clone();
    c["confirm"] = q["structuredContent"]["quoteId"].clone();
    let (r, asked) = m.confirm_approving("ai_clip_action", c);
    assert!(asked, "the person approved the price");
    assert_eq!(r["isError"], false, "{r}");
    let job = r["structuredContent"]["jobId"].as_str().unwrap().to_string();
    let take = r["structuredContent"]["itemId"].as_str().unwrap().to_string();
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let st = m.call("generation_status", json!({"id": job, "wait": true}));
        let status = st["structuredContent"]["status"].as_str().unwrap_or_default().to_string();
        if status == "succeeded" {
            break;
        }
        assert!(!["failed", "cancelled"].contains(&status.as_str()), "{st}");
        assert!(Instant::now() < deadline, "{st}");
    }
    assert_eq!(posts.lock().unwrap().as_slice(), ["/fal-ai/topaz/upscale/video"]);
    let deadline = Instant::now() + Duration::from_secs(30);
    while project(&lib).doc().item(&take).is_some_and(|i| i.is_pending()) {
        assert!(Instant::now() < deadline, "the take was not filled");
        std::thread::sleep(Duration::from_millis(100));
    }
    let doc = project(&lib).doc().clone();
    let t = doc.item(&take).unwrap();
    assert_eq!((t.start, t.end), (0, 4_000_000), "over the clip's span");
    assert_ne!(t.track_id, "t_v", "on the lane above");

    // 2. Over budget ($0.32 + $0.16 > $0.40): the quote says so; the confirmed call waits for the person in the app.
    let args = json!({"action": "upscale", "item": "i_b"});
    let q = m.call("ai_clip_action", args.clone());
    assert_eq!(q["structuredContent"]["needsConfirmation"], true, "{q}");
    let mut c = args;
    c["confirm"] = q["structuredContent"]["quoteId"].clone();
    let rev = project(&lib).rev();
    let (r, asked) = m.confirm_approving("ai_clip_action", c);
    assert!(!asked, "the client cannot approve an over-budget spend");
    assert_eq!(r["isError"], false, "{r}");
    let s = &r["structuredContent"];
    assert_eq!((s["status"].as_str(), s["spent"].as_bool()), (Some("needsConfirmation"), Some(false)));
    let waiting = s["jobId"].as_str().unwrap().to_string();
    let st = m.call("generation_status", json!({"id": waiting}));
    assert_eq!(st["structuredContent"]["state"], "needsConfirmation", "{st}");
    assert_eq!(posts.lock().unwrap().len(), 1, "nothing sent for the waiting job");
    assert_eq!(project(&lib).rev(), rev, "nothing placed");

    // The person declines it in the app: the agent sees it declined; nothing was spent.
    ove_generate::job::decline(&bundle(&lib), &waiting, 1).unwrap();
    let st = m.call("generation_status", json!({"id": waiting}));
    assert_eq!(st["structuredContent"]["state"], "declined", "{st}");
    let ledger = ove_generate::spend::ledger::entries(&bundle(&lib));
    let by: Vec<(&str, &str)> = ledger.iter().map(|e| (e.status.as_str(), e.by.as_str())).collect();
    assert!(by.contains(&("done", "stand-in agent")) && by.contains(&("declined", "stand-in agent")), "{by:?}");
    assert_eq!(posts.lock().unwrap().len(), 1);
}
