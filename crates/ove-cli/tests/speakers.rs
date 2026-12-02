//! Speakers through the CLI (add-speakers-and-caption-tools tasks 1.3–1.5): identify matches cached analyses into
//! project speakers in a fixed order (the order files are named or were analysed does not matter), renames through
//! the timeline.tsx header are one revision that undo reverts, merges in one file leave other files alone, an unknown
//! id is refused with no revision, the transcript lists speaker runs, and without the model nothing is downloaded.
//! The analyses are written into the bundle cache here (the model's part is covered by `speakers_model.rs`).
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

use ove_analyze::speakers::{self as sp, Window, cluster::normalized};
use serde_json::{Value, json};

fn ove(lib: &Path, models: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .args(args)
        .env_remove("OVE_LIBRARY")
        .env("OVE_MODELS_DIR", models)
        .env_remove("OVE_ONNXRUNTIME_LIB")
        .output()
        .unwrap()
}

fn ok(o: &Output) -> Value {
    assert!(
        o.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    serde_json::from_slice(&o.stdout).unwrap()
}

fn err(o: &Output) -> Value {
    assert!(!o.status.success(), "expected a refusal: {}", String::from_utf8_lossy(&o.stdout));
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| serde_json::from_slice(&o.stderr).unwrap())
}

/// A voice: a unit vector along `axis` with a little wobble.
fn voice(axis: usize, wobble: f32) -> Vec<f32> {
    let mut v = vec![0.0; sp::DIM];
    v[axis] = 1.0;
    v[(axis + 11) % sp::DIM] = wobble;
    normalized(&v)
}

/// An analysis of turns of 6 windows each (4.5 s), one voice axis per turn.
fn analysis(axes: &[usize]) -> (sp::FileAnalysis, Vec<Vec<f32>>) {
    let wins: Vec<Window> =
        (0..axes.len() as i64 * 6).map(|i| Window { start_us: i * 750_000, end_us: i * 750_000 + 1_500_000 }).collect();
    let emb: Vec<Vec<f32>> = (0..wins.len()).map(|i| voice(axes[i / 6], 0.02 * (i % 3) as f32)).collect();
    (sp::analyse(&wins, &emb, sp::DEFAULT_THRESHOLD, "test"), emb)
}

/// A project "Talk" with media a, b and c (content ids cid_a…) and their speaker analyses in the cache: voice 1 in
/// all three files, voice 2 in a, voice 3 in b. Media a has a transcript.
fn setup(dir: &Path) -> (PathBuf, PathBuf) {
    let lib = dir.join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Talk").unwrap();
    let mut ops = vec![json!({"op": "addTrack", "track": {"id": "t_a", "name": "Audio", "order": 0, "type": "audio"}})];
    for (i, m) in ["a", "b", "c"].iter().enumerate() {
        ops.push(json!({"op": "addMedia",
            "media": {"id": m, "data": {"type": "audio", "fileName": format!("{m}.wav"), "duration": 30}},
            "entry": {"mediaId": m, "nativePath": dir.join(format!("{m}.wav")).display().to_string(), "ownedByBundle": false, "contentId": format!("cid_{m}")}}));
        ops.push(json!({"op": "addItem", "item": {"id": format!("i_{m}"), "trackId": "t_a", "type": "audio",
            "startTime": i * 30, "endTime": i * 30 + 13, "mediaItemId": m}}));
    }
    let ops: Vec<ove_core::Op> = serde_json::from_value(Value::Array(ops)).unwrap();
    p.apply(ops, ove_core::Source::Gui, None).unwrap();
    let bundle = p.bundle().to_path_buf();
    p.close().unwrap();
    for (m, axes) in [("a", vec![1, 2, 1]), ("b", vec![3, 1]), ("c", vec![1])] {
        let (a, emb) = analysis(&axes);
        sp::store(&bundle, &format!("cid_{m}"), &a, &emb).unwrap();
    }
    // Words of media a: "hello there" in the first turn (voice 1), "hi" in the second (voice 2).
    let w = |t: &str, s: f64, e: f64| ove_transcribe::Word {
        text: t.into(),
        start_us: (s * 1e6) as i64,
        end_us: (e * 1e6) as i64,
        confidence: 0.9,
    };
    let t = ove_transcribe::Transcript {
        language: "en".into(),
        model: "base".into(),
        words: vec![w("hello", 1.0, 1.4), w("there.", 1.5, 2.0), w("hi", 6.0, 6.5), w("again", 11.0, 11.5)],
        duration_us: 30_000_000,
    };
    ove_transcribe::cache::store(&bundle, &ove_transcribe::cache::transcript_key("cid_a", "base", None, false), &t);
    (lib, bundle)
}

