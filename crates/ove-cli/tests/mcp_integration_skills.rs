//! Integration skills over `ove mcp` (add-integrations-marketplace task 3.6, security review 4): agents there have a
//! shell, so only skills of reviewed integrations that are on are offered (as prompts, resources and `list_skills`),
//! labelled third-party with the publisher; another integration's skills are refused with the reason.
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

use ove_tools::skills::{Origin, SkillStore};
use serde_json::{Value, json};

fn skill(name: &str) -> String {
    format!("---\nname: {name}\ndescription: The {name} playbook.\n---\n\nSteps.\n")
}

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
fn only_reviewed_integrations_that_are_on_reach_agents_with_a_shell() {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let config = d.path().join("config");
    ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap().create("P").unwrap().close().unwrap();
    let store = SkillStore::of_library(&lib);
    for id in ["checked", "unchecked", "sleeping"] {
        let origin = Origin::Integration { id: id.into(), registry: "https://reg.example/index/v1.json".into() };
        store.write(&format!("{id}-skill"), &skill(id), origin, None).unwrap();
    }
    install(&config, "checked", true, true);
    install(&config, "unchecked", true, false);
    install(&config, "sleeping", false, true);

    let mut mcp = Mcp::start(&lib, &config);
    mcp.request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t"}}),
    );

    let prompts = mcp.request("prompts/list", json!({}))["result"]["prompts"].clone();
    let names: Vec<&str> = prompts.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"checked-skill"), "{prompts}");
    assert!(!names.contains(&"unchecked-skill") && !names.contains(&"sleeping-skill"), "{prompts}");
    let resources = mcp.request("resources/list", json!({}))["result"].to_string();
    assert!(resources.contains("ove://skills/checked-skill") && !resources.contains("unchecked-skill"), "{resources}");

    let got = mcp.request("prompts/get", json!({"name": "checked-skill"}));
    let text = got["result"]["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(text.contains("(source: integration checked, third-party: checked Publisher)"), "{got}");

    let listed = mcp.request("tools/call", json!({"name": "list_skills", "arguments": {}}));
    let skills = listed["result"]["structuredContent"]["skills"].as_array().unwrap().clone();
    let entry = skills.iter().find(|s| s["id"] == "checked-skill").unwrap();
    assert_eq!(entry["source"], "integration checked, third-party: checked Publisher");
    assert!(!skills.iter().any(|s| s["id"] == "unchecked-skill" || s["id"] == "sleeping-skill"), "{listed}");

    let refused = mcp.request("tools/call", json!({"name": "read_skill", "arguments": {"id": "unchecked-skill"}}));
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    assert_eq!(refused["result"]["structuredContent"]["error"]["code"], "skill.invalid");
    assert!(refused.to_string().contains("not reviewed"), "{refused}");
    let off = mcp.request("resources/read", json!({"uri": "ove://skills/sleeping-skill"}));
    assert!(off["error"]["message"].as_str().unwrap().contains("`sleeping` is off"), "{off}");
}
