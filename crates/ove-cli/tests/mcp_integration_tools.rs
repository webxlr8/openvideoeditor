//! `list_integrations` and `read_integration` over `ove mcp` (add-integrations-marketplace task 3.6): what is installed,
//! read-only, with no request to the registry; an id that is not installed is refused with where the person installs.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

use serde_json::{Value, json};

fn install(config: &Path, id: &str, enabled: bool, reviewed: bool) {
    let dir = config.join("integrations").join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let ledger = json!({
        "manifest": {"id": id, "name": id, "version": "1.0.0", "description": "A demonstration.",
                     "publisher": {"name": format!("{id} Publisher")}, "licence": "MIT",
                     "homepage": "https://example.com", "skills": [format!("{id}-skill")]},
        "manifestSha256": "0".repeat(64), "registry": "https://reg.example/index/v1.json", "installedMs": 1,
        "enabled": enabled, "reviewed": reviewed,
    });
    std::fs::write(dir.join("ledger.json"), serde_json::to_vec(&ledger).unwrap()).unwrap();
}

struct Mcp {
    child: std::process::Child,
    out: BufReader<std::process::ChildStdout>,
    id: i64,
}

impl Mcp {
    fn start(lib: &Path, config: &Path) -> Mcp {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ove"))
            .arg("--library")
            .arg(lib)
            .arg("mcp")
            .env_remove("OVE_LIBRARY")
            .env("OVE_CONFIG_DIR", config)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Mcp { child, out, id: 0 }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params})).unwrap();
        stdin.flush().unwrap();
        let mut reply = String::new();
        self.out.read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap_or_else(|e| panic!("{e}: {reply}"))
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn agents_read_what_is_installed_and_are_told_where_to_install() {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let config = d.path().join("config");
    ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap().create("P").unwrap().close().unwrap();
    install(&config, "checked", true, true);
    install(&config, "sleeping", false, false);

    let mut mcp = Mcp::start(&lib, &config);
    mcp.request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t"}}),
    );
    let tools = mcp.request("tools/list", json!({}))["result"]["tools"].to_string();
    assert!(tools.contains("list_integrations") && tools.contains("read_integration"));

    let listed = mcp.request("tools/call", json!({"name": "list_integrations", "arguments": {}}));
    let s = &listed["result"]["structuredContent"];
    assert_eq!(s["count"], 2, "{listed}");
    let states: Vec<(String, String)> = s["integrations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["id"].as_str().unwrap().to_string(), i["state"].as_str().unwrap().to_string()))
        .collect();
    assert_eq!(states, [("checked".into(), "on".into()), ("sleeping".into(), "off".into())]);

    let read = mcp.request("tools/call", json!({"name": "read_integration", "arguments": {"id": "checked"}}));
    let text = read["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("checked Publisher") && text.contains("Settings → Integrations"), "{text}");

    let missing = mcp.request("tools/call", json!({"name": "read_integration", "arguments": {"id": "nope"}}));
    assert_eq!(missing["result"]["isError"], true);
    assert_eq!(missing["result"]["structuredContent"]["error"]["code"], "integrations.notInstalled");
    assert_eq!(missing["result"]["structuredContent"]["error"]["details"]["installed"], json!(["checked", "sleeping"]));
}
