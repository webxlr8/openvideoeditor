//! A dry run of the release CI signing step (task 1.4): the signing tool signs the embedded catalog with a test-only
//! key, and the app accepts the signed file once the person trusts that key; without the key the step skips.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]

use std::process::Command;

use ove_generate::catalog::{self, remote};
use ove_generate::providers::b64_encode;

#[test]
fn ci_dry_run_signs_and_the_app_accepts_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("dist");
    let input = concat!(env!("CARGO_MANIFEST_DIR"), "/src/catalog/embedded.json");
    let tool = env!("CARGO_BIN_EXE_ove-catalog-sign");

    // No secret: nothing is signed, exit code 2 with a message.
    let skipped = Command::new(tool).arg(input).arg(&out).env_remove("OVE_CATALOG_SIGNING_KEY").output().unwrap();
    assert_eq!(skipped.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&skipped.stderr).contains("not set"));
    assert!(!out.exists());

    // A test-only key (never trusted by an install unless added by hand).
    let seed = b64_encode(b"TEST-ONLY catalog key, not real!");
    let signed = Command::new(tool).arg(input).arg(&out).env("OVE_CATALOG_SIGNING_KEY", &seed).output().unwrap();
    assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
    let public = String::from_utf8_lossy(&signed.stdout).rsplit(' ').next().unwrap().trim().to_string();
    assert_eq!(std::fs::read(out.join("catalog.json")).unwrap(), std::fs::read(input).unwrap());

    // The app: a local signed file and the person's trusted key.
    let config = dir.path().join("config");
    let file = out.join("catalog.json").display().to_string();
    remote::save_settings(&config, &remote::Settings { file: file.clone(), ..Default::default() }).unwrap();
    assert_eq!(remote::refresh(&config, 1, true).status, "rejected", "an untrusted key is refused");
    remote::save_settings(&config, &remote::Settings { file, trusted_keys: vec![public], ..Default::default() })
        .unwrap();
    let r = remote::refresh(&config, 2, true);
    assert_eq!(r.status, "updated", "{r:?}");
    assert_eq!(r.models, catalog::embedded().models.len());
    catalog::reset();
}
