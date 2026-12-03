//! add-audio-intelligence (gate 3): until the clean-up render lands, `ove audio denoise` stores the amount as one
//! revision and every receipt says it is not applied yet.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use serde_json::{Value, json};

fn ove(lib: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .args(args)
        .env_remove("OVE_LIBRARY")
        .output()
        .unwrap()
}

fn json_out(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
        panic!("stdout: {}\nstderr: {}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
    })
}

fn setup(dir: &Path) -> PathBuf {
    let lib = dir.join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Talk").unwrap();
    let ops: Vec<ove_core::Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "t_main", "name": "Main", "order": 0, "type": "video"}},
        {"op": "addTrack", "track": {"id": "t_text", "name": "Text", "order": 1, "type": "video"}},
        {"op": "addMedia", "media": {"id": "m", "data": {"type": "video", "fileName": "talk.mov", "duration": 10, "hasAudio": true}},
         "entry": {"mediaId": "m", "nativePath": dir.join("talk.mov").display().to_string(), "ownedByBundle": false}},
        {"op": "addItem", "item": {"id": "v", "trackId": "t_main", "type": "video", "startTime": 0, "endTime": 10, "mediaItemId": "m"}},
        {"op": "addItem", "item": {"id": "t", "trackId": "t_text", "type": "text", "startTime": 0, "endTime": 2, "textContent": "Hi"}}
    ]))
    .unwrap();
    p.apply(ops, ove_core::Source::Gui, None).unwrap();
    p.close().unwrap();
    lib
}

fn revisions(lib: &Path) -> usize {
    json_out(&ove(lib, &["history", "Talk", "--json"]))["revisions"].as_array().unwrap().len()
}

#[test]
fn denoise_is_stored_and_every_receipt_says_not_applied_yet() {
    let d = tempfile::tempdir().unwrap();
    let lib = setup(d.path());
    let before = revisions(&lib);
    let o = ove(&lib, &["audio", "denoise", "Talk", "v", "--amount", "70", "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let v = json_out(&o);
    assert_eq!((v["applied"].as_bool(), v["amount"].as_f64()), (Some(false), Some(70.0)), "{v}");
    assert!(v["note"].as_str().unwrap().contains("not applied yet"), "{v}");
    assert_eq!(revisions(&lib), before + 1);
    let text = json_out(&ove(&lib, &["source", "print", "Talk", "--json"]))["text"].as_str().unwrap().to_string();
    assert!(text.contains("denoise={70}"), "{text}");
    // The human text says it too.
    let o = ove(&lib, &["audio", "denoise", "Talk", "v", "--amount", "40"]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("not applied yet"));
    // Off clears it.
    json_out(&ove(&lib, &["audio", "denoise", "Talk", "v", "--off", "--json"]));
    let text = json_out(&ove(&lib, &["source", "print", "Talk", "--json"]))["text"].as_str().unwrap().to_string();
    assert!(!text.contains("denoise="), "{text}");
    // Refusals: a text item, an amount out of range.
    let o = ove(&lib, &["audio", "denoise", "Talk", "t", "--amount", "50", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    let o = ove(&lib, &["audio", "denoise", "Talk", "v", "--amount", "150", "--json"]);
    assert_eq!(o.status.code(), Some(1));
}
