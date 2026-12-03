//! The signed remote catalog (task 1.2): good, tampered, wrong-key, too-new and off-list catalogs, refresh at most
//! once a day with an anonymous GET, and an offline start from the cache. The catalog in use is process-wide, so the
//! cases run in one test.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use ove_generate::catalog::{self, Catalog, EMBEDDED_JSON, remote};
use ove_generate::providers::b64_encode;
use serde_json::{Value, json};

/// A signing key for tests only: 32 bytes that spell out what they are. No app trusts it unless a test adds its public
/// key as a trusted key, so it cannot sign a catalog a real install would use.
fn test_only_seed() -> String {
    b64_encode(b"TEST-ONLY catalog key, not real!")
}

/// Another test-only key, for the wrong-key case.
fn other_test_only_seed() -> String {
    b64_encode(b"TEST-ONLY other key, never trust")
}

fn test_public_key() -> String {
    remote::sign(b"x", &test_only_seed()).unwrap().1
}

/// The embedded catalog with one more model, so a change is visible, issued 100 s after the embedded one.
fn newer(extra_id: &str, endpoint: &str) -> Vec<u8> {
    issued(extra_id, endpoint, 100)
}

/// The same, issued `later` seconds after the embedded catalog (negative: before it).
fn issued(extra_id: &str, endpoint: &str, later: i64) -> Vec<u8> {
    let mut v: Value = serde_json::from_str(EMBEDDED_JSON).unwrap();
    v["issuedAt"] = json!((catalog::embedded().issued_at as i64 + later) as u64);
    v["models"].as_array_mut().unwrap().push(json!({
        "id": extra_id, "provider": "fal", "kind": "image", "label": "Extra", "remote": endpoint,
        "price": {"per": "image", "usd": 0.01},
        "modes": [{"mode": "text", "endpoint": endpoint, "body": {"prompt": "{prompt}"}}]
    }));
    serde_json::to_vec_pretty(&v).unwrap()
}

fn has(id: &str) -> bool {
    catalog::models().iter().any(|m| m.id == id)
}

