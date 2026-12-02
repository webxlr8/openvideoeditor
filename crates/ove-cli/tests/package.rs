//! `ove project package` and MCP `package_project` (improve-interchange-and-packaging tasks 4.1–4.4): packages run in
//! the export queue, return their report, refuse an existing destination and strict packages with offline media,
//! and trim to used through the export pipeline. Builds without `media` refuse with `export.unavailable`. The trim
//! test needs the ffmpeg CLI for its fixture (`OVE_FIXTURE_FFMPEG` or `ffmpeg`; skipped otherwise).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::Arc;

use serde_json::{Value, json};

struct Env {
    dir: tempfile::TempDir,
    lib: PathBuf,
}

impl Env {
    /// Project Doc with two external files (one used twice through two paths) and one offline file.
    fn new() -> Env {
        let dir = tempfile::tempdir().unwrap();
        for (rel, len) in [("shoot/a.mov", 40_000usize), ("sound/b.wav", 20_000)] {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, vec![7u8; len]).unwrap();
        }
        std::fs::create_dir_all(dir.path().join("copy")).unwrap();
        std::fs::copy(dir.path().join("shoot/a.mov"), dir.path().join("copy/a2.mov")).unwrap();
        let lib = dir.path().join("lib");
        let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
        let mut p = library.create("Doc").unwrap();
        let path = |rel: &str| dir.path().join(rel).display().to_string();
        let ops: Vec<ove_core::Op> = serde_json::from_value(json!([
            {"op": "addTrack", "track": {"id": "v", "name": "Main", "order": 0, "type": "video"}},
            {"op": "addMedia", "media": {"id": "m1", "data": {"type": "video", "fileName": "a.mov", "duration": 10}},
             "entry": {"mediaId": "m1", "nativePath": path("shoot/a.mov"), "ownedByBundle": false}},
            {"op": "addMedia", "media": {"id": "m2", "data": {"type": "audio", "fileName": "b.wav", "duration": 10}},
             "entry": {"mediaId": "m2", "nativePath": path("sound/b.wav"), "ownedByBundle": false}},
            {"op": "addMedia", "media": {"id": "m3", "data": {"type": "video", "fileName": "a2.mov", "duration": 10}},
             "entry": {"mediaId": "m3", "nativePath": path("copy/a2.mov"), "ownedByBundle": false}},
            {"op": "addMedia", "media": {"id": "m4", "data": {"type": "video", "fileName": "gone.mov", "duration": 10}},
             "entry": {"mediaId": "m4", "nativePath": path("nowhere/gone.mov"), "ownedByBundle": false}},
            {"op": "addItem", "item": {"id": "i", "trackId": "v", "type": "text", "startTime": 0, "endTime": 2, "textContent": "Hi"}}
        ]))
        .unwrap();
        p.apply(ops, ove_core::Source::Gui, None).unwrap();
        p.close().unwrap();
        Env { dir, lib }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    fn ove(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ove"))
            .current_dir(self.dir.path())
            .arg("--library")
            .arg(&self.lib)
            .arg("--json")
            .args(args)
            .env_remove("OVE_LIBRARY")
            .env("OVE_EXPORT_QUEUE_DIR", self.dir.path().join("queue"))
            .output()
            .unwrap()
    }
}

