//! Only a registry on this computer may serve tool servers over http (security review L6 of task 5.2): an entry of a
//! registry on the internet whose server is fetched from `http://localhost` is skipped with the reason.
#![allow(clippy::unwrap_used, reason = "test code: a failure here is a failed test")]

use ove_tools::integrations::parse_index;
use serde_json::json;

fn index(tarball: &str) -> Vec<u8> {
    let integrity = format!("sha512-{}==", "A".repeat(86));
    serde_json::to_vec(&json!({"format": 1, "revoked": [], "integrations": [{
        "manifest": {"id": "demo", "name": "Demo", "version": "1.0.0", "description": "A demonstration.",
                     "publisher": {"name": "Example"}, "licence": "MIT", "homepage": "https://example.com",
                     "server": {"node": {"package": "demo", "version": "1.0.0", "tarball": tarball,
                                         "integrity": integrity, "bin": "s.js"}, "tools": ["search"]}},
        "manifestPath": "integrations/demo/integration.json", "manifestSha256": "0".repeat(64),
        "skills": [], "reviewed": true,
    }]}))
    .unwrap()
}

#[test]
fn http_servers_only_from_a_registry_on_this_computer() {
    let local = "http://127.0.0.1:8080/demo.tgz";
    let remote = parse_index("https://reg.example/index/v1.json", &index(local)).unwrap();
    assert!(remote.entries.is_empty());
    assert!(remote.skipped[0].contains("only a registry on this computer"), "{:?}", remote.skipped);

    for reg in ["http://127.0.0.1:8080/index/v1.json", "file:///tmp/registry/index/v1.json"] {
        let r = parse_index(reg, &index(local)).unwrap();
        assert_eq!(r.entries.len(), 1, "{reg}: {:?}", r.skipped);
    }
    let https = parse_index("https://reg.example/index/v1.json", &index("https://files.example/demo.tgz")).unwrap();
    assert_eq!(https.entries.len(), 1, "{:?}", https.skipped);
}
