//! Settings → Integrations commands over a registry served from memory (task 4.1), and that opening the section
//! makes no request (task 4.4).

use std::collections::HashMap;
use std::sync::Mutex;

use ove_tools::Fail;
use ove_tools::integrations::secrets::SecretStore;
use ove_tools::integrations::{IntegrationStore, Registry, fetch_registry, settings};
use ove_tools::skills::catalog::Fetch;
use ove_tools::skills::{SkillStore, sha256_hex};
use serde_json::{Value, json};

use super::*;

const REG: &str = "https://reg.example/index/v1.json";
const SKILL: &str = "---\nname: Scoring a cut\ndescription: Pick music for a cut.\n---\n\nBody.\n";

#[derive(Default)]
struct FakeNet {
    files: Mutex<HashMap<String, Vec<u8>>>,
}

impl Fetch for FakeNet {
    fn get(&self, url: &str, _max: usize) -> Result<Vec<u8>, Fail> {
        self.files
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .ok_or_else(|| Fail::new("integrations.unreachable", format!("{url}: 404")))
    }
}

#[derive(Default)]
struct Secrets(Mutex<HashMap<String, String>>);

impl SecretStore for Secrets {
    fn set(&self, id: &str, env: &str, value: &str) -> Result<(), Fail> {
        self.0.lock().unwrap().insert(format!("{id}/{env}"), value.into());
        Ok(())
    }
    fn get(&self, id: &str, env: &str) -> Result<Option<String>, Fail> {
        Ok(self.0.lock().unwrap().get(&format!("{id}/{env}")).cloned())
    }
    fn delete(&self, id: &str, env: &str) -> Result<(), Fail> {
        self.0.lock().unwrap().remove(&format!("{id}/{env}"));
        Ok(())
    }
}

fn install_seen(e: &Env, reg: &Registry, id: &str, sha: &str, net: &FakeNet) -> Result<Installed, Fail> {
    plan_seen(reg, id, sha).and_then(|p| install_plan(&e.store, &e.skills, &p, false, net, &signed))
}

fn signed(_: &std::path::Path, _: &std::path::Path, _: Option<&str>) -> Result<(), Fail> {
    Ok(())
}

fn manifest(id: &str, version: &str, network: &[&str]) -> Value {
    json!({
        "id": id, "name": format!("{id} name"), "version": version, "description": "A demonstration.",
        "publisher": {"name": "Example"}, "licence": "MIT", "homepage": "https://example.com",
        "skills": ["skills/scoring/SKILL.md"],
        "permissions": {"network": network, "files": "none"},
        "secrets": [{"env": "DEMO_KEY", "label": "Demo key", "url": "https://example.com/key"}],
    })
}

/// A registry of skill-only integrations (`(manifest, reviewed)`) and revocations, served by `net`.
fn registry(net: &FakeNet, entries: &[(Value, bool)], revoked: Value) -> Registry {
    let mut list = Vec::new();
    for (m, reviewed) in entries {
        let id = m["id"].as_str().unwrap();
        let mbytes = serde_json::to_vec_pretty(m).unwrap();
        let mpath = format!("integrations/{id}/integration.json");
        let spath = format!("integrations/{id}/skills/scoring/SKILL.md");
        let mut files = net.files.lock().unwrap();
        files.insert(format!("https://reg.example/{mpath}"), mbytes.clone());
        files.insert(format!("https://reg.example/{spath}"), SKILL.into());
        list.push(json!({
            "manifest": m, "manifestPath": mpath, "manifestSha256": sha256_hex(&mbytes),
            "skills": [{"path": spath, "sha256": sha256_hex(SKILL.as_bytes())}], "reviewed": reviewed,
        }));
    }
    let index = json!({"format": 1, "integrations": list, "revoked": revoked});
    net.files.lock().unwrap().insert(REG.into(), serde_json::to_vec(&index).unwrap());
    fetch_registry(REG, net).unwrap()
}

struct Env {
    _dir: tempfile::TempDir,
    config: std::path::PathBuf,
    store: IntegrationStore,
    skills: SkillStore,
}

