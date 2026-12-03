//! add-audio-intelligence 4.4: `ove audio denoise` stores the amount as one revision, MCP `denoise_audio` does the
//! same, and export makes missing cleaned copies first: a copy that cannot be made fails the export naming the item
//! and leaves no file, unless unprocessed sound is allowed, when the result lists the item. The export with a real
//! clean-up runs when the model is installed in `OVE_MODELS_DIR` and `OVE_ONNXRUNTIME_LIB` names the runtime (else
//! "skipped"); tests never download.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use serde_json::{Value, json};

fn ove(lib: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .args(args)
        .env_remove("OVE_LIBRARY")
        .env("OVE_EXPORT_QUEUE_DIR", lib.join("queue"))
        .output()
        .unwrap()
}

fn json_out(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
        let text = String::from_utf8_lossy(&o.stdout);
        // Progress lines may come first: the receipt is the last line.
        text.lines()
            .last()
            .and_then(|l| serde_json::from_str(l).ok())
            .unwrap_or_else(|| panic!("stdout: {text}\nstderr: {}", String::from_utf8_lossy(&o.stderr)))
    })
}

/// A library with project Talk: video item `v` of `media` (content id `cid`, `secs` long) and text item `t`.
fn setup(dir: &Path, media: &Path, secs: f64) -> PathBuf {
    let lib = dir.join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Talk").unwrap();
    let ops: Vec<ove_core::Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "t_main", "name": "Main", "order": 0, "type": "audio"}},
        {"op": "addTrack", "track": {"id": "t_text", "name": "Text", "order": 1, "type": "video"}},
        {"op": "addMedia", "media": {"id": "m", "data": {"type": "audio", "fileName": "talk.wav", "duration": secs, "hasAudio": true}},
         "entry": {"mediaId": "m", "nativePath": media.display().to_string(), "ownedByBundle": false, "contentId": "cid"}},
        {"op": "addItem", "item": {"id": "v", "trackId": "t_main", "type": "audio", "startTime": 0, "endTime": secs, "mediaItemId": "m"}},
        {"op": "addItem", "item": {"id": "t", "trackId": "t_text", "type": "text", "startTime": 0, "endTime": 1, "textContent": "Hi"}}
    ]))
    .unwrap();
    p.apply(ops, ove_core::Source::Gui, None).unwrap();
    p.close().unwrap();
    lib
}

#[cfg(feature = "media")]
fn bundle(lib: &Path) -> PathBuf {
    std::fs::read_dir(lib)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "ove"))
        .expect("the project bundle")
}

fn revisions(lib: &Path) -> usize {
    json_out(&ove(lib, &["history", "Talk", "--json"]))["revisions"].as_array().unwrap().len()
}

