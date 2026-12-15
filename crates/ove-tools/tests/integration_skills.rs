//! Integration skills as agents see them (add-integrations-marketplace task 3.6, security review 4): offered only
//! while the integration is installed and on, labelled third-party with the publisher, and to agents with a shell only
//! when the integration is reviewed. Settings (a store without a gate) still lists every skill.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::Path;

use ove_tools::integrations::IntegrationStore;
use ove_tools::skills::{AgentGate, Origin, SkillStore, agent_text, index_for, mcp_prompts, mcp_resources};
use serde_json::json;

const SKILL: &str = "---\nname: Find music\ndescription: Search the demo library for music.\n---\n\nUse `search`.\n";
const OWN: &str = "---\nname: Tidy cuts\ndescription: Close small gaps.\n---\n\nClose each gap.\n";

/// Writes the ledger `ove integrations install` leaves for `id` (no tool server).
fn install(store: &IntegrationStore, id: &str, enabled: bool, reviewed: bool) {
    let dir = store.dir(id);
    std::fs::create_dir_all(&dir).unwrap();
    let ledger = json!({
        "manifest": {"id": id, "name": "Demo", "version": "1.0.0", "description": "A demonstration.",
                     "publisher": {"name": "Example Studio"}, "licence": "MIT", "homepage": "https://example.com",
                     "skills": ["find-music"]},
        "manifestSha256": "0".repeat(64), "registry": "https://reg.example/index/v1.json", "installedMs": 1,
        "enabled": enabled, "reviewed": reviewed,
    });
    std::fs::write(dir.join("ledger.json"), serde_json::to_vec(&ledger).unwrap()).unwrap();
}

struct Fixture {
    _dir: tempfile::TempDir,
    skills: SkillStore,
    integrations: IntegrationStore,
}

fn fixture() -> Fixture {
    let d = tempfile::tempdir().unwrap();
    let skills = SkillStore::of_library(&d.path().join("lib"));
    let origin = Origin::Integration { id: "demo".into(), registry: "https://reg.example/index/v1.json".into() };
    skills.write("find-music", SKILL, origin, None).unwrap();
    skills.write("tidy-cuts", OWN, Origin::Local, None).unwrap();
    let integrations = IntegrationStore::in_config(&d.path().join("config"));
    Fixture { _dir: d, skills, integrations }
}

fn gated(f: &Fixture, reviewed_only: bool) -> SkillStore {
    f.skills.clone().for_agents(AgentGate { integrations: Some(f.integrations.clone()), reviewed_only })
}

fn offered(s: &SkillStore) -> Vec<String> {
    s.valid().into_iter().map(|k| k.id).filter(|id| !ove_tools::skills::is_builtin(id)).collect()
}

fn prompt_names(s: &SkillStore) -> Vec<String> {
    mcp_prompts(s)["prompts"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn an_integration_that_is_on_offers_its_skills_labelled_third_party() {
    let f = fixture();
    install(&f.integrations, "demo", true, false);
    let s = gated(&f, false);
    assert_eq!(offered(&s), ["find-music", "tidy-cuts"]);
    let skill = s.get("find-music").unwrap();
    assert_eq!(skill.source(), "integration demo, third-party: Example Studio");
    assert_eq!(skill.summary_json()["source"], "integration demo, third-party: Example Studio");
    assert!(
        agent_text(&skill).starts_with("Skill `find-music` (source: integration demo, third-party: Example Studio)")
    );
    assert!(index_for(&s).unwrap().contains("find-music"));
    // The person's own skills are unchanged.
    assert_eq!(s.get("tidy-cuts").unwrap().source(), "local");
}

#[test]
fn an_integration_that_is_off_or_gone_offers_nothing() {
    let f = fixture();
    install(&f.integrations, "demo", false, true);
    for s in [gated(&f, false), gated(&f, true)] {
        assert_eq!(offered(&s), ["tidy-cuts"]);
        let e = s.get("find-music").unwrap_err();
        assert_eq!(e.code, "skill.invalid");
        assert!(e.message.contains("`demo` is off"), "{}", e.message);
        assert!(!prompt_names(&s).contains(&"find-music".to_string()));
        assert!(!mcp_resources(&s).to_string().contains("ove://skills/find-music"));
        assert!(!index_for(&s).unwrap().contains("find-music"));
    }

    std::fs::remove_dir_all(f.integrations.dir("demo")).unwrap();
    let e = gated(&f, false).get("find-music").unwrap_err();
    assert!(e.message.contains("not installed"), "{}", e.message);
    let none = f.skills.clone().for_agents(AgentGate { integrations: None, reviewed_only: false });
    assert_eq!(offered(&none), ["tidy-cuts"]);
}

#[test]
fn agents_with_a_shell_get_only_reviewed_integrations_skills() {
    let f = fixture();
    install(&f.integrations, "demo", true, false);
    let shell = gated(&f, true);
    assert_eq!(offered(&shell), ["tidy-cuts"]);
    assert!(shell.get("find-music").unwrap_err().message.contains("not reviewed"));
    assert_eq!(offered(&gated(&f, false)), ["find-music", "tidy-cuts"], "the in-app assistant still gets them");

    install(&f.integrations, "demo", true, true);
    assert_eq!(offered(&gated(&f, true)), ["find-music", "tidy-cuts"]);
}

#[test]
fn settings_list_every_skill_without_a_gate() {
    let f = fixture();
    install(&f.integrations, "demo", false, false);
    assert!(f.skills.valid().iter().any(|k| k.id == "find-music"));
    let listed = gated(&f, true).list();
    let skill = listed.iter().find(|k| k.id == "find-music").unwrap();
    assert!(skill.invalid.as_deref().unwrap().contains("off"), "{skill:?}");
    assert!(Path::new(skill.path.as_ref().unwrap()).is_file(), "the file stays in the store");
}
