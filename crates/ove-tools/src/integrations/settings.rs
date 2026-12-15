//! The registry address setting (add-integrations-marketplace design D11, task 4.4): `<config>/integrations.json`,
//! shared by the app and `ove`. The skill store's catalog address (`<library>/.skills/settings.json`) is copied in once,
//! the first time the setting is read with that store. Reading the setting never makes a request.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::check_registry_url;
use crate::fail::Fail;
use crate::skills::SkillStore;

/// The settings file in the configuration folder.
pub const FILE: &str = "integrations.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// The registry address the person set; empty: the public registry.
    #[serde(default)]
    pub registry: String,
    /// The skills catalog address was looked at (and moved here when there was one).
    #[serde(default)]
    pub catalog_migrated: bool,
}

pub fn read(config: &Path) -> Settings {
    std::fs::read(config.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(config: &Path, s: &Settings) -> Result<(), Fail> {
    std::fs::create_dir_all(config).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
    super::write_json(&config.join(FILE), s)
}

/// The registry address the person set (`None`: the public registry). With `skills`, the skills catalog's address is
/// copied in once: it becomes the setting when none was set (Settings → Skills keeps its own copy).
pub fn registry_setting(config: &Path, skills: Option<&SkillStore>) -> Option<String> {
    let mut s = read(config);
    if !s.catalog_migrated
        && let Some(store) = skills
    {
        let old = store.settings().catalog_url.trim().to_string();
        if s.registry.is_empty() && !old.is_empty() {
            s.registry = old;
        }
        s.catalog_migrated = true;
        if let Err(e) = write(config, &s) {
            tracing::warn!(error = %e.message, "the registry setting could not be saved");
        }
    }
    Some(s.registry).filter(|r| !r.trim().is_empty())
}

/// Sets the registry address (checked: https, http to this computer, or file://); empty clears it. Fetches nothing.
pub fn set_registry(config: &Path, url: &str) -> Result<(), Fail> {
    let url = url.trim();
    if !url.is_empty() {
        check_registry_url(url)?;
    }
    let mut s = read(config);
    s.registry = url.to_string();
    s.catalog_migrated = true;
    write(config, &s)
}