#[cfg(feature = "media")]
/// A mono 48 kHz float WAV.
fn wav(path: &Path, x: &[f32]) {
    let data: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for b in [16u32.to_le_bytes().to_vec(), 3u16.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec()] {
        out.extend(b);
    }
    out.extend_from_slice(&48_000u32.to_le_bytes());
    out.extend_from_slice(&(48_000u32 * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::write(path, out).unwrap();
}

#[cfg(feature = "media")]
/// Noise (xorshift white noise) for 2 s, with a tone in it from `tone_from` (samples).
fn noisy_tone(tone_from: usize) -> Vec<f32> {
    let mut s = 0x2545_f491_4f6c_dd1du64;
    (0..96_000)
        .map(|i| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let w = (s >> 11) as f32 / (1u64 << 52) as f32 - 1.0;
            let tone =
                if i >= tone_from { 0.2 * (i as f32 * 220.0 * std::f32::consts::TAU / 48_000.0).sin() } else { 0.0 };
            tone + 0.05 * w
        })
        .collect()
}

#[test]
fn denoise_is_stored_as_one_revision_and_applied() {
    let d = tempfile::tempdir().unwrap();
    let lib = setup(d.path(), &d.path().join("talk.wav"), 10.0);
    let before = revisions(&lib);
    let o = ove(&lib, &["audio", "denoise", "Talk", "v", "--amount", "70", "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let v = json_out(&o);
    assert_eq!((v["applied"].as_bool(), v["amount"].as_f64()), (Some(true), Some(70.0)), "{v}");
    assert!(v["note"].as_str().unwrap().contains("original sound"), "{v}");
    assert!(v.get("warnings").is_none_or(|w| !w.to_string().contains("denoise")), "{v}");
    assert_eq!(revisions(&lib), before + 1);
    let text = json_out(&ove(&lib, &["source", "print", "Talk", "--json"]))["text"].as_str().unwrap().to_string();
    assert!(text.contains("denoise={70}"), "{text}");
    // Off clears it, as one more revision.
    json_out(&ove(&lib, &["audio", "denoise", "Talk", "v", "--off", "--json"]));
    assert_eq!(revisions(&lib), before + 2);
    let text = json_out(&ove(&lib, &["source", "print", "Talk", "--json"]))["text"].as_str().unwrap().to_string();
    assert!(!text.contains("denoise="), "{text}");
    // Undo brings the amount back.
    json_out(&ove(&lib, &["undo", "Talk", "--json"]));
    let text = json_out(&ove(&lib, &["source", "print", "Talk", "--json"]))["text"].as_str().unwrap().to_string();
    assert!(text.contains("denoise={70}"), "{text}");
    // Refusals: a text item, an amount out of range.
    let o = ove(&lib, &["audio", "denoise", "Talk", "t", "--amount", "50", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    let o = ove(&lib, &["audio", "denoise", "Talk", "v", "--amount", "150", "--json"]);
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn mcp_denoise_audio_sets_the_amount_and_export_video_takes_allow_unprocessed() {
    use std::io::{Read, Write};
    let d = tempfile::tempdir().unwrap();
    let lib = setup(d.path(), &d.path().join("talk.wav"), 10.0);
    let mut child = Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(&lib)
        .arg("mcp")
        .env_remove("OVE_LIBRARY")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let msgs = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "denoise_audio", "arguments": {"project": "Talk", "items": ["v"], "amount": 60}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "denoise_audio", "arguments": {"project": "Talk", "items": ["t"], "amount": 60}}}),
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "denoise_audio", "arguments": {"project": "Talk", "items": ["v"]}}}),
    ];
    for m in &msgs {
        writeln!(stdin, "{m}").unwrap();
    }
    drop(stdin);
    let mut out = String::new();
    child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    child.wait().unwrap();
    let replies: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let by_id = |id: i64| replies.iter().find(|r| r["id"] == id).unwrap_or_else(|| panic!("no reply {id}: {out}"));

    let tools = by_id(2)["result"]["tools"].as_array().unwrap();
    let tool = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("{name} is listed"));
    let schema = &tool("denoise_audio")["inputSchema"];
    assert_eq!(schema["required"], json!(["items"]), "{schema}");
    assert_eq!(schema["properties"]["amount"]["type"], "number");
    assert!(!tool("denoise_audio")["description"].as_str().unwrap().contains("NOT APPLIED"));
    assert_eq!(tool("export_video")["inputSchema"]["properties"]["allowUnprocessed"]["type"], "boolean");

    let call = &by_id(3)["result"];
    assert_eq!(call["isError"], false, "{call}");
    assert_eq!(call["structuredContent"]["applied"], true, "{call}");
    assert_eq!(call["structuredContent"]["items"], json!(["v"]));
    // A text item and a missing amount are refused as error results.
    assert_eq!(by_id(4)["result"]["isError"], true);
    assert_eq!(by_id(4)["result"]["structuredContent"]["error"]["code"], "item.noSound", "{}", by_id(4));
    assert_eq!(by_id(5)["result"]["isError"], true);
    let text = json_out(&ove(&lib, &["source", "print", "Talk", "--json"]))["text"].as_str().unwrap().to_string();
    assert!(text.contains("denoise={60}"), "{text}");
}

#[cfg(feature = "media")]
fn model_ready() -> bool {
    let installed =
        std::env::var_os("OVE_MODELS_DIR").map(PathBuf::from).is_some_and(|d| d.join("deepfilternet3").exists());
    if !installed || std::env::var_os("OVE_ONNXRUNTIME_LIB").is_none() {
        eprintln!("skipped: install deepfilternet3 in OVE_MODELS_DIR and set OVE_ONNXRUNTIME_LIB");
        return false;
    }
    true
}

#[cfg(feature = "media")]
fn left_partials(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("partial") || n.contains(".tmp"))
        .collect()
}

/// RMS level (dB) of a decoded mono file.
#[cfg(feature = "media")]
fn level_db(path: &Path, from: f64, to: f64) -> f64 {
    use ove_media::{AudioDecoder, AudioOutputSpec, SampleFormat, Samples};
    ove_media::init();
    let spec = AudioOutputSpec { sample_rate: 48_000, channels: 1, format: SampleFormat::F32 };
    let mut dec = AudioDecoder::open(path, spec).unwrap();
    let mut x = Vec::new();
    while let Some(c) = dec.next_chunk().unwrap() {
        if let Samples::F32(s) = c.samples {
            x.extend_from_slice(&s);
        }
    }
    let part = &x[(from * 48_000.0) as usize..((to * 48_000.0) as usize).min(x.len())];
    let ms = part.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / part.len().max(1) as f64;
    10.0 * (ms + 1e-20).log10()
}

