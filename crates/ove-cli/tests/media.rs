//! Media commands on synthetic files (needs `--features media` and the ffmpeg CLI for fixtures:
//! `OVE_FIXTURE_FFMPEG` or `ffmpeg` on PATH; skipped with a message otherwise).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]
#![cfg(feature = "media")]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use serde_json::{Value, json};

fn ffmpeg() -> Option<String> {
    let bin = std::env::var("OVE_FIXTURE_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    Command::new(&bin).arg("-version").output().ok().filter(|o| o.status.success()).map(|_| bin)
}

fn make(dir: &Path, name: &str, args: &[&str]) -> PathBuf {
    let out = dir.join(name);
    let st = Command::new(ffmpeg().unwrap()).args(["-loglevel", "error", "-y"]).args(args).arg(&out).status().unwrap();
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

#[test]
fn add_inspect_look_and_remove() {
    if ffmpeg().is_none() {
        eprintln!("skipped: no ffmpeg CLI to make fixtures (set OVE_FIXTURE_FFMPEG)");
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    // 1 s test pattern then 1 s blue (a hard cut at 1 s), with a tone that stops at 1 s.
    let clip = make(
        d.path(),
        "clip.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=320x180:r=25:d=1",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=320x180:r=25:d=1",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=1",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=mono",
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1:a=0[v];[2:a][3:a]concat=n=2:v=0:a=1,atrim=0:2[a]",
            "-map",
            "[v]",
            "-map",
            "[a]",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-c:a",
            "aac",
            "-t",
            "2",
        ],
    );
    let music = make(
        d.path(),
        "music.wav",
        &["-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=3", "-af", "volume=-20dB"],
    );

    ove(&lib, &["project", "create", "Promo"]);
    let added = ove(&lib, &["media", "add", "Promo", clip.to_str().unwrap(), music.to_str().unwrap()]);
    assert_eq!(added["mediaAdded"], 2, "{added}");
    assert_eq!(added["clips"].as_array().unwrap().len(), 2);
    // Adding the same file again reuses the media.
    let again = ove(&lib, &["media", "add", "Promo", clip.to_str().unwrap(), "--at", "10"]);
    assert_eq!(again["mediaAdded"], 0);

    let thumbs = std::fs::read_dir(lib.join("Promo.ove/cache/thumbs")).unwrap().count();
    assert_eq!(thumbs, 1, "a thumbnail for the video (none for audio)");
    let listed = ove(&lib, &["media", "list", "Promo"]);
    let rows = listed["media"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let video = rows.iter().find(|r| r["kind"] == "video").unwrap();
    assert_eq!(video["uses"], 2);
    assert_eq!(video["status"], "online");
    assert!((video["durationSeconds"].as_f64().unwrap() - 2.0).abs() < 0.1);
    let shown = ove(&lib, &["project", "show", "Promo"]);
    let main = shown["tracks"].as_array().unwrap().iter().find(|t| t["id"] == "t_main").unwrap().clone();
    assert_eq!(main["items"], 2);

    let probe = ove(&lib, &["media", "probe", "Promo", "clip.mp4"]);
    assert_eq!(probe["video"]["width"], 320);

    let png = d.path().join("f.png");
    let g = ove(&lib, &["media", "grab", "Promo", "clip.mp4", "--at", "1.5", "--out", png.to_str().unwrap()]);
    assert_eq!((g["width"].as_u64(), g["height"].as_u64()), (Some(320), Some(180)));
    assert!(g["stats"]["meanRgb"][2].as_f64().unwrap() > 0.6, "blue frame: {g}");
    assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));

    let sc = ove(&lib, &["media", "scenes", "Promo", "clip.mp4"]);
    let cuts = sc["cuts"].as_array().unwrap();
    assert_eq!(cuts.len(), 1, "{sc}");
    assert!((cuts[0]["time"].as_f64().unwrap() - 1.0).abs() <= 0.05);

    let strip = ove(
        &lib,
        &["media", "filmstrip", "Promo", "clip.mp4", "--count", "4", "--out", d.path().join("s.png").to_str().unwrap()],
    );
    assert_eq!(strip["times"].as_array().unwrap().len(), 4);

    let sil = ove(&lib, &["audio", "silence", "Promo", "clip.mp4"]);
    let r = &sil["ranges"][0];
    assert!((r["start"].as_f64().unwrap() - 1.0).abs() < 0.1 && r["end"].as_f64().unwrap() > 1.8, "{sil}");
    let loud = ove(&lib, &["audio", "loudness", "Promo", "music.wav"]);
    // lavfi's sine has amplitude 1/8 (−18.06 dBFS); −20 dB more peaks at −38.06 dBFS, and a mono sine reads
    // 3.01 dB below its peak (BS.1770): −41.07 LUFS.
    assert!((loud["samplePeakDbfs"].as_f64().unwrap() + 38.06).abs() < 0.1, "{loud}");
    assert!((loud["integratedLufs"].as_f64().unwrap() + 41.07).abs() < 0.3, "{loud}");

    let look = ove(
        &lib,
        &[
            "look",
            "Promo",
            "--at",
            "0.5,1.5",
            "--width",
            "320",
            "--stats",
            "--sheet",
            d.path().join("sheet.png").to_str().unwrap(),
        ],
    );
    let frames = look["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 2);
    assert!(frames[1]["stats"]["meanRgb"][2].as_f64().unwrap() > 0.6, "timeline frame at 1.5 s is blue: {look}");
    assert!(d.path().join("sheet.png").is_file());

    let removed = ove(&lib, &["media", "remove", "Promo", "music.wav"]);
    assert_eq!(removed["removedClips"], 1);
    assert_eq!(ove(&lib, &["media", "list", "Promo", "--all"])["count"], 1);

    // Relink: move the file, find it again by folder.
    let moved = d.path().join("moved");
    std::fs::create_dir_all(&moved).unwrap();
    std::fs::rename(&clip, moved.join("clip.mp4")).unwrap();
    assert_eq!(ove(&lib, &["media", "list", "Promo"])["media"][0]["status"], "offline");
    let rl = ove(&lib, &["media", "relink", "Promo", "--folder", moved.to_str().unwrap()]);
    assert_eq!(rl["relinked"].as_array().unwrap().len(), 1);
    assert_eq!(ove(&lib, &["media", "list", "Promo"])["media"][0]["status"], "online");

    // MCP returns frames as images.
    let mut child = Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(&lib)
        .arg("mcp")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::{BufRead, Write};
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "look", "arguments": {"project": "Promo", "at": "1.5", "width": 160}}})).unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let _ = child.kill();
    let _ = child.wait();
    let v: Value = serde_json::from_str(&line).unwrap();
    let content = v["result"]["content"].as_array().unwrap();
    assert_eq!(v["result"]["isError"], false, "{v}");
    assert!(content.iter().any(|c| c["type"] == "image" && c["mimeType"] == "image/png"), "{line}");

    // A pinned session (what the app's chat gives an installed agent) caps pictures at 1280 pixels on the long side
    // (add-local-agents-and-onboarding 3.3a); an unpinned one returns the width asked for.
    for (pinned, want) in [(false, 1920), (true, 1280)] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_ove"));
        cmd.arg("--library").arg(&lib).arg("mcp");
        if pinned {
            cmd.args(["--project", "Promo"]);
        }
        let mut child = cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "look", "arguments": {"project": "Promo", "at": "1.5", "width": 1920}}})).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let _ = child.kill();
        let _ = child.wait();
        let v: Value = serde_json::from_str(&line).unwrap();
        let widths: Vec<u32> = v["result"]["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["type"] == "image")
            .map(|c| png_size(&unbase64(c["data"].as_str().unwrap())).0)
            .collect();
        assert!(!widths.is_empty() && widths.iter().all(|&w| w == want), "pinned {pinned}: {widths:?}");
    }
}