fn env() -> Env {
    let d = tempfile::tempdir().unwrap();
    let config = d.path().join("config");
    let store = IntegrationStore::in_config(&config);
    let skills = SkillStore::of_library(&d.path().join("lib"));
    Env { _dir: d, config, store, skills }
}

#[test]
fn opening_the_section_makes_no_request() {
    let e = env();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://127.0.0.1:{}/index/v1.json", listener.local_addr().unwrap().port());
    settings::set_registry(&e.config, &url).unwrap();
    let v = view(&e.store, &e.config, Some(&e.skills));
    assert_eq!(v.registry_setting, url);
    assert!(v.installed.is_empty());
    assert_eq!(v.agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["claude", "codex", "cursor"]);
    assert!(
        matches!(listener.accept(), Err(ref err) if err.kind() == std::io::ErrorKind::WouldBlock),
        "the view asked the registry"
    );
}

#[test]
fn install_what_was_seen_then_list_details_and_an_update_offer() {
    let e = env();
    let net = FakeNet::default();
    let reg =
        registry(&net, &[(manifest("zeta", "1.0.0", &[]), false), (manifest("alpha", "1.0.0", &[]), true)], json!([]));

    // Reviewed entries first.
    let list = registry_view(&e.store, &reg);
    assert_eq!(list.entries.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["alpha", "zeta"]);
    assert_eq!(list.entries[0].kind, "skills");

    let secrets = Secrets::default();
    let d = details(&e.store, &reg, "alpha", &secrets).unwrap();
    assert!(d.installed.is_none() && d.diff.is_none());
    assert_eq!(d.secrets.len(), 1);
    assert!(!d.secrets[0].set);

    // A hash other than the one shown is refused, and nothing is installed.
    let wrong = install_seen(&e, &reg, "alpha", &"0".repeat(64), &net);
    assert!(wrong.is_err());
    assert!(e.store.get("alpha").is_none());

    let sha = d.entry.manifest_sha256.clone();
    let i = install_seen(&e, &reg, "alpha", &sha, &net).unwrap();
    assert_eq!(installed_row(&i).skills.len(), 1);
    secrets.set("alpha", "DEMO_KEY", "value").unwrap();
    let d = details(&e.store, &reg, "alpha", &secrets).unwrap();
    assert!(d.secrets[0].set, "the details say the secret is set");
    assert!(d.installed.as_ref().unwrap().enabled);
    let list = registry_view(&e.store, &reg);
    assert_eq!(list.entries[0].installed_version.as_deref(), Some("1.0.0"));
    assert!(!list.entries[0].update_available);

    // The registry has a new version that reaches a new host: the offer lists it, and the update installs it.
    let reg2 = registry(&net, &[(manifest("alpha", "1.1.0", &["api.example.com"]), true)], json!([]));
    let d = details(&e.store, &reg2, "alpha", &secrets).unwrap();
    assert!(d.entry.update_available);
    let diff = d.diff.unwrap();
    assert_eq!(diff.from_version, "1.0.0");
    assert_eq!(diff.added_hosts, ["api.example.com"]);
    let i = install_seen(&e, &reg2, "alpha", &d.entry.manifest_sha256, &net).unwrap();
    assert_eq!(i.manifest.version, "1.1.0");
}

#[test]
fn a_revoked_integration_is_turned_off_when_the_list_is_fetched() {
    let e = env();
    let net = FakeNet::default();
    let reg = registry(&net, &[(manifest("alpha", "1.0.0", &[]), true)], json!([]));
    let sha = reg.entries[0].manifest_sha256.clone();
    install_seen(&e, &reg, "alpha", &sha, &net).unwrap();

    let reg = registry(&net, &[], json!([{"id": "alpha", "reason": "It sent files away."}]));
    let list = registry_view(&e.store, &reg);
    assert_eq!(list.revoked_now, ["alpha: It sent files away."]);
    let row = installed_row(&e.store.get("alpha").unwrap());
    assert!(!row.enabled);
    assert_eq!(row.revoked.as_deref(), Some("It sent files away."));
    assert!(registry_view(&e.store, &reg).revoked_now.is_empty(), "told once");
}