fn history(lib: &Path, models: &Path) -> usize {
    ok(&ove(lib, models, &["history", "Talk", "--json"]))["revisions"].as_array().unwrap().len()
}

fn maps(lib: &Path, models: &Path) -> Value {
    let doc: Value = serde_json::from_str(
        &std::fs::read_to_string(lib.join("Talk.ove").join("project.json")).unwrap_or_else(|_| {
            let list = ok(&ove(lib, models, &["project", "show", "Talk", "--json"]));
            panic!("no project.json: {list}")
        }),
    )
    .unwrap();
    let media = doc["project"]["media"].as_array().unwrap();
    json!(
        media
            .iter()
            .map(|m| (m["id"].as_str().unwrap().to_string(), m["speakerMap"].clone()))
            .collect::<serde_json::Map<_, _>>()
    )
}

#[test]
fn identify_matches_files_in_any_order_and_one_voice_is_one_speaker() {
    let d = tempfile::tempdir().unwrap();
    let models = d.path().join("models");
    let (lib, _) = setup(d.path());
    let n = history(&lib, &models);
    let r = ok(&ove(&lib, &models, &["speakers", "identify", "Talk", "c", "a", "b", "--json"]));
    assert_eq!(r["status"], "ready");
    assert_eq!(history(&lib, &models), n + 1, "one revision");
    let first = maps(&lib, &models);
    // Voice 1 is one speaker in all three files; voices 2 and 3 are two more.
    let v1 = first["a"]["c0"].as_str().unwrap().to_string();
    assert_eq!(first["b"]["c1"], v1);
    assert_eq!(first["c"]["c0"], v1);
    assert_ne!(first["a"]["c1"], first["b"]["c0"]);
    let list = ok(&ove(&lib, &models, &["speakers", "list", "Talk", "--json"]));
    assert_eq!(list["speakers"].as_array().unwrap().len(), 3);

    // The same files named in another order, in a fresh project, give the same speakers.
    let d2 = tempfile::tempdir().unwrap();
    let (lib2, _) = setup(d2.path());
    ok(&ove(&lib2, &models, &["speakers", "identify", "Talk", "b", "c", "a", "--json"]));
    assert_eq!(maps(&lib2, &models), first);
    // And identifying them one at a time in yet another order matches voice 1 the same way.
    let d3 = tempfile::tempdir().unwrap();
    let (lib3, _) = setup(d3.path());
    for m in ["c", "b", "a"] {
        ok(&ove(&lib3, &models, &["speakers", "identify", "Talk", m, "--json"]));
    }
    let third = maps(&lib3, &models);
    let v1 = third["c"]["c0"].clone();
    assert_eq!(third["b"]["c1"], v1);
    assert_eq!(third["a"]["c0"], v1);

    // Identifying again changes nothing.
    let n = history(&lib, &models);
    let r = ok(&ove(&lib, &models, &["speakers", "identify", "Talk", "--json"]));
    assert_eq!(r["added"], json!([]));
    assert_eq!(history(&lib, &models), n);
}

