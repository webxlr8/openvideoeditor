//! Drift check for `docs/spec/generation-catalog.md` (task 1.5): the file must equal what the catalog types generate.
//! `UPDATE_GOLDEN=1` rewrites it.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]

use std::path::PathBuf;

#[test]
fn the_catalog_format_doc_matches_the_code() {
    let path: PathBuf =
        [env!("CARGO_MANIFEST_DIR"), "..", "..", "docs", "spec", "generation-catalog.md"].iter().collect();
    let got = ove_generate::catalog::doc::markdown();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &got).unwrap();
    }
    let want = std::fs::read_to_string(&path).expect("docs/spec/generation-catalog.md; run with UPDATE_GOLDEN=1");
    assert!(
        want.replace("\r\n", "\n") == got,
        "docs/spec/generation-catalog.md is out of date: run UPDATE_GOLDEN=1 cargo test -p ove-generate --test catalog_doc"
    );
}