/// Standard base64 (padded) to bytes.
fn unbase64(s: &str) -> Vec<u8> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let val = |c: u8| T.iter().position(|&t| t == c).unwrap() as u32;
    let mut out = Vec::new();
    for chunk in s.as_bytes().chunks(4) {
        let n = chunk.iter().take_while(|&&c| c != b'=').fold(0u32, |n, &c| n << 6 | val(c));
        let k = chunk.iter().filter(|&&c| c != b'=').count();
        let n = n << (6 * (4 - k));
        out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8][..k - 1]);
    }
    out
}

/// Width and height from a PNG's header.
fn png_size(png: &[u8]) -> (u32, u32) {
    let be = |i: usize| u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]);
    (be(16), be(20))
}

/// Task 1.2: `media probe --json` prints the source timecode (golden), and `media add` keeps it on the media entry.
#[test]
fn probe_prints_source_timecode() {
    if ffmpeg().is_none() {
        eprintln!("skipped: no ffmpeg CLI to make fixtures (set OVE_FIXTURE_FFMPEG)");
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let cam = make(
        d.path(),
        "cam.mov",
        &["-f", "lavfi", "-i", "testsrc=s=160x90:r=30000/1001:d=1", "-c:v", "mpeg4", "-timecode", "10:00:00;00"],
    );
    let phone = make(d.path(), "phone.mp4", &["-f", "lavfi", "-i", "testsrc=s=160x90:r=30:d=1", "-c:v", "mpeg4"]);
    ove(&lib, &["project", "create", "Tc"]);
    let probe = ove(&lib, &["media", "probe", "Tc", cam.to_str().unwrap()]);
    assert_eq!(
        probe["sourceTimecode"],
        json!({"frames": 1_078_920, "rateNum": 30000, "rateDen": 1001, "dropFrame": true, "source": "container"}),
        "{probe}"
    );
    let none = ove(&lib, &["media", "probe", "Tc", phone.to_str().unwrap()]);
    assert!(none.get("sourceTimecode").is_none(), "{none}");

    ove(&lib, &["media", "add", "Tc", cam.to_str().unwrap()]);
    let doc: Value = serde_json::from_slice(&std::fs::read(lib.join("Tc.ove/project.json")).unwrap()).unwrap();
    let media = doc["project"]["media"]
        .as_array()
        .cloned()
        .or_else(|| doc["project"]["media"].as_object().map(|m| m.values().cloned().collect()));
    let entry = media.unwrap().into_iter().next().unwrap();
    assert_eq!(entry["data"]["sourceTimecode"]["frames"], 1_078_920, "{entry}");
}