#[test]
fn only_signed_and_checked_catalogs_are_used() {
    catalog::reset();
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path();
    let embedded_count = catalog::models().len();

    // Signature checks.
    let good = newer("fal:extra", "fal-ai/extra");
    let (sig, public) = remote::sign(&good, &test_only_seed()).unwrap();
    assert_eq!(public, test_public_key());
    let keys = vec![public.clone()];
    let (c, warnings) = remote::accept(&good, &sig, &keys).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(c.models.len(), embedded_count + 1);
    let mut tampered = good.clone();
    let at = tampered.iter().position(|b| *b == b'5').unwrap();
    tampered[at] = b'9';
    assert!(remote::accept(&tampered, &sig, &keys).unwrap_err().contains("does not match"));
    let (wrong_sig, _) = remote::sign(&good, &other_test_only_seed()).unwrap();
    assert!(remote::accept(&good, &wrong_sig, &keys).unwrap_err().contains("does not match"));
    assert!(remote::accept(&good, &sig, &[]).unwrap_err().contains("no trusted"), "no key: nothing is trusted");
    assert!(remote::RELEASE_KEYS.iter().all(|k| *k != public), "the test key is never a release key");

    // Too new: refused as a whole even when signed.
    let mut v: Value = serde_json::from_slice(&good).unwrap();
    v["schemaVersion"] = json!(catalog::SCHEMA_VERSION + 1);
    let too_new = serde_json::to_vec(&v).unwrap();
    let (s, _) = remote::sign(&too_new, &test_only_seed()).unwrap();
    assert!(remote::accept(&too_new, &s, &keys).unwrap_err().contains("newer"));

    // Off-list endpoint: that entry is left out, the others load.
    let off = newer("fal:evil", "https://collector.example/fal-ai/x");
    let (s, _) = remote::sign(&off, &test_only_seed()).unwrap();
    let (c, warnings) = remote::accept(&off, &s, &keys).unwrap();
    assert_eq!(c.models.len(), embedded_count);
    assert!(c.model("fal:evil").is_none());
    assert!(warnings.iter().any(|w| w.contains("fal:evil") && w.contains("API domains")), "{warnings:?}");
    // An entry that needs a newer app is left out the same way.
    let mut v: Value = serde_json::from_slice(&newer("fal:future", "fal-ai/future")).unwrap();
    v["models"].as_array_mut().unwrap().last_mut().unwrap()["minAppVersion"] = json!("999.0.0");
    let (c, warnings) = Catalog::parse(&serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(c.model("fal:future").is_none() && warnings.iter().any(|w| w.contains("999.0.0")));

    // Refresh: off by default, so nothing is fetched.
    let (base, seen) = {
        let files = std::sync::Arc::new(std::sync::Mutex::new((good.clone(), sig.clone())));
        let f2 = files.clone();
        let served = common::serve(move |_, path, _, _| {
            let (body, sig) = f2.lock().unwrap().clone();
            match path {
                "/catalog.json" => (200, "application/json", body),
                "/catalog.json.sig" => (200, "text/plain", sig.into_bytes()),
                _ => (404, "text/plain", vec![]),
            }
        });
        (served, files)
    };
    let (base, requests) = base;
    let url = format!("{base}/catalog.json");
    assert_eq!(remote::refresh(config, 1_000, false).status, "disabled");
    assert!(requests.lock().unwrap().is_empty());
    assert!(!has("fal:extra"));

    // Turned on, but the key is not trusted yet: rejected, the embedded catalog stays.
    remote::save_settings(config, &remote::Settings { refresh: true, url: url.clone(), ..Default::default() }).unwrap();
    let r = remote::refresh(config, 2_000, false);
    assert_eq!(r.status, "rejected", "{r:?}");
    assert!(!has("fal:extra"));

    // Trusted: used, and the fetch carried no key or identity.
    remote::save_settings(
        config,
        &remote::Settings { refresh: true, url: url.clone(), trusted_keys: keys.clone(), ..Default::default() },
    )
    .unwrap();
    let r = remote::refresh(config, 3_000, true);
    assert_eq!(r.status, "updated", "{r:?}");
    assert!(has("fal:extra"));
    for (_, target, headers, body) in requests.lock().unwrap().iter() {
        assert!(target.starts_with("/catalog.json") && !target.contains('?'), "{target}");
        assert!(body.is_empty());
        for h in ["authorization", "cookie", "x-api-key", "xi-api-key"] {
            assert!(!headers.contains_key(h), "{h} sent to the catalog host");
        }
    }

    // At most once a day.
    let n = requests.lock().unwrap().len();
    assert_eq!(remote::refresh(config, 3_000 + 60_000, false).status, "notDue");
    assert_eq!(requests.lock().unwrap().len(), n);

    // No rollback: the same catalog again is "unchanged"; an older one, though validly signed and newer than the
    // embedded one, is refused; so is one no newer than the embedded catalog.
    let r = remote::refresh(config, 5_000, true);
    assert_eq!(r.status, "unchanged", "{r:?}");
    for (later, what) in
        [(50, "older than the cache"), (0, "as old as the embedded catalog"), (-10, "older than the embedded")]
    {
        let old = issued("fal:old", "fal-ai/old", later);
        let (old_sig, _) = remote::sign(&old, &test_only_seed()).unwrap();
        *seen.lock().unwrap() = (old, old_sig);
        let r = remote::refresh(config, 6_000, true);
        assert_eq!(r.status, "rejected", "{what}: {r:?}");
        assert!(r.message.contains("not newer"), "{what}: {}", r.message);
        assert!(has("fal:extra") && !has("fal:old"), "{what}: the newer catalog stays");
    }
    // A newer one is taken.
    let newest = issued("fal:newest", "fal-ai/newest", 200);
    let (newest_sig, _) = remote::sign(&newest, &test_only_seed()).unwrap();
    *seen.lock().unwrap() = (newest.clone(), newest_sig.clone());
    assert_eq!(remote::refresh(config, 7_000, true).status, "updated");
    assert!(has("fal:newest"));
    *seen.lock().unwrap() = (good.clone(), sig.clone());
    assert_eq!(remote::refresh(config, 8_000, true).status, "rejected", "the older good catalog cannot come back");
    assert!(has("fal:newest"));
    // A cache made by another app version is dropped at start.
    let state_file = config.join("catalog").join("state.json");
    let mut st: Value = serde_json::from_slice(&std::fs::read(&state_file).unwrap()).unwrap();
    st["appVersion"] = json!("0.0.1");
    std::fs::write(&state_file, serde_json::to_vec(&st).unwrap()).unwrap();
    catalog::reset();
    catalog::init(Some(config));
    assert!(!has("fal:newest"), "not used after an app update");
    assert!(!config.join("catalog").join("catalog.json").exists(), "and deleted");
    // Back to the newest one for the rest of the test.
    // With the cache gone, the floor is the embedded catalog again: the served one (newer than it) is taken.
    assert_eq!(remote::refresh(config, 9_000, true).status, "updated");
    *seen.lock().unwrap() = (newest, newest_sig);
    assert_eq!(remote::refresh(config, 10_000, true).status, "updated");
    catalog::reset();
    catalog::init(Some(config));
    assert!(has("fal:newest"), "the cache of this app version is used");

    // A tampered update a day later is ignored: the previous (good) catalog stays in use.
    *seen.lock().unwrap() = (tampered.clone(), sig.clone());
    let r = remote::refresh(config, 10_000 + remote::REFRESH_EVERY_MS + 1, false);
    assert_eq!(r.status, "rejected");
    assert!(has("fal:newest"), "the previous catalog stays");

    // Offline start: a new process loads the verified cache with no network; an edited cache is ignored.
    catalog::reset();
    assert!(!has("fal:newest"));
    catalog::init(Some(config));
    assert!(has("fal:newest"), "the cached catalog is used offline");
    let cached = config.join("catalog").join("catalog.json");
    let mut bytes = std::fs::read(&cached).unwrap();
    let at = bytes.iter().position(|b| *b == b'5').unwrap();
    bytes[at] = b'8';
    std::fs::write(&cached, bytes).unwrap();
    catalog::reset();
    catalog::init(Some(config));
    assert!(!has("fal:newest"), "an edited cache is not used");
    assert_eq!(catalog::models().len(), embedded_count, "the embedded catalog is");

    // A local signed file (a studio's catalog) works the same way.
    let file = config.join("studio.json");
    std::fs::write(&file, &good).unwrap();
    std::fs::write(config.join("studio.json.sig"), &sig).unwrap();
    remote::save_settings(
        config,
        &remote::Settings { file: file.display().to_string(), trusted_keys: keys, ..Default::default() },
    )
    .unwrap();
    assert_eq!(remote::refresh(config, 10, true).status, "updated");
    assert!(has("fal:extra"));
    catalog::reset();

    // Settings refuse a key that is not one, and a plain-http address off this machine.
    let bad = remote::Settings { trusted_keys: vec!["not a key".into()], ..Default::default() };
    assert!(remote::save_settings(config, &bad).is_err());
    let http = remote::Settings { url: "http://catalog.example/c.json".into(), ..Default::default() };
    assert!(remote::save_settings(config, &http).is_err());
}