#[cfg(feature = "media")]
fn last_json(o: &Output) -> Value {
    let text = String::from_utf8_lossy(&o.stdout);
    serde_json::from_str(text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("")).unwrap_or_else(|_| {
        panic!("stdout {}\nstderr {}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
    })
}

fn error_code(o: &Output) -> String {
    let e: Value =
        serde_json::from_slice(&o.stderr).unwrap_or_else(|_| panic!("stderr: {}", String::from_utf8_lossy(&o.stderr)));
    e["error"]["code"].as_str().unwrap_or_default().to_string()
}

#[cfg(not(feature = "media"))]
#[test]
fn without_media_packaging_is_unavailable() {
    let env = Env::new();
    // `--detach`: in a workspace build where another crate turns on `ove-tools/media`, the tool queues the job (this
    // `ove` has no worker for it), so the call must not wait. A build without media refuses.
    let out = env.ove(&["project", "package", "Doc", "pack", "--detach"]);
    if out.status.success() {
        eprintln!("ove-tools was built with media by feature unification: the job was queued");
        let id = String::from_utf8_lossy(&out.stdout)
            .lines()
            .rev()
            .find_map(|l| serde_json::from_str::<Value>(l).ok())
            .unwrap()["jobId"]
            .as_str()
            .unwrap()
            .to_string();
        let _ = env.ove(&["export", "cancel", &id]);
        return;
    }
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(error_code(&out), "export.unavailable");
    assert!(!env.path("pack").exists());
}

#[cfg(feature = "media")]
#[test]
fn package_runs_in_the_queue_and_returns_its_report() {
    let env = Env::new();
    let out = env.ove(&["project", "package", "Doc", "pack"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let r = last_json(&out);
    assert_eq!(r["filesCollected"], 2, "{r}");
    assert_eq!(r["deduplicated"][0]["mediaId"], "m3", "{r}");
    assert_eq!(r["missing"][0]["mediaId"], "m4", "{r}");
    assert!(r["jobId"].as_str().is_some(), "{r}");
    assert!(env.path("pack/package-report.json").is_file());
    assert!(env.path("pack/media/a.mov").is_file() && env.path("pack/media/b.wav").is_file());
    assert!(!env.path("pack.partial").exists());

    // The destination exists now: refused before a job exists, the folder unchanged.
    let before = std::fs::read_dir(env.path("pack")).unwrap().count();
    let out = env.ove(&["project", "package", "Doc", "pack"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(error_code(&out), "package.destinationExists");
    assert_eq!(std::fs::read_dir(env.path("pack")).unwrap().count(), before);

    // Strict with an offline file: refused, nothing made.
    let out = env.ove(&["project", "package", "Doc", "strict", "--strict"]);
    assert_eq!(error_code(&out), "package.missingMedia");
    assert!(String::from_utf8_lossy(&out.stderr).contains("gone.mov"));
    assert!(!env.path("strict").exists() && !env.path("strict.partial").exists());

    // Detached: a job id, then job_status waits for the report; the zip option writes one file.
    let out = env.ove(&["project", "package", "Doc", "zipped", "--zip", "--detach"]);
    let job = last_json(&out);
    assert_eq!(job["kind"], "package", "{job}");
    let id = job["jobId"].as_str().unwrap().to_string();
    let done = last_json(&env.ove(&["export", "status", &id, "--wait"]));
    assert_eq!(done["status"], "done", "{done}");
    assert_eq!(done["result"]["filesCollected"], 2, "{done}");
    assert!(env.path("zipped.zip").is_file() && !env.path("zipped").exists());
}

#[cfg(feature = "media")]
fn ffmpeg() -> Option<String> {
    let bin = std::env::var("OVE_FIXTURE_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    Command::new(&bin).arg("-version").output().ok().filter(|o| o.status.success()).map(|_| bin)
}

#[cfg(feature = "media")]
#[test]
fn trim_to_used_keeps_the_used_range_plus_handles() {
    let Some(ff) = ffmpeg() else {
        eprintln!("skipped: no ffmpeg CLI to make fixtures (set OVE_FIXTURE_FFMPEG)");
        return;
    };
    let env = Env::new();
    // A 60 s clip with sound; the project uses 6 s of it starting at 30 s.
    let src = env.path("long/clip.mp4");
    std::fs::create_dir_all(src.parent().unwrap()).unwrap();
    let st = Command::new(&ff)
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=320x180:r=25:d=60", "-f", "lavfi", "-i"])
        .args(["sine=frequency=440:sample_rate=48000:duration=60", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a"])
        .args(["aac", "-shortest"])
        .arg(&src)
        .status()
        .unwrap();
    assert!(st.success());
    let add = env.ove(&["media", "add", "Doc", src.to_str().unwrap(), "--no-timeline"]);
    assert!(add.status.success(), "{}", String::from_utf8_lossy(&add.stderr));
    // The library holds one project.
    let bundle = std::fs::read_dir(&env.lib)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "ove"))
        .unwrap();
    let mut p = ove_store::Project::open(&bundle, ove_store::Mode::Write, Arc::new(ove_core::SystemClock)).unwrap();
    let mid = p.doc().registry.values().find(|e| e.native_path.ends_with("clip.mp4")).unwrap().media_id.clone();
    let ops: Vec<ove_core::Op> = serde_json::from_value(json!([
        {"op": "addItem", "item": {"id": "c", "trackId": "v", "type": "video", "startTime": 2, "endTime": 8, "name": "Clip",
            "mediaItemId": mid, "trimStart": 30}}
    ]))
    .unwrap();
    p.apply(ops, ove_core::Source::Gui, None).unwrap();
    p.close().unwrap();

    let out = env.ove(&["project", "package", "Doc", "trimmed", "--trim-to-used", "--handles", "2"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let r = last_json(&out);
    let t = r["trimmed"].as_array().unwrap().iter().find(|t| t["mediaId"] == mid.as_str()).unwrap().clone();
    // 6 s used plus 2 s each side.
    let packaged = env.path("trimmed").join(t["to"].as_str().unwrap());
    let info = ove_media::probe(&packaged).unwrap();
    let secs = info.duration_us.unwrap() as f64 / 1e6;
    assert!((9.9..=10.1).contains(&secs), "{secs} s: {t}");
    assert_eq!(info.video.as_ref().unwrap().codec, "prores", "{info:?}");
    // The item now starts 2 s into the packaged file, which starts 28 s into the source: the same source frame.
    let pk = ove_store::Project::open(&env.path("trimmed"), ove_store::Mode::ReadOnly, Arc::new(ove_core::SystemClock))
        .unwrap();
    let item = pk.doc().item("c").unwrap();
    assert_eq!(item.time_field("trimStart"), 2_000_000);
    assert_eq!(t["start"].as_f64(), Some(28.0), "{t}");
}
