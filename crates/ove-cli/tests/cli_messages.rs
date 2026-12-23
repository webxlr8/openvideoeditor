//! What a person or an agent reads from `ove` itself: `--help` describes the arguments, and an export run by a
//! program (stderr not a terminal) prints its result without a stream of carriage-return progress fragments.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use serde_json::json;

fn ove(lib: &Path, queue: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .args(args)
        .env_remove("OVE_LIBRARY")
        .env("OVE_EXPORT_QUEUE_DIR", queue)
        .output()
        .unwrap()
}

/// A library with project Title: one text item from 0 to 1 s.
fn title_project() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Title").unwrap();
    let ops: Vec<ove_core::Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "text", "name": "Text", "order": 0, "type": "video"}},
        {"op": "addItem", "item": {"id": "t", "trackId": "text", "type": "text", "startTime": 0, "endTime": 1, "textContent": "Hi", "fontSize": 120}}
    ]))
    .unwrap();
    p.apply(ops, ove_core::Source::Gui, None).unwrap();
    p.close().unwrap();
    (d, lib)
}

fn help(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_ove")).args(args).arg("--help").output().unwrap();
    assert!(out.status.success(), "ove {args:?} --help");
    String::from_utf8(out.stdout).unwrap()
}

/// The help line of `name` (an argument like `<PROJECT>` or an option like `--count <COUNT>`), with its text.
fn line_of<'a>(text: &'a str, name: &str) -> &'a str {
    text.lines().find(|l| l.trim_start().starts_with(name)).unwrap_or_else(|| panic!("no {name} in\n{text}"))
}

/// Every argument named here has a description after its name on its help line.
fn described(args: &[&str], names: &[&str]) {
    let text = help(args);
    for name in names {
        let line = line_of(&text, name);
        let rest = line.trim_start()[name.len()..].replace("[default: ", "").replace(']', "");
        assert!(
            rest.split_whitespace().filter(|w| !w.chars().all(|c| c.is_ascii_digit() || c == '.')).count() > 1,
            "ove {} --help: {name} has no description: {line:?}",
            args.join(" ")
        );
    }
}

#[test]
fn help_describes_the_arguments() {
    described(&["look"], &["<PROJECT>", "--count <COUNT>", "--width <WIDTH>", "--columns <COLUMNS>"]);
    described(&["undo"], &["<PROJECT>", "[REV]", "--session <SESSION>", "--turn <TURN>"]);
    described(&["screenshot"], &["<OUT>", "--width <WIDTH>"]);
    described(&["verify"], &["<PROJECT>"]);
    described(&["project", "duplicate"], &["<PROJECT>", "--name <NAME>"]);
    described(&["media", "grab"], &["<PROJECT>", "<MEDIA>", "--at <AT>", "--width <WIDTH>", "--out <OUT>"]);
    described(&["media", "scenes"], &["<MEDIA>", "--threshold <THRESHOLD>"]);
    described(&["generate", "voice"], &["<PROMPT>", "--speed <SPEED>", "--stability <STABILITY>", "--style <STYLE>"]);
    described(&["generate", "status"], &["<JOB>", "--wait", "--cancel"]);
    described(&["timeline", "import"], &["<FILE>", "--format <FORMAT>", "--fps <FPS>"]);
    described(&["tasks", "wait"], &["[PROJECT]", "--kind <KIND>"]);
}

/// An export run by a program: one result line on stdout, and no "\rexporting N%" fragments on stderr.
#[cfg(feature = "media")]
#[test]
fn an_export_captured_by_a_program_prints_no_progress_fragments() {
    let (d, lib) = title_project();
    let out = d.path().join("title.mp4");
    let queue = d.path().join("queue");
    let r = ove(&lib, &queue, &["export", "Title", out.to_str().unwrap(), "--height", "240", "--fps", "10"]);
    let (stdout, stderr) = (String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
    assert!(r.status.success(), "stdout: {stdout}\nstderr: {stderr}");
    assert!(stdout.starts_with("exported "), "{stdout}");
    assert!(!stderr.contains("exporting") && !stderr.contains('\r'), "progress fragments on stderr: {stderr:?}");
}

/// `ove markers update` without --unset changes the marker (it used to send an empty `unset` list, which the tool
/// refuses, so every plain update failed).
#[test]
fn a_marker_update_without_unset_changes_the_marker() {
    let (d, lib) = title_project();
    let queue = d.path().join("queue");
    let added = ove(&lib, &queue, &["--json", "markers", "add", "Title", "--at", "0.5", "--name", "first"]);
    assert!(added.status.success(), "{}", String::from_utf8_lossy(&added.stderr));
    let marker = |out: Output| -> serde_json::Value {
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        v["markers"][0].clone()
    };
    let id = marker(ove(&lib, &queue, &["--json", "markers", "list", "Title"]))["id"].as_str().unwrap().to_string();
    let r = ove(&lib, &queue, &["markers", "update", "Title", &id, "--name", "second", "--status", "review"]);
    assert!(r.status.success(), "stderr: {}", String::from_utf8_lossy(&r.stderr));
    let m = marker(ove(&lib, &queue, &["--json", "markers", "list", "Title"]));
    assert_eq!((m["name"].as_str(), m["status"].as_str()), (Some("second"), Some("review")), "{m}");
}