#[cfg(feature = "media")]
#[test]
fn export_cleans_a_missing_copy_first() {
    if !model_ready() {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let media = d.path().join("talk.wav");
    // Noise alone in the first second, then a tone in the same noise.
    wav(&media, &noisy_tone(48_000));
    let lib = setup(d.path(), &media, 2.0);
    json_out(&ove(&lib, &["audio", "denoise", "Talk", "v", "--amount", "100", "--json"]));
    let clean = bundle(&lib).join("cache/audio/cid_dfn3.flac");
    assert!(!clean.exists());
    let plain = d.path().join("plain.wav");
    let out = d.path().join("clean.wav");
    // The same timeline without the amount, for comparison.
    json_out(&ove(&lib, &["audio", "denoise", "Talk", "v", "--off", "--json"]));
    let o = ove(&lib, &["export", "Talk", plain.to_str().unwrap(), "--audio-only", "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    json_out(&ove(&lib, &["undo", "Talk", "--json"]));
    let o = ove(&lib, &["export", "Talk", out.to_str().unwrap(), "--audio-only", "--json"]);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let v = json_out(&o);
    assert!(v.get("unprocessed").is_none(), "{v}");
    assert!(clean.is_file(), "the export made the cleaned copy first");
    let (noise_plain, noise_clean) = (level_db(&plain, 0.2, 0.8), level_db(&out, 0.2, 0.8));
    eprintln!("noise-only part: {noise_plain:.1} dB exported plain, {noise_clean:.1} dB exported with denoise 100");
    assert!(noise_plain - noise_clean >= 10.0, "{noise_plain} vs {noise_clean}");
}

#[cfg(feature = "media")]
#[test]
fn a_copy_that_cannot_be_made_fails_the_export_unless_unprocessed_sound_is_allowed() {
    let d = tempfile::tempdir().unwrap();
    let media = d.path().join("talk.wav");
    // A file that exists but holds no readable sound: its clean-up fails before any model is needed.
    std::fs::write(&media, b"not a wave file at all").unwrap();
    let lib = setup(d.path(), &media, 2.0);
    json_out(&ove(&lib, &["audio", "denoise", "Talk", "v", "--amount", "70", "--json"]));
    let out = d.path().join("talk-out.wav");
    let o = ove(&lib, &["export", "Talk", out.to_str().unwrap(), "--audio-only", "--json"]);
    assert_ne!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stdout));
    let v: Value = serde_json::from_slice(&o.stderr).unwrap();
    let e = &v["error"];
    assert_eq!(e["code"], "export.denoise", "{v}");
    let msg = e["message"].as_str().unwrap();
    assert!(msg.contains("item v") && msg.contains("talk.wav") && msg.contains("--allow-unprocessed"), "{msg}");
    assert!(!out.exists(), "no output file");
    assert!(left_partials(d.path()).is_empty(), "{:?}", left_partials(d.path()));

    let o = ove(&lib, &["export", "Talk", out.to_str().unwrap(), "--audio-only", "--allow-unprocessed", "--json"]);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let v = json_out(&o);
    assert_eq!(v["unprocessed"], json!(["v"]), "{v}");
    assert!(out.is_file());
}

#[cfg(feature = "media")]
#[test]
fn export_refuses_a_missing_copy_it_was_not_asked_to_make() {
    // ove-render's own rule, for callers that do not make copies first: refused, naming the item.
    let d = tempfile::tempdir().unwrap();
    let media = d.path().join("talk.wav");
    wav(&media, &noisy_tone(0));
    let lib = setup(d.path(), &media, 2.0);
    json_out(&ove(&lib, &["audio", "denoise", "Talk", "v", "--amount", "70", "--json"]));
    let b = bundle(&lib);
    let p = ove_store::Project::open(&b, ove_store::Mode::ReadOnly, Arc::new(ove_core::SystemClock)).unwrap();
    let doc = p.doc().clone();
    drop(p);
    let settings = ove_render::ExportSettings::for_container(ove_render::export::Container::Wav);
    let out = d.path().join("direct.wav");
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let e = ove_render::export(&doc, Some(&b), &out, &settings, &cancel, |_| {}).unwrap_err();
    assert!(e.to_string().contains("item v (“talk.wav”)"), "{e}");
    assert!(!out.exists());
    let allowed = ove_render::ExportSettings { allow_unprocessed: true, ..settings };
    let r = ove_render::export(&doc, Some(&b), &out, &allowed, &cancel, |_| {}).unwrap();
    assert_eq!(r.unprocessed, vec!["v".to_string()]);
}
