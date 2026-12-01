//! Lottie import and diagnostics (add-viewer-interaction-and-text-fills task 5.3): `add_media` reads a Lottie file
//! into a `lottie` media record and item; a file with expressions is imported, and check and verify name the item and
//! the feature; a corrupt or non-Lottie file is refused with a message and adds no media.
#![cfg(feature = "media")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::sync::Arc;

use ove_core::revision::Source;
use ove_tools::{BundleCtx, Surface};
use serde_json::{Value, json};

const SLIDE: &str = r#"{"v":"5.7.0","fr":30,"ip":0,"op":60,"w":320,"h":180,"layers":[
    {"ty":4,"ind":1,"ip":0,"op":60,"st":0,"ks":{
        "o":{"a":0,"k":100},"r":{"a":0,"k":0},"s":{"a":0,"k":[100,100]},"a":{"a":0,"k":[0,0]},"p":{"a":0,"k":[160,90]}},
     "shapes":[{"ty":"gr","it":[
        {"ty":"rc","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[40,40]},"r":{"a":0,"k":0}},
        {"ty":"fl","c":{"a":0,"k":[1,0,0,1]},"o":{"a":0,"k":100}},
        {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]}]}]}"#;

fn call(ctx: &mut BundleCtx, tool: &str, args: Value) -> Result<ove_tools::Receipt, ove_tools::Fail> {
    ove_tools::call(ctx, tool, args.as_object().unwrap())
}

#[test]
fn a_lottie_file_imports_and_unsupported_features_are_reported() {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    library.create("Motion").unwrap().close().unwrap();
    let plain = d.path().join("badge.json");
    std::fs::write(&plain, SLIDE).unwrap();
    let scripted = d.path().join("spin.json");
    std::fs::write(&scripted, SLIDE.replacen(r#""r":{"a":0,"k":0}"#, r#""r":{"a":0,"k":0,"x":"time * 90"}"#, 1))
        .unwrap();
    let mut ctx = BundleCtx::open(Some(&lib), Surface::Mcp, Source::Mcp).unwrap();
    let r = call(&mut ctx, "add_media", json!({"project": "Motion", "paths": [plain, scripted]})).unwrap();
    assert_eq!(r.json["mediaAdded"], 2, "{}", r.json);
    let media = call(&mut ctx, "list_media", json!({"project": "Motion", "all": true})).unwrap();
    let text = media.text.clone();
    assert!(text.contains("lottie"), "{text}");

    // The project has two lottie items of 2 s; their media records carry the size, rate and unsupported features.
    let printed = call(&mut ctx, "print_timeline", json!({"project": "Motion"})).unwrap();
    let source = printed.json["source"].as_str().map(str::to_string).unwrap_or(printed.text.clone());
    assert_eq!(source.matches("<lottie").count(), 2, "{source}");
    assert!(source.contains("end={2}"), "{source}");

    // Verify and check name the item with expressions.
    let v = call(&mut ctx, "verify_timeline", json!({"project": "Motion"})).unwrap();
    let findings: Vec<&Value> =
        v.json["findings"].as_array().unwrap().iter().filter(|f| f["lint"] == "lottie.unsupported").collect();
    assert_eq!(findings.len(), 1, "{}", v.json);
    assert!(findings[0]["message"].as_str().unwrap().contains("expressions"));
    let check = call(&mut ctx, "check_timeline", json!({"project": "Motion", "source": source})).unwrap();
    assert!(check.json.to_string().contains("lottie.unsupported"), "{}", check.json);
}

#[test]
fn a_corrupt_lottie_file_is_refused_and_adds_no_media() {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    library.create("Broken").unwrap().close().unwrap();
    let mut ctx = BundleCtx::open(Some(&lib), Surface::Mcp, Source::Mcp).unwrap();
    for (name, body) in [
        ("cut.json", &SLIDE[..200]),
        ("notes.json", "{\"title\": \"not an animation\"}"),
        ("bad.lottie", "PK\u{3}\u{4}garbage"),
    ] {
        let f = d.path().join(name);
        std::fs::write(&f, body).unwrap();
        let e = call(&mut ctx, "add_media", json!({"project": "Broken", "paths": [f]})).unwrap_err();
        assert_eq!(e.code, "media.unsupported", "{name}");
        assert!(e.message.contains(name) && e.message.contains("can't be imported"), "{name}: {}", e.message);
    }
    let media = call(&mut ctx, "list_media", json!({"project": "Broken", "all": true})).unwrap();
    assert_eq!(media.json["media"].as_array().map(Vec::len).unwrap_or(0), 0, "{}", media.json);
}
