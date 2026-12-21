//! Two analyses of one media file stored at once (a multicam sync and the background analysis job) must both succeed:
//! each write uses a temporary file of its own. With one shared `.part` name, the first rename took the other
//! writer's file away and it failed with "cannot find the file" (Windows app e2e, flow 71, run 50736552091).
#![allow(clippy::unwrap_used, reason = "test code: a failure here is a failed test")]

use ove_analyze::Loudness;
use ove_analyze::analysis::{Analysis, Status, Summary, status, write_cache};
use ove_analyze::peaks::PeakBuilder;

fn analysis() -> Analysis {
    let mut b = PeakBuilder::new(1);
    for i in 0..48_000 {
        b.push_frame(&[((i % 100) as f32 / 100.0) - 0.5]);
    }
    let peaks = b.finish();
    Analysis {
        summary: Summary {
            version: 1,
            loudness: Loudness {
                integrated_lufs: Some(-20.0),
                loudness_range_lu: 3.0,
                max_short_term_lufs: Some(-18.0),
                sample_peak_dbfs: -6.0,
                true_peak_dbtp: -5.9,
                channels: 1,
                duration: 1.0,
            },
            channels: 1,
            frames: peaks.frames,
            duration: 1.0,
            onset_hop: 512,
        },
        peaks,
        onset: vec![0; 94],
    }
}

#[test]
fn concurrent_writes_of_one_analysis_all_succeed() {
    let d = tempfile::tempdir().unwrap();
    let bundle = d.path().to_path_buf();
    let a = analysis();
    for round in 0..20 {
        let threads: Vec<_> = (0..6)
            .map(|_| {
                let (bundle, a) = (bundle.clone(), a.clone());
                std::thread::spawn(move || write_cache(&bundle, "k0123456789abcdef", &a))
            })
            .collect();
        for t in threads {
            t.join().unwrap().unwrap_or_else(|e| panic!("round {round}: a concurrent write failed: {e}"));
        }
    }
    assert!(matches!(status(&bundle, "k0123456789abcdef"), Status::Ready(_) | Status::Missing));
    let left: Vec<_> = std::fs::read_dir(ove_analyze::analysis::cache_dir(&bundle))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
        .collect();
    assert!(left.is_empty(), "temporary files left behind: {left:?}");
}
