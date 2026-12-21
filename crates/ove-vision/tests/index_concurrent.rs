//! Two index writes of one media file at once must both succeed: each write uses a temporary file of its own. With
//! one shared `safetensors.part` name, the first rename took the other writer's file away and it failed with
//! "not found" (the same race as the analysis cache, docs/flaky-tests.md, create_multicam).
#![allow(clippy::unwrap_used, reason = "test code: a failure here is a failed test")]

use ove_vision::index::{DIM, Index, IndexData, Provenance, index_dir, index_path, normalise, write};

#[test]
fn concurrent_writes_of_one_index_all_succeed() {
    let d = tempfile::tempdir().unwrap();
    let bundle = d.path().to_path_buf();
    let mut row: Vec<f32> = (0..DIM).map(|i| (i % 7) as f32).collect();
    normalise(&mut row);
    let data = IndexData {
        provenance: Provenance {
            model: "test".into(),
            model_hash: "0".repeat(64),
            sampler: 1,
            preprocessing: "test".into(),
        },
        content_id: "c1".into(),
        duration: 10.0,
        embeddings: row,
        times: vec![5.0],
        row_shot: vec![0],
        shots: vec![(0.0, 10.0)],
        cuts: vec![],
        cut_scores: vec![],
        frames: 250,
    };
    let path = index_path(&bundle, "c1");
    for round in 0..20 {
        let threads: Vec<_> = (0..6)
            .map(|_| {
                let (path, data) = (path.clone(), data.clone());
                std::thread::spawn(move || write(&path, &data))
            })
            .collect();
        for t in threads {
            t.join().unwrap().unwrap_or_else(|e| panic!("round {round}: a concurrent write failed: {e}"));
        }
    }
    assert_eq!(Index::open(&path).unwrap().rows(), 1);
    let left: Vec<_> = std::fs::read_dir(index_dir(&bundle))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
        .collect();
    assert!(left.is_empty(), "temporary files left behind: {left:?}");
}
