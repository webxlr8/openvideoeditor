//! Speaker detection with the real model (add-speakers-and-caption-tools tasks 1.2 and 1.3): the diarization error
//! rate on the 2-speaker 10-minute fixture is at most 15%, the same voice in three files is one speaker, and two
//! analysis orders give the same speakers. Prints the measured numbers for design.md Results.
//!
//! Needs `--features media`, the fixtures from `tools/speaker-fixture/make-fixture.ps1` (`OVE_SPEAKER_FIXTURES`), a
//! folder holding `campplus_voxceleb.onnx` and `silero_vad.onnx` (`OVE_SPEAKER_MODELS`, installed offline into a
//! temporary store) and ONNX Runtime (`OVE_ONNXRUNTIME_LIB`). Nothing is downloaded.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]
#![cfg(feature = "media")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::time::Instant;

use ove_analyze::speakers::{self as sp, der};
use serde_json::{Value, json};

struct Env {
    fixtures: PathBuf,
    models: PathBuf,
}

fn env(dir: &Path) -> Env {
    let fixtures = PathBuf::from(std::env::var_os("OVE_SPEAKER_FIXTURES").expect("set OVE_SPEAKER_FIXTURES"));
    let files = PathBuf::from(std::env::var_os("OVE_SPEAKER_MODELS").expect("set OVE_SPEAKER_MODELS"));
    assert!(std::env::var_os("OVE_ONNXRUNTIME_LIB").is_some(), "set OVE_ONNXRUNTIME_LIB");
    let models = dir.join("models");
    for id in ["silero-vad", "campplus-voxceleb"] {
        let o = Command::new(env!("CARGO_BIN_EXE_ove"))
            .args(["models", "install", id, "--from"])
            .arg(&files)
            .env("OVE_MODELS_DIR", &models)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    Env { fixtures, models }
}

fn ove(lib: &Path, models: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .args(args)
        .env_remove("OVE_LIBRARY")
        .env("OVE_MODELS_DIR", models)
        .output()
        .unwrap()
}

fn ok(o: &Output) -> Value {
    assert!(o.status.success(), "{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

/// A project with one audio media per fixture name (media id = name, content id = `cid_<name>`).
fn project(dir: &Path, fixtures: &Path, names: &[&str]) -> (PathBuf, PathBuf) {
    let lib = dir.join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Talk").unwrap();
    let mut ops = Vec::new();
    for n in names {
        let path = fixtures.join(format!("{n}.wav"));
        ops.push(json!({"op": "addMedia",
            "media": {"id": n, "data": {"type": "audio", "fileName": format!("{n}.wav"), "duration": 600}},
            "entry": {"mediaId": n, "nativePath": path.display().to_string(), "ownedByBundle": false, "contentId": format!("cid_{}", n.replace('-', "_"))}}));
    }
    let ops: Vec<ove_core::Op> = serde_json::from_value(Value::Array(ops)).unwrap();
    p.apply(ops, ove_core::Source::Gui, None).unwrap();
    let bundle = p.bundle().to_path_buf();
    p.close().unwrap();
    (lib, bundle)
}

fn reference(fixtures: &Path, name: &str) -> Vec<der::Turn> {
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(fixtures.join(format!("{name}.json"))).unwrap()).unwrap();
    v["turns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            let s = |k: &str| (t[k].as_f64().unwrap() * 1e6) as i64;
            (s("start"), s("end"), t["speaker"].as_str().unwrap().to_string())
        })
        .collect()
}

fn doc_maps(bundle: &Path) -> BTreeMap<String, BTreeMap<String, String>> {
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(bundle.join("project.json")).unwrap()).unwrap();
    doc["project"]["media"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let map = m["speakerMap"]
                .as_object()
                .map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect())
                .unwrap_or_default();
            (m["id"].as_str().unwrap().to_string(), map)
        })
        .collect()
}

fn found(bundle: &Path, name: &str) -> Vec<der::Turn> {
    let a = sp::load_any(bundle, &format!("cid_{}", name.replace('-', "_"))).unwrap();
    sp::timeline(&a, &doc_maps(bundle)[name])
}

/// The found speaker that covers most of reference speaker `who`.
fn speaker_for(reference: &[der::Turn], found: &[der::Turn], who: &str) -> String {
    let mut overlap: BTreeMap<String, i64> = BTreeMap::new();
    for (a, b, _) in reference.iter().filter(|t| t.2 == who) {
        for (c, d, f) in found {
            let o = b.min(d) - a.max(c);
            if o > 0 {
                *overlap.entry(f.clone()).or_default() += o;
            }
        }
    }
    overlap.into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or_default()
}

