//! A dry run of the release CI signing step (task 1.4): the signing tool signs the embedded catalog with a test-only
//! key, and the app accepts the signed file once the person trusts that key; without the key the step skips.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]

use std::process::Command;

use ove_generate::catalog::{self, remote};
use ove_generate::providers::b64_encode;

/// The release job that signs the catalog: tags only, in the reviewed `catalog-signing` environment, and the secret
/// reaches only the step that runs the already-built tool (no toolchain action or build script sees it).
#[test]
fn the_release_signing_job_keeps_the_key_to_one_step() {
    let wf = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/workflows/release.yml"))
        .unwrap()
        .replace("\r\n", "\n");
    let start = wf.find("\n  catalog:\n").expect("a catalog job");
    let rest = &wf[start + 1..];
    // The job ends at the next line indented by two spaces (the next job).
    let end =
        rest.match_indices("\n  ").map(|(i, _)| i).find(|&i| !rest[i + 3..].starts_with(' ')).unwrap_or(rest.len());
    let job = &rest[..end];
    assert!(job.contains("\n    if: startsWith(github.ref, 'refs/tags/v')\n"), "tags only:\n{job}");
    assert!(job.contains("\n    environment: catalog-signing\n"), "a reviewed environment:\n{job}");
    assert!(!job.contains("\n    env:"), "no job-wide environment:\n{job}");
    // Every use of the secret: one value (the step that signs) and one presence test that yields only true/false.
    let uses: Vec<&str> = job.lines().filter(|l| l.contains("secrets.OVE_CATALOG_SIGNING_KEY")).collect();
    assert_eq!(uses.len(), 2, "{uses:?}");
    assert!(uses.iter().any(|l| l.contains("secrets.OVE_CATALOG_SIGNING_KEY != ''")));
    let steps: Vec<&str> = job.split("\n      - ").collect();
    let with_key: Vec<&&str> = steps
        .iter()
        .filter(|s| s.contains("OVE_CATALOG_SIGNING_KEY: ${{ secrets.OVE_CATALOG_SIGNING_KEY }}"))
        .collect();
    assert_eq!(with_key.len(), 1);
    assert!(with_key[0].contains("run: target/release/ove-catalog-sign "), "{}", with_key[0]);
    assert!(!with_key[0].contains("cargo") && !with_key[0].contains("uses:"), "{}", with_key[0]);
    let build = steps.iter().find(|s| s.contains("cargo build")).expect("a build step");
    assert!(!build.contains("secrets."), "the build has no secret: {build}");
}

#[test]
fn ci_dry_run_signs_and_the_app_accepts_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("dist");
    // The release catalog is issued after the catalog of the installed app (here: the embedded one).
    let mut catalog: serde_json::Value = serde_json::from_str(ove_generate::catalog::EMBEDDED_JSON).unwrap();
    catalog["issuedAt"] = (catalog::embedded().issued_at + 60).into();
    let input = dir.path().join("catalog-next.json");
    std::fs::write(&input, serde_json::to_vec_pretty(&catalog).unwrap()).unwrap();
    let tool = env!("CARGO_BIN_EXE_ove-catalog-sign");

    // No secret: nothing is signed, exit code 2 with a message.
    let skipped = Command::new(tool).arg(&input).arg(&out).env_remove("OVE_CATALOG_SIGNING_KEY").output().unwrap();
    assert_eq!(skipped.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&skipped.stderr).contains("not set"));
    assert!(!out.exists());

    // A test-only key (never trusted by an install unless added by hand).
    let seed = b64_encode(b"TEST-ONLY catalog key, not real!");
    let signed = Command::new(tool).arg(&input).arg(&out).env("OVE_CATALOG_SIGNING_KEY", &seed).output().unwrap();
    assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
    let public = String::from_utf8_lossy(&signed.stdout).rsplit(' ').next().unwrap().trim().to_string();
    assert_eq!(std::fs::read(out.join("catalog.json")).unwrap(), std::fs::read(&input).unwrap());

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
