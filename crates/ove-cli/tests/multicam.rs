//! add-timelines-nesting-and-multicam 3.2 and 3.4: `ove multicam create` syncs three cameras that recorded the same
//! sound and leaves an unrelated file at 0 with low confidence, as one revision; `ove multicam switch|show`; and the
//! MCP contract of `show_multicam`, `switch_angle` (with the coverage refusal) on the same project.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]
#![cfg(feature = "media")]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;

use ove_analyze::synth::{Recording, Scene};
use serde_json::{Value, json};

fn ove(lib: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .args(args)
        .env_remove("OVE_LIBRARY")
        .output()
        .unwrap()
}

fn ok(o: &Output) -> Value {
    assert!(o.status.success(), "{} / {}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

/// Project "Shoot" with media only: cameras A (from the start), B (2.5 s later) and C (6 s later) of one scene, and
/// an unrelated recording.
fn setup(dir: &Path) -> PathBuf {
    let scene = Scene::speech(23);
    let files = [
        ("cam_a", 30.0, Recording::new(scene, 0.0, 30.0).noise(15.0, 1)),
        ("cam_b", 24.0, Recording::new(scene, 2.5, 24.0).lowpass(5_000.0).noise(12.0, 2)),
        ("cam_c", 20.0, Recording::new(scene, 6.0, 20.0).noise(12.0, 3)),
        ("other", 20.0, Recording::new(Scene::speech(91), 0.0, 20.0).noise(10.0, 4)),
    ];
    let lib = dir.join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Shoot").unwrap();
    let mut ops = vec![];
    for (id, secs, r) in &files {
        let path = dir.join(format!("{id}.wav"));
        std::fs::write(&path, r.wav()).unwrap();
        let mut entry = json!({"mediaId": id, "nativePath": path.display().to_string(), "ownedByBundle": false});
        entry.as_object_mut().unwrap().extend(ove_store::media::identity_fields(&path));
        let kind = if id.starts_with("cam") { "video" } else { "audio" };
        ops.push(json!({"op": "addMedia", "media": {"id": id, "data": {"type": kind, "fileName": format!("{id}.wav"),
            "duration": secs, "hasAudio": true}}, "entry": entry}));
    }
    let ops: Vec<ove_core::Op> = serde_json::from_value(Value::Array(ops)).unwrap();
    p.apply(ops, ove_core::Source::Gui, None).unwrap();
    p.close().unwrap();
    lib
}

fn revisions(lib: &Path) -> usize {
    ok(&ove(lib, &["history", "Shoot", "--json"]))["revisions"].as_array().unwrap().len()
}

#[test]
fn three_synced_cameras_and_one_unrelated_file() {
    let d = tempfile::tempdir().unwrap();
    let lib = setup(d.path());
    let before = revisions(&lib);
    let v = ok(&ove(
        &lib,
        &["multicam", "create", "Shoot", "cam_a", "cam_b", "cam_c", "other", "--name", "Interview", "--json"],
    ));
    assert_eq!(revisions(&lib), before + 1, "one revision");
    let members = v["members"].as_array().unwrap();
    assert_eq!(members.len(), 4, "{v}");
    let by = |i: usize| &members[i];
    assert_eq!(by(0)["status"], "reference");
    for (i, at) in [(1, 2.5), (2, 6.0)] {
        assert_eq!(by(i)["status"], "placed", "{v}");
        assert!(by(i)["confidence"].as_f64().unwrap() > 0.2, "{v}");
        assert!((by(i)["start"].as_f64().unwrap() - at).abs() <= 0.002, "{v}");
    }
    assert_ne!(by(3)["status"], "placed", "{v}");
    assert_eq!(by(3)["lowConfidence"], true);
    let doc: Value = serde_json::from_slice(&std::fs::read(lib.join("Shoot.ove/project.json")).unwrap()).unwrap();
    let other = doc["project"]["timelineItems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["mediaItemId"] == "other")
        .unwrap()
        .clone();
    assert_eq!(other["startTime"], 0, "unrelated sound stays at 0");
    assert!(lib.join("Shoot.ove/timelines/tl_interview.tsx").exists());

    // The program: switch to camera B (number 2) from 10 s to 14 s, then show the cut.
    let s = ok(&ove(&lib, &["multicam", "switch", "Shoot", "2", "--from", "10", "--to", "14", "--json"]));
    let cut: Vec<(f64, f64)> = s["cut"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["start"].as_f64().unwrap(), c["end"].as_f64().unwrap()))
        .collect();
    assert_eq!(cut.len(), 3, "{s}");
    let show = ok(&ove(&lib, &["multicam", "show", "Shoot", "--json"]));
    assert_eq!(show["cut"][1]["angleLabel"], "cam_b");
    assert_eq!(show["groups"][0]["members"].as_array().unwrap().len(), 4);
}

#[test]
fn mcp_agent_reads_the_cut_and_is_refused_without_coverage() {
    let d = tempfile::tempdir().unwrap();
    let lib = setup(d.path());
    ok(&ove(&lib, &["multicam", "create", "Shoot", "cam_a", "cam_b", "cam_c", "--name", "Cams", "--json"]));
    let mut child = Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(&lib)
        .arg("mcp")
        .env_remove("OVE_LIBRARY")
        .env("OVE_CONFIG_DIR", d.path().join("config"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut n = 0;
    let mut request = |method: &str, params: Value| -> Value {
        n += 1;
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": n, "method": method, "params": params})).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "agent"}}),
    );
    let tools = request("tools/list", json!({}));
    for name in ["create_multicam", "switch_angle", "show_multicam", "list_timelines", "nest_items", "flatten_nest"] {
        assert!(tools["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == name), "{name}");
    }
    let mut call =
        |name: &str, args: Value| request("tools/call", json!({"name": name, "arguments": args}))["result"].clone();
    let cut = call("show_multicam", json!({"project": "Shoot"}));
    assert_eq!(cut["isError"], false, "{cut}");
    let range = &cut["structuredContent"]["cut"][0];
    assert_eq!(range["angleLabel"], "cam_a");
    assert_eq!(range["audioLabels"], json!(["cam_a"]));
    // Camera C starts 6 s in: switching to it over 2–4 s has no footage.
    let refused = call("switch_angle", json!({"project": "Shoot", "angle": "cam_c", "from": 2, "to": 4}));
    assert_eq!(refused["isError"], true);
    assert_eq!(refused["structuredContent"]["error"]["code"], "multicam.noCoverage");
    let switched = call("switch_angle", json!({"project": "Shoot", "angle": "cam_c", "from": 8, "to": 12}));
    assert_eq!(switched["isError"], false, "{switched}");
    assert_eq!(switched["structuredContent"]["cut"][1]["angleLabel"], "cam_c");
    let _ = child.kill();
    let _ = child.wait();
}
