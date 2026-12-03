//! The benchmark exits 0 and writes JSON valid against `schema.json`; bad input exits 1 with a message.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::process::Command;

#[path = "../../../tests/media/fixtures.rs"]
mod fixtures;

use fixtures::{media, media_ready};

fn bench(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ove-bench")).args(args).output().unwrap()
}

fn schema() -> jsonschema::Validator {
    let s: serde_json::Value = serde_json::from_str(include_str!("../schema.json")).expect("schema.json parses");
    jsonschema::validator_for(&s).expect("schema compiles")
}

#[test]
fn report_matches_schema() {
    if !media_ready() {
        return;
    }
    let v = schema();
    for name in ["h264_longgop.mp4", "vfr_phone.mp4", "prores_hq.mov"] {
        let path = media(name);
        let out = bench(&[path.to_str().unwrap(), "--seconds", "1.5", "--seeks", "20"]);
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let errors: Vec<String> = v.iter_errors(&json).map(|e| e.to_string()).collect();
        assert!(errors.is_empty(), "{name}: {errors:?}\n{json:#}");
        assert_eq!(json["seekUs"]["count"], 20);
        assert_eq!(json["seekUs"]["exact"], true, "{name}");
        assert!(json["presentedFrames"].as_u64().unwrap() > 20, "{name}: {json:#}");
        assert_eq!(json["media"]["variableFrameRate"], name == "vfr_phone.mp4");
    }
}

/// add-desktop-shell-and-native-preview 3.3: the benchmark runs on every file of the matrix. Files with a picture
/// give a report valid against the schema; audio-only files and the file without a `moov` box are refused (exit 1).
#[test]
fn every_matrix_file_reports_or_is_refused() {
    if !media_ready() {
        return;
    }
    let v = schema();
    let dir = media("prores_proxy.mov").parent().unwrap().to_path_buf();
    // The generator's own marker files start with a dot.
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    let (mut reported, mut refused) = (0, 0);
    for name in &names {
        let out = bench(&[dir.join(name).to_str().unwrap(), "--seconds", "0.5", "--seeks", "5"]);
        if name.starts_with("audio_") || name == "truncated_nomoov.mp4" {
            assert_eq!(out.status.code(), Some(1), "{name} is refused: {}", String::from_utf8_lossy(&out.stderr));
            refused += 1;
            continue;
        }
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let errors: Vec<String> = v.iter_errors(&json).map(|e| e.to_string()).collect();
        assert!(errors.is_empty(), "{name}: {errors:?}\n{json:#}");
        assert_eq!(json["seekUs"]["exact"], true, "{name}");
        reported += 1;
    }
    eprintln!("{reported} reports valid against schema.json, {refused} files refused");
    assert!(reported >= 14 && refused >= 5, "{reported} reported, {refused} refused: {names:?}");
}

#[test]
fn writes_to_file() {
    if !media_ready() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("ove-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out_path = dir.join("r.json");
    let path = media("prores_proxy.mov");
    let out = bench(&[path.to_str().unwrap(), "--seconds", "0.5", "--seeks", "5", "--out", out_path.to_str().unwrap()]);
    assert!(out.status.success());
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&out_path).unwrap()).unwrap();
    assert!(schema().is_valid(&json));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn failures_exit_nonzero_with_message() {
    let out = bench(&["/no/such/file.mov"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("does not exist"));
    let out = bench(&["--bogus"]);
    assert_eq!(out.status.code(), Some(2));
    let out = bench(&[]);
    assert_eq!(out.status.code(), Some(2));
    if !media_ready() {
        return;
    }
    let out = bench(&[media("truncated_nomoov.mp4").to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
}
