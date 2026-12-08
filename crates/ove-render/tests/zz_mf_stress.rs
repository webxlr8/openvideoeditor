//! TEMPORARY (B9g, removed before merge): concurrent H.264 exports opened and closed in a loop, to find which
//! encoder path stops or crashes the process on the GPU-less Windows runner. Run with `--ignored`.
//! STRESS_ENCODER: `auto` (the export's own candidate list) or one encoder name (forced).
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use ove_render::export::{Container, ExportSettings, Picture, SourceSpec, VideoCodec, VideoSettings, export_frames};

#[test]
#[ignore]
fn mf_stress() {
    let threads: usize = std::env::var("STRESS_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(8);
    let iters: usize = std::env::var("STRESS_ITERS").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
    let encoder = std::env::var("STRESS_ENCODER").unwrap_or_else(|_| "h264_mf".into());
    let dir = tempfile::tempdir().unwrap();
    let start = Instant::now();
    let (ok, failed) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for t in 0..threads {
            let dir = dir.path().to_path_buf();
            let encoder = encoder.clone();
            let (ok, failed) = (&ok, &failed);
            std::thread::Builder::new()
                .name(format!("stress-{t}"))
                .spawn_scoped(s, move || {
                    for i in 0..iters {
                        let settings = ExportSettings {
                            container: Container::Mp4,
                            video: Some(VideoSettings { codec: VideoCodec::H264, ..VideoSettings::default() }),
                            audio: None,
                            encoder: (encoder != "auto").then(|| encoder.clone()),
                            ..ExportSettings::default()
                        };
                        let out = dir.join(format!("t{t}-{i}.mp4"));
                        let spec = SourceSpec { width: 256, height: 144, fps: 30, duration: 100_000, hdr: false };
                        let r = export_frames(
                            spec,
                            &settings,
                            &out,
                            |_| Picture::Rgba8(ove_render::Rgba::filled(256, 144, [40, 90, 160, 255])),
                            |_, n| vec![0.0; n * 2],
                            &AtomicBool::new(false),
                            |_| {},
                        );
                        match r {
                            Err(e) => {
                                if failed.fetch_add(1, Ordering::Relaxed) == 0 {
                                    eprintln!("first failure, thread {t} iter {i}: {e}");
                                }
                            }
                            Ok(r) => {
                                if ok.fetch_add(1, Ordering::Relaxed) == 0 {
                                    eprintln!("encoder {:?} fallbacks {:?}", r.video_encoder, r.encoder_fallbacks);
                                }
                            }
                        }
                        let _ = std::fs::remove_file(&out);
                    }
                })
                .unwrap();
        }
    });
    eprintln!(
        "STRESS {encoder}: {threads} threads x {iters}: {} ok, {} failed, {:.1}s",
        ok.load(Ordering::Relaxed),
        failed.load(Ordering::Relaxed),
        start.elapsed().as_secs_f64()
    );
}
