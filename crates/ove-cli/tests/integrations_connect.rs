//! `ove integrations connect / disconnect` and removal (add-integrations-marketplace task 3.5), with Cursor's
//! configuration in a temporary home folder: the entry runs `ove integrations serve <id>` and holds no secret, it is
//! recorded, and removing the integration takes it out again. Claude Code and Codex use their own commands (tested in
//! `ove-agents`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

struct Fixture {
    _dir: tempfile::TempDir,
    home: PathBuf,
    config: PathBuf,
    lib: PathBuf,
}

fn fixture() -> Fixture {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    std::fs::create_dir_all(home.join(".cursor")).unwrap();
    let config = d.path().join("config");
    let lib = d.path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    // An installed integration with a tool server (as `ove integrations install` leaves it) and no secrets.
    let dir = config.join("integrations/demo");
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let ledger = json!({
        "manifest": {"id": "demo", "name": "Demo", "version": "1.0.0", "description": "A demonstration.",
                     "publisher": {"name": "Example"}, "licence": "MIT", "homepage": "https://example.com",
                     "server": {"node": {"package": "demo", "version": "1.0.0", "tarball": "https://x.example/d.tgz",
                                         "integrity": format!("sha512-{}", "A".repeat(86) + "=="), "bin": "s.js"},
                                "tools": ["search"]}},
        "manifestSha256": "0".repeat(64), "registry": "https://reg.example/index/v1.json", "installedMs": 1,
        "enabled": true, "reviewed": true, "serverBin": "server/s.js", "node": "/usr/local/bin/node",
    });
    std::fs::write(dir.join("ledger.json"), serde_json::to_vec(&ledger).unwrap()).unwrap();
    Fixture { _dir: d, home, config, lib }
}

fn ove(f: &Fixture, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .args(args)
        .env("HOME", &f.home)
        .env("OVE_CONFIG_DIR", &f.config)
        .env("OVE_LIBRARY", &f.lib)
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn cursor(home: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(home.join(".cursor/mcp.json")).unwrap()).unwrap()
}

fn ledger(f: &Fixture) -> Value {
    serde_json::from_slice(&std::fs::read(f.config.join("integrations/demo/ledger.json")).unwrap()).unwrap()
}

#[test]
fn cursor_gets_the_serve_command_and_loses_it_when_the_integration_is_removed() {
    let f = fixture();
    let o = ove(&f, &["integrations", "connect", "demo", "--agent", "cursor"]);
    assert!(o.status.success(), "{}", text(&o));
    let entry = cursor(&f.home)["mcpServers"]["ove-int-demo"].clone();
    assert_eq!(entry["args"], json!(["integrations", "serve", "demo"]), "{entry}");
    assert!(entry["command"].as_str().unwrap().ends_with("ove"), "{entry}");
    assert!(entry.get("env").is_none(), "no secret or environment in the file: {entry}");
    assert_eq!(ledger(&f)["connected"], json!(["cursor"]));

    let o = ove(&f, &["integrations", "connect", "demo", "--agent", "notepad"]);
    assert!(!o.status.success() && text(&o).contains("claude, codex, cursor"), "{}", text(&o));

    let o = ove(&f, &["integrations", "remove", "demo"]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(cursor(&f.home)["mcpServers"].get("ove-int-demo").is_none(), "{}", cursor(&f.home));
    assert!(!f.config.join("integrations/demo").exists());
}

#[test]
fn disconnect_removes_the_entry_and_the_record() {
    let f = fixture();
    assert!(ove(&f, &["integrations", "connect", "demo", "--agent", "cursor"]).status.success());
    let o = ove(&f, &["integrations", "disconnect", "demo", "--agent", "cursor"]);
    assert!(o.status.success() && text(&o).contains("removed demo from cursor"), "{}", text(&o));
    assert!(cursor(&f.home)["mcpServers"].get("ove-int-demo").is_none());
    assert!(ledger(&f).get("connected").is_none(), "{}", ledger(&f));
    let o = ove(&f, &["integrations", "disconnect", "demo", "--agent", "cursor"]);
    assert!(o.status.success() && text(&o).contains("did not have"), "{}", text(&o));
}
