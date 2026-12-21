//! Two speaker analyses of one media file stored at once must both succeed: the embeddings file and the analysis
//! each go through a temporary file of their own per write. With one shared `emb.part` / `json.part` name, the first
//! rename took the other writer's file away and it failed with "not found" (the same race as the analysis cache,
//! docs/flaky-tests.md, create_multicam).
#![allow(clippy::unwrap_used, reason = "test code: a failure here is a failed test")]

use ove_analyze::speakers::{DIM, FileAnalysis, VERSION, cache_path, load, load_embeddings, store};

#[test]
fn concurrent_stores_of_one_speaker_analysis_all_succeed() {
    let d = tempfile::tempdir().unwrap();
    let bundle = d.path().to_path_buf();
    let a = FileAnalysis { version: VERSION, model: "test".into(), threshold: 0.5, windows: vec![], clusters: vec![] };
    let embeddings: Vec<Vec<f32>> = (0..3).map(|i| vec![i as f32; DIM]).collect();
    for round in 0..20 {
        let threads: Vec<_> = (0..6)
            .map(|_| {
                let (bundle, a, e) = (bundle.clone(), a.clone(), embeddings.clone());
                std::thread::spawn(move || store(&bundle, "k0123456789abcdef", &a, &e))
            })
            .collect();
        for t in threads {
            t.join().unwrap().unwrap_or_else(|e| panic!("round {round}: a concurrent store failed: {e}"));
        }
    }
    assert_eq!(load(&bundle, "k0123456789abcdef", 0.5), Some(a));
    assert_eq!(load_embeddings(&bundle, "k0123456789abcdef", 3), Some(embeddings));
    let dir = cache_path(&bundle, "k0123456789abcdef").parent().unwrap().to_path_buf();
    let left: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
        .collect();
    assert!(left.is_empty(), "temporary files left behind: {left:?}");
}
