//! Preprocessing for generation (extend-ai-generation-actions task 2.3): a clip's trimmed range and a timeline span
//! are rendered by the shared renderer, uploaded to a stand-in for fal storage, and the uploaded files are probed.
//! Needs the ffmpeg CLI to make the footage (`OVE_FIXTURE_FFMPEG` or `ffmpeg` on PATH); skipped with a message
//! otherwise. `cargo test -p ove-tools --features media --test ai_prep`.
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
use std::sync::{Arc, Mutex};

use ove_core::ops::Op;
use ove_core::revision::Source;
use ove_generate::prep::{PrepSource, PrepSpec};
use ove_generate::refs::{Ref, Role};
use ove_generate::{Kind, Request};
use serde_json::json;

/// A stand-in for fal storage that keeps each uploaded body as it arrived (bytes, in order).
fn storage() -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let puts: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let (b2, p2) = (base.clone(), puts.clone());
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (base, puts) = (b2.clone(), p2.clone());
            std::thread::spawn(move || {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':')
                        && k.eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let reply = if line.starts_with("PUT") {
                    puts.lock().unwrap().push(body);
                    String::new()
                } else {
                    let n = puts.lock().unwrap().len();
                    json!({"upload_url": format!("{base}/put/{n}"), "file_url": format!("https://v3.fal.media/files/{n}")})
                        .to_string()
                };
                let mut w = c;
                let _ = write!(
                    w,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            });
        }
    });
    (base, puts)
}