#[test]
fn a_header_rename_is_one_revision_and_undo_restores_it() {
    let d = tempfile::tempdir().unwrap();
    let models = d.path().join("models");
    let (lib, bundle) = setup(d.path());
    ok(&ove(&lib, &models, &["speakers", "identify", "Talk", "--json"]));
    let printed = ok(&ove(&lib, &models, &["source", "print", "Talk", "--json"]));
    let text = printed["text"].as_str().unwrap();
    assert!(text.contains(r#" * speakers: S1 "S1" #e5484d, S2 "S2" #3e63dd, S3 "S3" #30a46c"#), "{text}");
    let edited = text.replacen(r#"S2 "S2""#, r#"S2 "Host""#, 1);
    let file = d.path().join("t.tsx");
    std::fs::write(&file, edited).unwrap();
    let n = history(&lib, &models);
    let r = ok(&ove(&lib, &models, &["source", "apply", "Talk", file.to_str().unwrap(), "--json"]));
    assert_eq!(r["summary"], "changed 1 speaker", "{r}");
    assert_eq!(history(&lib, &models), n + 1);
    let list = ok(&ove(&lib, &models, &["speakers", "list", "Talk", "--json"]));
    assert_eq!(list["speakers"][1]["name"], "Host");
    ok(&ove(&lib, &models, &["undo", bundle.to_str().unwrap(), "--json"]));
    let list = ok(&ove(&lib, &models, &["speakers", "list", "Talk", "--json"]));
    assert_eq!(list["speakers"][1]["name"], "S2");
}

#[test]
fn merge_split_rename_and_refusals() {
    let d = tempfile::tempdir().unwrap();
    let models = d.path().join("models");
    let (lib, _) = setup(d.path());
    ok(&ove(&lib, &models, &["speakers", "identify", "Talk", "--json"]));
    let before = maps(&lib, &models);
    let (s1, s_a2) = (before["a"]["c0"].as_str().unwrap().to_string(), before["a"]["c1"].as_str().unwrap().to_string());

    // Unknown ids are refused, named, with no revision.
    let n = history(&lib, &models);
    let e = err(&ove(&lib, &models, &["speakers", "merge", "Talk", "S9", &s1, "--json"]));
    assert_eq!(e["error"]["code"], "speaker.unknown", "{e}");
    assert!(e["error"]["message"].as_str().unwrap().contains("S9"));
    let e = err(&ove(&lib, &models, &["speakers", "rename", "Talk", "S9", "X", "--json"]));
    assert_eq!(e["error"]["code"], "speaker.unknown");
    assert_eq!(history(&lib, &models), n);

    // Merge the second voice of file a into voice 1 there only: other files keep their speakers.
    ok(&ove(&lib, &models, &["speakers", "merge", "Talk", &s_a2, &s1, "--media", "a", "--json"]));
    let after = maps(&lib, &models);
    assert_eq!(after["a"]["c1"], s1);
    assert_eq!(after["b"], before["b"]);
    assert_eq!(after["c"], before["c"]);
    assert_eq!(history(&lib, &models), n + 1);

    // Split voice 1 in file c: a new speaker for the second part.
    let r = ok(&ove(&lib, &models, &["speakers", "split", "Talk", &s1, "--media", "c", "--name", "Guest", "--json"]));
    assert_eq!(r["added"]["name"], "Guest");
    let after = maps(&lib, &models);
    assert_eq!(after["c"]["c0a"], s1);
    assert_eq!(after["c"]["c0b"], r["added"]["id"]);

    ok(&ove(&lib, &models, &["speakers", "color", "Talk", &s1, "#00FF00", "--json"]));
    let list = ok(&ove(&lib, &models, &["speakers", "list", "Talk", "--json"]));
    assert_eq!(list["speakers"][0]["color"], "#00ff00");
    let e = err(&ove(&lib, &models, &["speakers", "color", "Talk", &s1, "green", "--json"]));
    assert_eq!(e["error"]["code"], "argument.invalid");
}

#[test]
fn the_transcript_lists_speaker_runs() {
    let d = tempfile::tempdir().unwrap();
    let models = d.path().join("models");
    let (lib, _) = setup(d.path());
    ok(&ove(&lib, &models, &["speakers", "identify", "Talk", "--json"]));
    ok(&ove(&lib, &models, &["speakers", "rename", "Talk", "S1", "Host", "--json"]));
    let t = ok(&ove(&lib, &models, &["transcript", "Talk", "--json"]));
    let runs = t["speakerRuns"].as_array().unwrap_or_else(|| panic!("{t}"));
    let who: Vec<(&str, &str, u64)> = runs
        .iter()
        .map(|r| (r["speaker"].as_str().unwrap(), r["name"].as_str().unwrap(), r["words"].as_u64().unwrap()))
        .collect();
    assert_eq!(who, vec![("S1", "Host", 2), ("S2", "S2", 1), ("S1", "Host", 1)]);
    assert_eq!(t["words"][0]["speaker"], "S1");
}

#[test]
fn without_the_model_nothing_is_downloaded_and_nothing_changes() {
    let d = tempfile::tempdir().unwrap();
    let models = d.path().join("models");
    let (lib, bundle) = setup(d.path());
    // A file with no cached analysis needs the model.
    std::fs::remove_file(sp::cache_path(&bundle, "cid_b")).unwrap();
    let n = history(&lib, &models);
    let r = ok(&ove(&lib, &models, &["speakers", "identify", "Talk", "b", "--json"]));
    assert_eq!(r["status"], "modelNotInstalled", "{r}");
    assert_eq!(r["model"], "campplus-voxceleb");
    assert_eq!(r["downloadBytes"], 29_596_979);
    assert_eq!(history(&lib, &models), n);
    assert!(!models.join("campplus-voxceleb").exists(), "nothing was downloaded");
}

/// One MCP request after another over `ove mcp`.
fn mcp(lib: &Path, models: &Path, calls: &[(&str, Value)]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .arg("mcp")
        .env_remove("OVE_LIBRARY")
        .env("OVE_MODELS_DIR", models)
        .env("OVE_MCP_HOLD_MS", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut replies = Vec::new();
    let init = ("initialize", json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": "contract"}}));
    for (i, (method, params)) in std::iter::once(&init).chain(calls.iter()).enumerate() {
        let msg = json!({"jsonrpc": "2.0", "id": i + 1, "method": method, "params": params});
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
        let mut reply = String::new();
        out.read_line(&mut reply).unwrap();
        replies.push(serde_json::from_str::<Value>(&reply).unwrap());
    }
    let _ = child.kill();
    let _ = child.wait();
    replies.remove(0);
    replies
}

#[test]
fn the_speaker_tools_answer_their_contract_over_mcp() {
    let d = tempfile::tempdir().unwrap();
    let models = d.path().join("models");
    let (lib, _) = setup(d.path());
    let call = |name: &str, args: Value| ("tools/call", json!({"name": name, "arguments": args}));
    let r = mcp(
        &lib,
        &models,
        &[
            ("tools/list", json!({})),
            call("identify_speakers", json!({"project": "Talk"})),
            call("merge_speakers", json!({"project": "Talk", "from": "S7", "into": "S1"})),
            call("update_speaker", json!({"project": "Talk", "id": "S2", "name": "Host"})),
            call("list_speakers", json!({"project": "Talk"})),
            call("get_transcript", json!({"project": "Talk"})),
        ],
    );
    let tools = r[0]["result"]["tools"].as_array().unwrap();
    for name in ["identify_speakers", "list_speakers", "update_speaker", "merge_speakers", "split_speaker"] {
        let t = tools.iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("{name} is listed"));
        assert_eq!(t["inputSchema"]["type"], "object", "{name}");
    }
    let req = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap()["inputSchema"]["required"].clone();
    assert!(req("merge_speakers").as_array().unwrap().contains(&json!("from")));
    assert!(req("split_speaker").as_array().unwrap().contains(&json!("media")));
    assert_eq!(r[1]["result"]["isError"], false, "{}", r[1]);
    assert_eq!(r[1]["result"]["structuredContent"]["added"].as_array().unwrap().len(), 3);
    let refused = &r[2]["result"];
    assert_eq!(refused["isError"], true);
    assert_eq!(refused["structuredContent"]["error"]["code"], "speaker.unknown");
    assert!(refused["structuredContent"]["error"]["message"].as_str().unwrap().contains("S7"));
    assert_eq!(r[3]["result"]["isError"], false);
    assert_eq!(r[4]["result"]["structuredContent"]["speakers"][1]["name"], "Host");
    let runs = &r[5]["result"]["structuredContent"]["speakerRuns"];
    assert_eq!(runs[1]["name"], "Host", "{runs}");
}
