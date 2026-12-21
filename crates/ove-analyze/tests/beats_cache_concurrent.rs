//! Two beat analyses of one media file stored at once must both succeed: each write uses a temporary file of its
//! own. With one shared `json.part` name, the first rename took the other writer's file away and it failed with
//! "not found" (the same race as the analysis cache, docs/flaky-tests.md, create_multicam).
#![allow(clippy::unwrap_used, reason = "test code: a failure here is a failed test")]

use ove_analyze::beats::{analyse, cache_path, load, store};

#[test]
fn concurrent_stores_of_one_beat_analysis_all_succeed() {
    let d = tempfile::tempdir().unwrap();
    let bundle = d.path().to_path_buf();
    let beats: Vec<f64> = (0..64).map(|i| f64::from(i) * 0.5).collect();
    let downbeats: Vec<f64> = beats.iter().step_by(4).copied().collect();
    let a = analyse(&beats, &downbeats, "test");
    for round in 0..20 {
        let threads: Vec<_> = (0..6)
            .map(|_| {
                let (bundle, a) = (bundle.clone(), a.clone());
                std::thread::spawn(move || store(&bundle, "k0123456789abcdef", &a))
            })
            .collect();
        for t in threads {
            t.join().unwrap().unwrap_or_else(|e| panic!("round {round}: a concurrent store failed: {e}"));
        }
    }
    assert_eq!(load(&bundle, "k0123456789abcdef"), Some(a));
    let dir = cache_path(&bundle, "k0123456789abcdef").parent().unwrap().to_path_buf();
    let left: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
        .collect();
    assert!(left.is_empty(), "temporary files left behind: {left:?}");
}
