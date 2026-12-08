//! An encoder that stops answering fails the export with a message, within the encoder stall limit, instead of
//! holding it forever (B9g: CI runs hung for hours in video-encode tests).
//!
//! The limit is set to one nanosecond for this test binary (`OVE_ENCODER_STALL_SECS`), so no call into the file
//! writer, starting with opening the encoders, can answer in time: it stands in for a stuck encoder.
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use ove_render::export::{
    Container, ExportError, ExportSettings, Picture, SourceSpec, VideoCodec, VideoSettings, export_frames, partial_path,
};

#[test]
fn a_stuck_encoder_fails_the_export_with_a_message_and_leaves_no_file() {
    // SAFETY: the only test in this binary sets the variable before any other thread of it starts and before the
    // limit is first read.
    unsafe { std::env::set_var("OVE_ENCODER_STALL_SECS", "0.000000001") };
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("stuck.mp4");
    let settings = ExportSettings {
        container: Container::Mp4,
        video: Some(VideoSettings { codec: VideoCodec::H264, ..VideoSettings::default() }),
        audio: None,
        ..ExportSettings::default()
    };
    let spec = SourceSpec { width: 256, height: 144, fps: 30, duration: 200_000, hdr: false };
    let asked = Instant::now();
    let r = export_frames(
        spec,
        &settings,
        &out,
        |_| Picture::Rgba8(ove_render::Rgba::filled(256, 144, [40, 90, 160, 255])),
        |_, n| vec![0.0; n * 2],
        &AtomicBool::new(false),
        |_| {},
    );
    let took = asked.elapsed();
    let Err(ExportError::Ffmpeg(message)) = r else { panic!("expected the export to fail: {r:?}") };
    assert!(message.contains("stopped responding"), "{message}");
    assert!(message.contains("opening the encoders"), "{message}");
    assert!(message.contains("h264"), "names the encoders: {message}");
    assert!(took < Duration::from_secs(10), "{took:?}");
    assert!(!out.exists(), "no output file");
    // The writer's thread finishes opening on its own (making the partial file) and then removes it: the folder is
    // empty and stays empty.
    let partial = partial_path(&out);
    let files = || std::fs::read_dir(dir.path()).map(|r| r.flatten().count()).unwrap_or(0);
    let (start, mut empty_since) = (Instant::now(), None::<Instant>);
    while start.elapsed() < Duration::from_secs(30) {
        match (files(), empty_since) {
            (0, Some(t)) if t.elapsed() >= Duration::from_secs(1) => break,
            (0, None) => empty_since = Some(Instant::now()),
            (0, Some(_)) => {}
            _ => empty_since = None,
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(files(), 0, "the partial file {} is removed once the writer's thread ends", partial.display());
    assert!(!out.exists(), "no output file");
    eprintln!("RESULT stuck encoder: {message} (after {took:?})");
}
