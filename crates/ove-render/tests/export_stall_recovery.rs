//! After an encoder stopped responding, a second export still works while the stuck call is still running (B9h).
//!
//! A test hook stands in for a stalling encoder: it holds the writer's thread in the open of the first video encoder
//! it sees until the test releases it. The stall limit is 3 s for this test binary (`OVE_ENCODER_STALL_SECS`).
//!
//! Limit of the test: the fake stall holds nothing that FFmpeg or the operating system shares between threads. A real
//! stuck encoder might (a driver lock, the DLL loader lock); then the next export stalls too, and its message says
//! to restart the app.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ove_render::export::encoder_thread::{set_open_hook, stuck_writers};
use ove_render::export::encoders::stalled_encoders;
use ove_render::export::{
    Container, ExportError, ExportResult, ExportSettings, Picture, SourceSpec, VideoCodec, VideoSettings, export_frames,
};

/// Set: the next encoder open stalls (and clears it).
static ARMED: AtomicBool = AtomicBool::new(false);
/// Set: the stalled opens return.
static RELEASE: AtomicBool = AtomicBool::new(false);
/// The encoders whose open was held, in order.
static HELD: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn stalling_open(encoder: &str) {
    if ARMED.swap(false, Ordering::SeqCst) {
        HELD.lock().unwrap().push(encoder.to_string());
        while !RELEASE.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn h264_export(name: &str, dir: &std::path::Path) -> Result<ExportResult, ExportError> {
    let settings = ExportSettings {
        container: Container::Mp4,
        video: Some(VideoSettings { codec: VideoCodec::H264, ..VideoSettings::default() }),
        audio: None,
        ..ExportSettings::default()
    };
    let spec = SourceSpec { width: 256, height: 144, fps: 30, duration: 200_000, hdr: false };
    export_frames(
        spec,
        &settings,
        &dir.join(name),
        |_| Picture::Rgba8(ove_render::Rgba::filled(256, 144, [40, 90, 160, 255])),
        |_, n| vec![0.0; n * 2],
        &AtomicBool::new(false),
        |_| {},
    )
}

fn stall_message(r: Result<ExportResult, ExportError>) -> String {
    match r {
        Err(ExportError::Ffmpeg(m)) => m,
        other => panic!("expected the export to stop: {other:?}"),
    }
}

#[test]
fn a_second_export_works_while_the_first_ones_encoder_is_still_stuck() {
    // SAFETY: the only test in this binary sets the variable before any other thread of it starts and before the
    // limit is first read.
    unsafe { std::env::set_var("OVE_ENCODER_STALL_SECS", "3") };
    set_open_hook(Some(stalling_open));
    let dir = tempfile::tempdir().unwrap();

    // 1. The first encoder of the list stalls: the export stops after the limit and names it.
    ARMED.store(true, Ordering::SeqCst);
    let asked = Instant::now();
    let first = stall_message(h264_export("first.mp4", dir.path()));
    let took = asked.elapsed();
    let stuck = HELD.lock().unwrap()[0].clone();
    eprintln!("RESULT first export ({took:?}): {first}");
    assert!(took >= Duration::from_secs(3) && took < Duration::from_secs(20), "{took:?}");
    assert!(first.contains("stopped responding") && first.contains(&format!("stuck in opening {stuck}")), "{first}");
    assert!(first.contains(&format!("later exports skip {stuck}")), "{first}");
    assert!(first.contains("if the next export stops too, restart the app"), "{first}");
    assert_eq!(stuck_writers(), 1);
    assert!(stalled_encoders().contains(&stuck));

    // 2. While that thread is still held, a second export works, without the encoder that stalled.
    let asked = Instant::now();
    let second = h264_export("second.mp4", dir.path()).expect("a second export works while the first is stuck");
    let used = second.video_encoder.clone().unwrap();
    eprintln!("RESULT second export ({:?}): {used}, skipped {:?}", asked.elapsed(), second.encoder_fallbacks);
    assert_ne!(used, stuck);
    assert!(dir.path().join("second.mp4").exists());
    assert_eq!(stuck_writers(), 1, "the first writer is still stuck during the second export");

    // 3. A second stall while the first is still stuck: the message tells the person to restart the app.
    ARMED.store(true, Ordering::SeqCst);
    let third = stall_message(h264_export("third.mp4", dir.path()));
    eprintln!("RESULT third export: {third}");
    assert_eq!(stuck_writers(), 2);
    assert!(third.contains("still stuck as well, so restart the app before exporting again"), "{third}");
    assert!(!dir.path().join("first.mp4").exists() && !dir.path().join("third.mp4").exists());

    // 4. Released, the stuck threads end and are no longer counted.
    RELEASE.store(true, Ordering::SeqCst);
    let start = Instant::now();
    while stuck_writers() > 0 && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(stuck_writers(), 0);
    set_open_hook(None);
}
