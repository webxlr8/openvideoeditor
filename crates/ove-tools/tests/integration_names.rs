//! Publisher text the app refuses (add-integrations-marketplace, security review 13): names that mix Latin letters
//! with lookalike letters from another script, full-width forms, and the app's own name on an unreviewed entry.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_tools::integrations::{lookalike, parse_index, reserved_publisher};
use serde_json::json;

#[test]
fn lookalike_names_are_recognised() {
    assert!(lookalike("\u{0415}xample Studio"), "Cyrillic Е in a Latin name");
    assert!(lookalike("Ex\u{03B1}mple"), "Greek alpha in a Latin name");
    assert!(lookalike("\u{FF25}xample"), "full-width E");
    assert!(!lookalike("Example Studio"));
    assert!(!lookalike("Студия"), "a name wholly in another script is fine");
    assert!(!lookalike("Café Müller"), "Latin letters with accents are fine");
    assert!(lookalike("\u{1D404}xample"), "mathematical bold E");
    assert!(lookalike("\u{24BA}xample"), "circled E");
    assert!(lookalike("Ex\u{0561}mple"), "Armenian letter");
    assert!(lookalike("Exa\u{A4DF}ple"), "Lisu letter (no fixed list of scripts)");
    assert!(reserved_publisher("OpenVideoEditor"));
    assert!(reserved_publisher("Official OpenVideoEditor Plugins"), "contains the name");
    assert!(reserved_publisher("0penV1de0Ed1tor"), "digits read as letters");
    assert!(reserved_publisher("Оpen Video Editor"), "Cyrillic О");
    assert!(reserved_publisher("ＯｐｅｎＶｉｄｅｏＥｄｉｔｏｒ"), "full-width");
    assert!(reserved_publisher("Ópen Vídeo Edítor"), "accents");
    assert!(lookalike("\u{1D0F}ve Studio"), "small capital o");
    assert!(lookalike("V\u{026A}deo"), "small capital i");
    assert!(lookalike("\u{1D0F}\u{1D20}\u{1D07}"), "small capitals alone");
    assert!(reserved_publisher("OVE"));
    assert!(!reserved_publisher("Ove Studio"));
    assert!(reserved_publisher("Open Video Editor"));
    assert!(reserved_publisher("open-video-editor team"));
    assert!(!reserved_publisher("Open Video Tools"));
}

fn entry(id: &str, name: &str, publisher: &str, reviewed: bool) -> serde_json::Value {
    json!({
        "manifest": {"id": id, "name": name, "version": "1.0.0", "description": "A demonstration.",
                     "publisher": {"name": publisher}, "licence": "MIT", "homepage": "https://example.com"},
        "manifestPath": format!("integrations/{id}/integration.json"), "manifestSha256": "0".repeat(64),
        "skills": [], "reviewed": reviewed,
    })
}

#[test]
fn the_index_skips_lookalike_and_reserved_names_with_the_reason() {
    let index = json!({"format": 1, "revoked": [], "integrations": [
        entry("fake-one", "Demo", "\u{0415}xample", true),
        entry("fake-two", "M\u{0443}sic search", "Example", true),
        entry("fake-three", "Demo", "Open Video Editor", false),
        entry("official", "Demo", "OpenVideoEditor", true),
        entry("fine", "Música", "Example", false),
    ]});
    let r = parse_index("https://reg.example/index/v1.json", &serde_json::to_vec(&index).unwrap()).unwrap();
    let ids: Vec<&str> = r.entries.iter().map(|e| e.manifest.id.as_str()).collect();
    assert_eq!(ids, ["official", "fine"]);
    assert_eq!(r.skipped.len(), 3, "{:?}", r.skipped);
    assert!(r.skipped[0].contains("publisher mixes Latin letters"), "{:?}", r.skipped);
    assert!(r.skipped[1].contains("name mixes Latin letters"), "{:?}", r.skipped);
    assert!(r.skipped[2].contains("reserved"), "{:?}", r.skipped);
}
