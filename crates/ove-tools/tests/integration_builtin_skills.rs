//! An integration's skill that is a copy of one the app ships (the registry's starter pack) is not written again, so
//! it does not show twice; its other skills install as usual.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::collections::HashMap;

use ove_tools::Fail;
use ove_tools::integrations::{IntegrationStore, fetch_registry, install, plan};
use ove_tools::skills::catalog::Fetch;
use ove_tools::skills::{SkillStore, builtins, sha256_hex};
use serde_json::json;

const REG: &str = "https://reg.example/index/v1.json";
const OWN: &str = "---\nname: Pacing\ndescription: Keep cuts moving.\n---\n\nTrim pauses.\n";

struct Files(HashMap<String, Vec<u8>>);

impl Fetch for Files {
    fn get(&self, url: &str, _max: usize) -> Result<Vec<u8>, Fail> {
        self.0.get(url).cloned().ok_or_else(|| Fail::new("integrations.unreachable", format!("{url}: 404")))
    }
}

fn signed(_: &std::path::Path, _: &std::path::Path, _: Option<&str>) -> Result<(), Fail> {
    Ok(())
}

#[test]
fn a_copy_of_a_builtin_skill_is_not_installed_twice() {
    let builtin = builtins().into_iter().find(|s| s.id == "caption-styling").unwrap();
    let skills = [("caption-styling", builtin.text.clone()), ("pacing", OWN.to_string())];
    let manifest = json!({
        "id": "starter", "name": "Starter", "version": "1.0.0", "description": "Playbooks.",
        "publisher": {"name": "Example"}, "licence": "MIT", "homepage": "https://example.com",
        "skills": skills.iter().map(|(n, _)| format!("skills/{n}/SKILL.md")).collect::<Vec<_>>(),
    });
    let mbytes = serde_json::to_vec_pretty(&manifest).unwrap();
    let mut files = HashMap::new();
    files.insert("https://reg.example/integrations/starter/integration.json".to_string(), mbytes.clone());
    let mut pins = Vec::new();
    for (n, text) in &skills {
        let path = format!("integrations/starter/skills/{n}/SKILL.md");
        files.insert(format!("https://reg.example/{path}"), text.as_bytes().to_vec());
        pins.push(json!({"path": path, "sha256": sha256_hex(text.as_bytes())}));
    }
    let index = json!({"format": 1, "revoked": [], "integrations": [{
        "manifest": manifest, "manifestPath": "integrations/starter/integration.json",
        "manifestSha256": sha256_hex(&mbytes), "skills": pins, "reviewed": true,
    }]});
    files.insert(REG.to_string(), serde_json::to_vec(&index).unwrap());
    let net = Files(files);

    let d = tempfile::tempdir().unwrap();
    let store = IntegrationStore::new(d.path().join("integrations"));
    let skill_store = SkillStore::of_library(&d.path().join("lib"));
    let reg = fetch_registry(REG, &net).unwrap();
    let p = plan(&reg, "starter", &reg.entries[0].manifest_sha256, None).unwrap();
    let i = install(&store, &skill_store, &p, false, &net, &signed, 1).unwrap();

    let ids: Vec<&str> = i.skills.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["pacing"], "the built-in copy was written again");
    let listed: Vec<String> = skill_store.list().into_iter().map(|s| s.id).collect();
    assert_eq!(listed.iter().filter(|id| id.starts_with("caption-styling")).count(), 1, "{listed:?}");
}
