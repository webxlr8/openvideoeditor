//! A running tool server ends once its integration is turned off, revoked or removed (add-integrations-marketplace,
//! security review 10 and finding M1 of task 5.2), and one whose integration stays on keeps running.
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::time::{Duration, Instant};

use ove_tools::integrations::IntegrationStore;
use ove_tools::integrations::serve::{Launch, WATCH_EVERY, run_while_on};
use serde_json::{Value, json};

fn ledger(enabled: bool, revoked: Option<&str>) -> Value {
    let mut v = json!({
        "manifest": {"id": "demo", "name": "Demo", "version": "1.0.0", "description": "A demonstration.",
                     "publisher": {"name": "Example"}, "licence": "MIT", "homepage": "https://example.com"},
        "manifestSha256": "0".repeat(64), "registry": "https://reg.example/index/v1.json", "installedMs": 1,
        "enabled": enabled, "reviewed": true,
    });
    if let Some(r) = revoked {
        v["revoked"] = json!(r);
    }
    v
}

fn write(store: &IntegrationStore, v: &Value) {
    std::fs::create_dir_all(store.dir("demo")).unwrap();
    std::fs::write(store.dir("demo").join("ledger.json"), serde_json::to_vec(v).unwrap()).unwrap();
}

/// A server that would run for 30 s.
fn sleeper(dir: &std::path::Path) -> Launch {
    Launch {
        program: "/bin/sleep".into(),
        args: vec!["30".into()],
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        cwd: dir.to_path_buf(),
        secrets: vec![],
    }
}

/// Runs the sleeper, applies `change` after 300 ms, and returns how long the server lived.
fn lifetime(change: impl FnOnce(&IntegrationStore) + Send + 'static) -> Duration {
    let d = tempfile::tempdir().unwrap();
    let store = IntegrationStore::new(d.path().join("integrations"));
    write(&store, &ledger(true, None));
    let l = sleeper(d.path());
    let s2 = store.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        change(&s2);
    });
    let t0 = Instant::now();
    run_while_on(&l, &store, "demo").unwrap();
    t0.elapsed()
}

#[test]
fn turning_off_revoking_or_removing_ends_the_server() {
    let limit = WATCH_EVERY * 3 + Duration::from_millis(300);
    let off = lifetime(|s| write(s, &ledger(false, None)));
    assert!(off < limit, "still running {off:?} after it was turned off");
    let revoked = lifetime(|s| write(s, &ledger(false, Some("It sent files away."))));
    assert!(revoked < limit, "still running {revoked:?} after it was revoked");
    let removed = lifetime(|s| std::fs::remove_dir_all(s.dir("demo")).unwrap());
    assert!(removed < limit, "still running {removed:?} after it was removed");
}

#[test]
fn a_server_whose_integration_stays_on_keeps_running() {
    let d = tempfile::tempdir().unwrap();
    let store = IntegrationStore::new(d.path().join("integrations"));
    write(&store, &ledger(true, None));
    let mut l = sleeper(d.path());
    l.args = vec!["2".into()];
    let t0 = Instant::now();
    assert_eq!(run_while_on(&l, &store, "demo").unwrap(), 0);
    assert!(t0.elapsed() >= Duration::from_millis(1900), "ended early: {:?}", t0.elapsed());
}
