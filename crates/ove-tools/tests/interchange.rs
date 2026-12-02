//! The timeline exchange tools over MCP (improve-interchange-and-packaging task 3.2): FCPXML target and version on
//! export and import, the refusals, and the fidelity report in the result.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::sync::Arc;

use ove_core::ops::Op;
use ove_core::revision::Source;
use ove_tools::{BundleCtx, Surface};
use serde_json::{Value, json};

fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Cut").unwrap();
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "v", "name": "Main", "order": 0, "type": "video"}},
        {"op": "addMedia", "media": {"id": "m", "data": {"type": "video", "fileName": "a.mov", "duration": 30, "width": 1920, "height": 1080}},
         "entry": {"mediaId": "m", "nativePath": "/footage/a.mov", "ownedByBundle": false}},
        {"op": "addItem", "item": {"id": "a", "trackId": "v", "type": "video", "startTime": 0, "endTime": 2, "name": "Street",
            "mediaItemId": "m", "transform": {"x": 200, "scale": 1.2}, "effects": [{"id": "b1", "type": "blur"}]}},
        {"op": "addItem", "item": {"id": "b", "trackId": "v", "type": "video", "startTime": 2, "endTime": 4, "name": "Market",
            "mediaItemId": "m", "effects": [{"id": "b2", "type": "blur"}]}}
    ]))
    .unwrap();
    p.apply(ops, Source::Gui, None).unwrap();
    p.close().unwrap();
    (d, lib)
}

fn call(ctx: &mut BundleCtx, name: &str, a: Value) -> Result<Value, ove_tools::Fail> {
    ove_tools::call(ctx, name, a.as_object().unwrap()).map(|r| r.json)
}

#[test]
fn export_and_import_take_a_target_and_version() {
    let (d, lib) = fixture();
    let mut ctx = BundleCtx::open(Some(&lib), Surface::Mcp, Source::Mcp).unwrap();
    let file = d.path().join("cut.fcpxml");
    let v = call(
        &mut ctx,
        "export_timeline_file",
        json!({"project": "Cut", "file": file, "target": "fcp", "version": "1.13"}),
    )
    .unwrap();
    assert_eq!((v["target"].as_str(), v["version"].as_str()), (Some("fcp"), Some("1.13")), "{v}");
    assert_eq!(v["report"]["lost"], json!([{"property": "effects", "count": 2, "items": ["Street", "Market"]}]), "{v}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("<fcpxml version=\"1.13\">"), "{text}");

    // A version the target does not open.
    let e = call(
        &mut ctx,
        "export_timeline_file",
        json!({"project": "Cut", "file": d.path().join("r.fcpxml"), "target": "resolve", "version": "1.14"}),
    )
    .unwrap_err();
    assert_eq!(e.code, "format.unsupported");
    assert_eq!(e.message, "DaVinci Resolve does not open FCPXML 1.14; use 1.10, 1.11, 1.12");
    assert!(!d.path().join("r.fcpxml").exists());
    // Targets are for FCPXML only.
    let e = call(
        &mut ctx,
        "export_timeline_file",
        json!({"project": "Cut", "file": d.path().join("c.xml"), "target": "fcp"}),
    )
    .unwrap_err();
    assert_eq!(e.code, "format.unsupported");

    // Import: a version check, then the import itself with the framing back.
    let e =
        call(&mut ctx, "import_timeline_file", json!({"project": "Cut", "file": file, "version": "1.10"})).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.message.ends_with("is FCPXML 1.13, not 1.10")),
        ("import.version", true),
        "{}",
        e.message
    );
    let v = call(
        &mut ctx,
        "import_timeline_file",
        json!({"project": "Cut", "file": file, "version": "1.13", "target": "fcp"}),
    )
    .unwrap();
    assert_eq!(v["clips"], 2, "{v}");
    assert_eq!(v["notRestored"], json!([]), "{v}");
}
