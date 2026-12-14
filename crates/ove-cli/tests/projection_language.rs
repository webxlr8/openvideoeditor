//! The projection is the same bytes whatever the interface language (add-preferences-i18n-and-keymaps task 3.3, D5):
//! `timeline.tsx` is an agent contract, so the person's language preference and the system locale must not reach
//! number printing, names or diagnostics.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use ove_core::{Op, Source};
use serde_json::json;

/// `ove source print` with the interface language `language` in the preferences and `locale` as the system locale.
fn print(lib: &Path, config: &Path, language: &str, locale: &str) -> Vec<u8> {
    std::fs::create_dir_all(config).unwrap();
    std::fs::write(config.join("preferences.json"), json!({"version": 1, "language": language}).to_string()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .args(["source", "print", "Languages"])
        .env_remove("OVE_LIBRARY")
        .env("OVE_CONFIG_DIR", config)
        .env("LANG", locale)
        .env("LC_ALL", locale)
        .output()
        .unwrap();
    assert!(out.status.success(), "ove source print: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

#[test]
fn the_projection_is_the_same_bytes_in_every_interface_language() {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Languages").unwrap();
    // Fractions (a decimal comma in German), non-ASCII text and names (a soft hyphen in the track name), and numbers
    // that locales group differently.
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "main", "name": "Haupt\u{ad}spur", "order": 0, "type": "video"}},
        {"op": "addItem", "item": {"id": "t1", "trackId": "main", "type": "text", "startTime": 1.5, "endTime": 1234.25,
            "textContent": "Größe: 1.234,5 — عنوان", "name": "Titel «eins»", "opacity": 0.25}}
    ]))
    .unwrap();
    p.apply(ops, Source::Gui, None).unwrap();
    p.flush_projection();
    p.close().unwrap();

    let english = print(&lib, &d.path().join("en"), "en", "en_US.UTF-8");
    let german = print(&lib, &d.path().join("de"), "de", "de_DE.UTF-8");
    let arabic = print(&lib, &d.path().join("ar"), "ar-XB", "ar_EG.UTF-8");
    let text = String::from_utf8(english.clone()).unwrap();
    assert!(text.contains("1.5") && text.contains("1234.25") && text.contains("0.25"), "{text}");
    assert_eq!(german, english, "German interface and locale");
    assert_eq!(arabic, english, "right-to-left pseudo-locale and an Arabic system locale");
}
