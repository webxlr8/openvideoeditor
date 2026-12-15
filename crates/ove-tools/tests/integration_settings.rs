//! The registry address setting (add-integrations-marketplace task 4.4): the skills catalog's address is copied in
//! once, a setting the person made wins, addresses are checked, and an older catalog still reads as skill-only
//! integrations.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_tools::integrations::{parse_index, settings};
use ove_tools::skills::SkillStore;
use ove_tools::skills::catalog::Settings as CatalogSettings;

const OLD: &str = "https://skills.example/catalog.json";

#[test]
fn the_skills_catalog_address_is_copied_in_once() {
    let d = tempfile::tempdir().unwrap();
    let config = d.path().join("config");
    let skills = SkillStore::of_library(&d.path().join("lib"));
    skills.save_settings(&CatalogSettings { catalog_url: OLD.into() }).unwrap();

    assert_eq!(settings::registry_setting(&config, None), None, "without the store nothing is migrated");
    assert_eq!(settings::registry_setting(&config, Some(&skills)).as_deref(), Some(OLD));
    assert!(settings::read(&config).catalog_migrated);
    assert_eq!(skills.settings().catalog_url, OLD, "Settings → Skills keeps its own address");

    // Once: clearing the setting later does not bring the old address back.
    settings::set_registry(&config, "").unwrap();
    assert_eq!(settings::registry_setting(&config, Some(&skills)), None);
}

#[test]
fn a_setting_the_person_made_wins_over_the_catalog() {
    let d = tempfile::tempdir().unwrap();
    let config = d.path().join("config");
    let skills = SkillStore::of_library(&d.path().join("lib"));
    skills.save_settings(&CatalogSettings { catalog_url: OLD.into() }).unwrap();
    settings::set_registry(&config, "https://mine.example/index/v1.json").unwrap();
    assert_eq!(
        settings::registry_setting(&config, Some(&skills)).as_deref(),
        Some("https://mine.example/index/v1.json")
    );
}

#[test]
fn addresses_are_checked_before_they_are_saved() {
    let d = tempfile::tempdir().unwrap();
    let config = d.path().join("config");
    for bad in ["http://registry.example/index.json", "ftp://x.example/i.json", "not an address"] {
        assert!(settings::set_registry(&config, bad).is_err(), "{bad} was accepted");
    }
    assert!(!config.join(settings::FILE).exists());
    settings::set_registry(&config, "  http://127.0.0.1:8080/index/v1.json ").unwrap();
    assert_eq!(settings::registry_setting(&config, None).as_deref(), Some("http://127.0.0.1:8080/index/v1.json"));
}

#[test]
fn an_older_catalog_reads_as_skill_only_integrations() {
    let sha = "a".repeat(64);
    let old = format!(
        r#"{{"skills": [{{"id": "tidy-cuts", "name": "Tidy cuts", "description": "Close gaps.", "path": "tidy/SKILL.md", "sha256": "{sha}"}}]}}"#
    );
    let r = parse_index(OLD, old.as_bytes()).unwrap();
    assert!(r.legacy);
    assert_eq!(r.entries.len(), 1);
    let e = &r.entries[0];
    assert_eq!(e.manifest.id, "tidy-cuts");
    assert!(e.manifest.server.is_none() && !e.reviewed);
    assert_eq!(e.skills[0].sha256, sha);
}