#[test]
#[ignore = "needs the speaker fixtures (OVE_SPEAKER_FIXTURES), the model files (OVE_SPEAKER_MODELS) and ONNX Runtime (OVE_ONNXRUNTIME_LIB)"]
fn der_on_the_two_speaker_fixture_is_at_most_15_percent() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    let (lib, bundle) = project(d.path(), &e.fixtures, &["two-speakers"]);
    let t0 = Instant::now();
    let r = ok(&ove(&lib, &e.models, &["speakers", "identify", "Talk", "--json"]));
    let took = t0.elapsed().as_secs_f64();
    assert_eq!(r["status"], "ready", "{r}");
    let truth = reference(&e.fixtures, "two-speakers");
    let audio_s = truth.last().unwrap().1 as f64 / 1e6;
    let hyp = found(&bundle, "two-speakers");
    let speakers: std::collections::BTreeSet<&String> = hyp.iter().map(|t| &t.2).collect();
    let score = der::score(&truth, &hyp, 250_000);
    let raw = der::score(&truth, &hyp, 0);
    println!(
        "two-speakers: {:.1} s of audio, {} speakers found, DER {:.2}% (collar 0.25 s; missed {:.1} s, false alarm {:.1} s, confusion {:.1} s), DER without collar {:.2}%",
        audio_s,
        speakers.len(),
        score.rate() * 100.0,
        score.missed_s,
        score.false_alarm_s,
        score.confusion_s,
        raw.rate() * 100.0
    );
    println!(
        "identify (voice activity + embeddings + clustering, first run, model worker start included): {took:.1} s = {:.2}% of real time",
        took / audio_s * 100.0
    );
    assert_eq!(speakers.len(), 2, "{speakers:?}");
    assert!(score.rate() <= 0.15, "DER {:.3}", score.rate());
    // A cached run takes no model work.
    let t0 = Instant::now();
    ok(&ove(&lib, &e.models, &["speakers", "identify", "Talk", "--redo", "--json"]));
    println!("identify again from the cache: {:.2} s", t0.elapsed().as_secs_f64());
    if e.fixtures.join("real-voices.wav").is_file() {
        let d2 = tempfile::tempdir().unwrap();
        let (lib, bundle) = project(d2.path(), &e.fixtures, &["real-voices"]);
        ok(&ove(&lib, &e.models, &["speakers", "identify", "Talk", "--json"]));
        let truth = reference(&e.fixtures, "real-voices");
        let hyp = found(&bundle, "real-voices");
        let speakers: std::collections::BTreeSet<&String> = hyp.iter().map(|t| &t.2).collect();
        println!(
            "real-voices: {} speakers found, DER {:.2}% (collar 0.25 s)",
            speakers.len(),
            der::score(&truth, &hyp, 250_000).rate() * 100.0
        );
    }
}

#[test]
#[ignore = "needs the speaker fixtures (OVE_SPEAKER_FIXTURES), the model files (OVE_SPEAKER_MODELS) and ONNX Runtime (OVE_ONNXRUNTIME_LIB)"]
fn one_voice_in_three_files_is_one_speaker_in_any_analysis_order() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    let names = ["file-a", "file-b", "file-c"];
    let mut runs = Vec::new();
    for (k, order) in [["file-a", "file-b", "file-c"], ["file-c", "file-b", "file-a"]].iter().enumerate() {
        let dir = d.path().join(format!("run{k}"));
        std::fs::create_dir_all(&dir).unwrap();
        let (lib, bundle) = project(&dir, &e.fixtures, &names);
        // Analyse one file at a time in this order (each run fills the cache), then identify all at once.
        for m in order {
            ok(&ove(&lib, &e.models, &["speakers", "identify", "Talk", m, "--json"]));
            ok(&ove(&lib, &e.models, &["undo", bundle.to_str().unwrap(), "--json"]));
        }
        ok(&ove(&lib, &e.models, &["speakers", "identify", "Talk", "--json"]));
        let a: Vec<String> =
            names.iter().map(|n| speaker_for(&reference(&e.fixtures, n), &found(&bundle, n), "A")).collect();
        let list = ok(&ove(&lib, &e.models, &["speakers", "list", "Talk", "--json"]));
        println!(
            "run {k} (analysed {order:?}): voice A is {a:?}; {} speakers",
            list["speakers"].as_array().unwrap().len()
        );
        assert!(a.iter().all(|s| !s.is_empty() && *s == a[0]), "voice A: {a:?}");
        assert_eq!(list["speakers"].as_array().unwrap().len(), 3, "{list}");
        runs.push(doc_maps(&bundle));
    }
    assert_eq!(runs[0], runs[1], "two analysis orders give the same speakers");
}
