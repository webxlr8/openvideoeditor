//! Imports from the command line and MCP never prompt about the aspect ratio: the first picture clip of another shape
//! leaves the project as it is and the result names the mismatch (add-workspace-modes-and-background-access task 4.2).
//! Needs `--features media` and the ffmpeg CLI for fixtures (`OVE_FIXTURE_FFMPEG` or `ffmpeg` on PATH; skipped
//! with a message otherwise).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]
#![cfg(feature = "media")]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use serde_json::{Value, json};

fn ffmpeg() -> Option<String> {
    let bin = std::env::var("OVE_FIXTURE_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    Command::new(&bin).arg("-version").output().ok().filter(|o| o.status.success()).map(|_| bin)
}

fn clip(dir: &Path, name: &str, size: &str) -> PathBuf {
    let out = dir.join(name);
    let src = format!("testsrc=s={size}:r=25:d=1");
    let st = Command::new(ffmpeg().unwrap())
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", &src, "-pix_fmt", "yuv420p", "-c:v", "libx264"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(st.success(), "ffmpeg failed for {name}");
    out
}

fn ove(lib: &Path, args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .arg("--json")
        .args(args)
        .env_remove("OVE_LIBRARY")
        .output()
        .unwrap();
    assert!(out.status.success(), "ove {args:?}\nstderr: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

fn aspect_of(lib: &Path, project: &str) -> String {
    let p = ove_store::Library::open(lib, Arc::new(ove_core::SystemClock)).unwrap().find(project).unwrap();
    let p = ove_store::project::Project::open(&p, ove_store::project::Mode::ReadOnly, Arc::new(ove_core::SystemClock))
        .unwrap();
    p.doc().project.aspect_ratio.clone()
}

#[test]
fn a_vertical_clip_in_a_wide_project_is_named_not_prompted() {
    if ffmpeg().is_none() {
        eprintln!("skipped: no ffmpeg CLI to make fixtures (set OVE_FIXTURE_FFMPEG)");
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let tall = clip(d.path(), "tall.mp4", "180x320");
    let wide = clip(d.path(), "wide.mp4", "320x180");

    // Command line: the import succeeds, the project stays 16:9 and the result names the mismatch.
    ove(&lib, &["project", "create", "Wide"]);
    let r = ove(&lib, &["media", "add", "Wide", tall.to_str().unwrap()]);
    assert_eq!(r["clips"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["aspectMismatch"]["project"], "16:9", "{r}");
    assert_eq!(r["aspectMismatch"]["clip"], "9:16", "{r}");
    assert_eq!(r["aspectMismatch"]["file"], "tall.mp4");
    assert_eq!(aspect_of(&lib, "Wide"), "16:9");
    // A second picture clip: the timeline already had one, nothing to say.
    let r = ove(&lib, &["media", "add", "Wide", wide.to_str().unwrap()]);
    assert!(r.get("aspectMismatch").is_none(), "{r}");
    // Same shape: nothing to say.
    ove(&lib, &["project", "create", "Same"]);
    let r = ove(&lib, &["media", "add", "Same", wide.to_str().unwrap()]);
    assert!(r.get("aspectMismatch").is_none(), "{r}");

    // MCP: the same contract, in the tool result.
    ove(&lib, &["project", "create", "Agent"]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(&lib)
        .arg("mcp")
        .env_remove("OVE_LIBRARY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut id = 0;
    let mut request = |method: &str, params: Value| -> Value {
        id += 1;
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}),
    );
    let r = request(
        "tools/call",
        json!({"name": "add_media", "arguments": {"project": "Agent", "paths": [tall.to_str().unwrap()]}}),
    );
    let s = &r["result"]["structuredContent"];
    assert_eq!(s["aspectMismatch"]["clip"], "9:16", "{r}");
    assert_eq!(s["aspectMismatch"]["project"], "16:9", "{r}");
    let text = r["result"]["content"][0]["text"].as_str().unwrap_or_default();
    assert!(text.contains("stays 16:9"), "{text}");
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(aspect_of(&lib, "Agent"), "16:9");
}

#[test]
fn clip_shapes_are_named_by_the_nearest_project_aspect() {
    use ove_tools::tools::media::clip_aspect;
    assert_eq!(clip_aspect(1920, 1080).as_deref(), Some("16:9"));
    assert_eq!(clip_aspect(1080, 1920).as_deref(), Some("9:16"));
    assert_eq!(clip_aspect(1080, 1350).as_deref(), Some("4:5"));
    assert_eq!(clip_aspect(1440, 1080).as_deref(), Some("4:3"));
    assert_eq!(clip_aspect(2048, 858).as_deref(), Some("1024:429"));
    assert_eq!(clip_aspect(0, 10), None);
}