fn ffmpeg(args: &[&str]) -> bool {
    let bin = std::env::var("OVE_FIXTURE_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    std::process::Command::new(bin)
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
}

fn probe(bytes: &[u8], dir: &Path, name: &str) -> (PathBuf, ove_media::MediaInfo) {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    let info = ove_media::probe(&p).unwrap();
    (p, info)
}

#[test]
fn a_trimmed_range_and_a_timeline_span_are_what_is_uploaded() {
    let d = tempfile::tempdir().unwrap();
    let footage = d.path().join("footage.mp4");
    // 60 s of plain grey footage with sound.
    if !ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=0x808080:s=320x240:r=10:d=60",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=60",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
        footage.to_str().unwrap(),
    ]) {
        eprintln!("skipped: no ffmpeg CLI to make fixtures (set OVE_FIXTURE_FFMPEG)");
        return;
    }
    let (base, puts) = storage();
    // SAFETY: this binary has one test, so nothing reads the environment concurrently.
    unsafe { std::env::set_var("OVE_FAL_REST_URL", &base) };

    let library = ove_store::Library::open(&d.path().join("lib"), Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Prep").unwrap();
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addMedia", "media": {"id": "m_f", "createdAt": 1, "addedAt": 1,
            "data": {"type": "video", "fileName": "footage.mp4", "width": 320, "height": 240, "duration": 60, "hasAudio": true}},
            "entry": {"mediaId": "m_f", "nativePath": footage.to_str().unwrap(), "ownedByBundle": false, "probeStatus": "probed"}},
        {"op": "addTrack", "track": {"id": "t_v", "name": "Video", "order": 1, "type": "video"}},
        {"op": "addTrack", "track": {"id": "t_t", "name": "Titles", "order": 0, "type": "video"}},
        // The clip shows 4 s of the 60 s source (from 10 s).
        {"op": "addItem", "item": {"id": "clip", "trackId": "t_v", "type": "video", "mediaItemId": "m_f",
            "startTime": 0, "endTime": 4, "trimStart": 10}},
        {"op": "addItem", "item": {"id": "title", "trackId": "t_t", "type": "text", "startTime": 0, "endTime": 4,
            "textContent": "TITLE", "fontSize": 200, "color": "#ffffff"}},
    ]))
    .unwrap();
    p.apply(ops, Source::Gui, None).unwrap();
    let bundle = p.bundle().to_path_buf();
    p.close().unwrap();

    let model = ove_generate::catalog::find(Some("fal:topaz-upscale"), Kind::Video).unwrap();
    let req = |prep: PrepSpec| Request {
        refs: vec![Ref { role: Some(Role::Source), prep: Some(prep), ..Default::default() }],
        ..Default::default()
    };
    let prep = ove_tools::tools::ai_prep::preparer();
    let now = ove_core::Clock::now_ms(&ove_core::SystemClock);

    // Trimmed range only: the clip's 4 s, downscaled to the model's short side.
    let trimmed = PrepSpec {
        source: PrepSource::Media { media: "m_f".into(), range: Some([10.0, 14.0]) },
        max_short_side: 120,
        encoding: "h264".into(),
    };
    let inputs = ove_generate::refs::resolve(
        &bundle,
        "g_trim",
        &model,
        &req(trimmed),
        "fal-test-key-0123456789",
        prep.as_ref(),
        now,
    )
    .unwrap();
    assert!(inputs.source_video.is_some());
    let (_, info) = probe(&puts.lock().unwrap()[0], d.path(), "uploaded-trim.mp4");
    let secs = info.duration_us.unwrap() as f64 / 1e6;
    assert!((secs - 4.0).abs() < 0.25, "the uploaded video is {secs} s, not 4 s");
    let v = info.video.unwrap();
    assert!(v.width.min(v.height) <= 120, "downscaled: {}x{}", v.width, v.height);

    // Timeline span: the title over the footage, as it plays.
    let span =
        PrepSpec { source: PrepSource::Span { start: 0.0, end: 2.0 }, max_short_side: 360, encoding: "h264".into() };
    ove_generate::refs::resolve(
        &bundle,
        "g_span",
        &model,
        &req(span),
        "fal-test-key-0123456789",
        prep.as_ref(),
        now + 1,
    )
    .unwrap();
    let (file, info) = probe(&puts.lock().unwrap()[1], d.path(), "uploaded-span.mp4");
    assert!((info.duration_us.unwrap() as f64 / 1e6 - 2.0).abs() < 0.25);
    let frame = ove_analyze::grab(&file, 1.0, None).unwrap();
    let white = frame.rgba.chunks(4).filter(|px| px[0] > 230 && px[1] > 230 && px[2] > 230).count();
    eprintln!(
        "trimmed upload {secs:.3} s {}x{}; span frame {}x{} with {white} white pixels",
        v.width, v.height, frame.width, frame.height
    );
    let grey =
        frame.rgba.chunks(4).filter(|px| (px[0] as i32 - 128).abs() < 20 && (px[1] as i32 - 128).abs() < 20).count();
    assert!(white > 200, "the title shows in the uploaded reference ({white} white pixels)");
    assert!(grey > white, "over the footage ({grey} grey pixels)");

    // The trimmed clip alone has no title in it.
    let (clip, _) = probe(&puts.lock().unwrap()[0], d.path(), "again.mp4");
    let f = ove_analyze::grab(&clip, 1.0, None).unwrap();
    assert_eq!(f.rgba.chunks(4).filter(|px| px[0] > 230 && px[1] > 230 && px[2] > 230).count(), 0);

    // A still frame (transition frames).
    let still = PrepSpec { source: PrepSource::Frame { at: 1.0 }, max_short_side: 240, encoding: "png".into() };
    let out = d.path().join("frame.png");
    prep.prepare(&bundle, &still, &out).unwrap();
    assert!(std::fs::read(&out).unwrap().starts_with(b"\x89PNG"));
    // Temporary files live in the job's folder until the job ends (execute_with removes it).
    assert!(ove_generate::prep::work_dir(&bundle, "g_trim").join("ref0.mp4").is_file());
    ove_generate::prep::cleanup(&bundle, "g_trim");
    assert!(!ove_generate::prep::work_dir(&bundle, "g_trim").exists());
}
