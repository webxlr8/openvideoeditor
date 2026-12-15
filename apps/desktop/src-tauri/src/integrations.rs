//! Settings → Integrations (add-integrations-marketplace task 4.1): the installed integrations, the registry's list and
//! details, install and update of exactly what the person saw, remove, on/off, "Don't ask", secrets, giving installed
//! agents the tools, and the registry address. The registry is fetched only when the person opens or refreshes the
//! list or a details page, never at start (design D3). Secrets go to the keychain; the UI learns only whether each is
//! set.

use std::path::PathBuf;

use ove_tools::integrations::secrets::{Keychain, SecretStore};
use ove_tools::integrations::{self as integ, Entry, Installed, IntegrationStore, Net, Registry};
use ove_tools::skills::SkillStore;
use ove_tools::skills::catalog::Fetch;
use serde::Serialize;
use specta::Type;
use tauri::AppHandle;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::worker;

/// A secret an integration declares, and whether it is set (never its value).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretRow {
    pub env: String,
    pub label: String,
    pub url: String,
    pub set: bool,
}

/// An installed integration.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstalledRow {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub publisher: String,
    pub reviewed: bool,
    pub enabled: bool,
    pub dont_ask: bool,
    /// The registry's reason, when it revoked the integration.
    pub revoked: Option<String>,
    /// Its tool server is installed (not skills only).
    pub has_server: bool,
    pub skills: Vec<String>,
    pub tools: Vec<String>,
    pub asks_always: Vec<String>,
    /// The agents its tools were added to.
    pub connected: Vec<String>,
    pub registry: String,
}

/// One registry entry as the list shows it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EntryRow {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub publisher: String,
    pub publisher_url: Option<String>,
    pub homepage: String,
    pub licence: String,
    pub reviewed: bool,
    /// `skills`, `tools` or `skillsAndTools`.
    pub kind: String,
    pub manifest_sha256: String,
    /// The installed version, when installed.
    pub installed_version: Option<String>,
    /// Installed, and the registry has another manifest.
    pub update_available: bool,
}

/// An installed agent the tools can be given to.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentRow {
    pub id: String,
    pub name: String,
    pub available: bool,
}

/// What Settings → Integrations shows without asking the registry.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationsView {
    /// The address the list is fetched from.
    pub registry_url: String,
    /// The address the person set; empty: the public registry.
    pub registry_setting: String,
    pub default_registry: String,
    pub installed: Vec<InstalledRow>,
    pub node_found: bool,
    pub agents: Vec<AgentRow>,
}

/// The registry's list, fetched on the person's request.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegistryView {
    pub url: String,
    /// Reviewed entries first, then by id.
    pub entries: Vec<EntryRow>,
    /// Entries the app cannot use, with the reason.
    pub skipped: Vec<String>,
    /// Installed integrations the registry revoked just now, turned off: `<id>: <reason>`.
    pub revoked_now: Vec<String>,
    /// An older skills catalog: its entries are skills only.
    pub legacy: bool,
}

/// What changed in an update, for the offer.
#[derive(Debug, Clone, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiffView {
    pub from_version: String,
    pub added_hosts: Vec<String>,
    pub removed_hosts: Vec<String>,
    /// `[before, after]` when the file access changed.
    pub files: Option<(String, String)>,
    pub added_secrets: Vec<String>,
    pub added_tools: Vec<String>,
    pub removed_tools: Vec<String>,
    pub server_changed: bool,
}

/// An integration's details, for the person to read before installing or updating.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DetailsView {
    pub entry: EntryRow,
    pub skills: Vec<String>,
    pub tools: Vec<String>,
    pub asks_always: Vec<String>,
    pub network: Vec<String>,
    /// `none`, `own` (its output folder) or `any`.
    pub files: String,
    pub secrets: Vec<SecretRow>,
    /// How its tool server runs (`node`, `download`), when it has one.
    pub server_kind: Option<String>,
    /// Why the tool server cannot be installed here (no Node.js, no download for this computer); skills still can.
    pub server_unavailable: Option<String>,
    pub installed: Option<InstalledRow>,
    /// Set when installed and the registry has another manifest.
    pub diff: Option<DiffView>,
}

/// What removing did.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoveOutcome {
    pub removed_skills: Vec<String>,
    /// Skills the person edited, kept as their own.
    pub kept_skills: Vec<String>,
    /// Agents the tools could not be removed from: `<agent>: <reason>`.
    pub not_disconnected: Vec<String>,
}

fn fail(f: ove_tools::Fail) -> AppError {
    let code = match f.code.as_str() {
        "integrations.unknown" | "integrations.notInstalled" => ErrorCode::NotFound,
        "integrations.io" | "integrations.unreachable" | "integrations.keychain" | "integrations.tooLarge" => {
            ErrorCode::Io
        }
        "integrations.tampered" | "integrations.archive" | "integrations.unsigned" | "integrations.index" => {
            ErrorCode::Corrupt
        }
        "integrations.newerFormat" | "integrations.serverUnavailable" => ErrorCode::Unsupported,
        _ => ErrorCode::InvalidArgument,
    };
    AppError::new(code, integ::shown(&f.message))
}

fn config() -> AppResult<PathBuf> {
    ove_tools::session::config_dir()
        .ok_or_else(|| AppError::new(ErrorCode::Io, "The app's configuration folder was not found."))
}

fn store() -> AppResult<IntegrationStore> {
    Ok(IntegrationStore::in_config(&config()?))
}

fn skills(app: &AppHandle) -> AppResult<SkillStore> {
    crate::assistant::skill_store(app).ok_or_else(|| {
        AppError::new(ErrorCode::Io, "The library folder could not be opened, so integrations cannot install skills.")
    })
}

/// The registry address in use (the setting, with the skills catalog's address copied in once).
fn registry_url(config: &std::path::Path, skills: Option<&SkillStore>) -> (String, String) {
    let setting = integ::settings::registry_setting(config, skills);
    (integ::registry_url(setting.as_deref()), setting.unwrap_or_default())
}

fn kind(e: &Entry) -> &'static str {
    match (e.manifest.skills.is_empty(), e.manifest.server.is_some()) {
        (false, true) => "skillsAndTools",
        (true, true) => "tools",
        _ => "skills",
    }
}

pub fn installed_row(i: &Installed) -> InstalledRow {
    let m = &i.manifest;
    InstalledRow {
        id: m.id.clone(),
        name: m.name.clone(),
        version: m.version.clone(),
        description: m.description.clone(),
        publisher: m.publisher.name.clone(),
        reviewed: i.reviewed,
        enabled: i.enabled,
        dont_ask: i.dont_ask,
        revoked: i.revoked.clone(),
        has_server: i.server_bin.is_some(),
        skills: i.skills.iter().map(|(id, _)| id.clone()).collect(),
        tools: m.server.as_ref().map(|s| s.tools.clone()).unwrap_or_default(),
        asks_always: m.server.as_ref().map(|s| s.asks_always.clone()).unwrap_or_default(),
        connected: i.connected.clone(),
        registry: i.registry.clone(),
    }
}

pub fn entry_row(e: &Entry, installed: Option<&Installed>) -> EntryRow {
    let m = &e.manifest;
    EntryRow {
        id: m.id.clone(),
        name: m.name.clone(),
        version: m.version.clone(),
        description: m.description.clone(),
        publisher: m.publisher.name.clone(),
        publisher_url: m.publisher.url.clone(),
        homepage: m.homepage.clone(),
        licence: m.licence.clone(),
        reviewed: e.reviewed,
        kind: kind(e).into(),
        manifest_sha256: e.manifest_sha256.clone(),
        installed_version: installed.map(|i| i.manifest.version.clone()),
        update_available: installed
            .is_some_and(|i| !e.manifest_sha256.is_empty() && i.manifest_sha256 != e.manifest_sha256),
    }
}

fn agents() -> Vec<AgentRow> {
    let env = ove_agents::clients::ClientEnv::from_process();
    ove_agents::integrations::AGENTS
        .iter()
        .map(|&id| AgentRow {
            id: id.into(),
            name: match id {
                "claude" => "Claude Code",
                "codex" => "Codex",
                _ => "Cursor",
            }
            .into(),
            available: if id == "cursor" {
                env.config_file("cursor").is_some()
            } else {
                ove_agents::integrations::program(id).is_some()
            },
        })
        .collect()
}

/// The view without any request: installed integrations, the address, Node.js and the agents.
pub fn view(store: &IntegrationStore, config: &std::path::Path, skills: Option<&SkillStore>) -> IntegrationsView {
    let (registry_url, registry_setting) = registry_url(config, skills);
    IntegrationsView {
        registry_url,
        registry_setting,
        default_registry: integ::DEFAULT_REGISTRY.into(),
        installed: store.list().iter().map(installed_row).collect(),
        node_found: integ::find_node().is_some(),
        agents: agents(),
    }
}

/// The registry's list (one request), with revocations applied to installed integrations.
pub fn registry_view(store: &IntegrationStore, reg: &Registry) -> RegistryView {
    let revoked_now =
        integ::apply_revocations(store, reg).into_iter().map(|(id, why)| format!("{id}: {why}")).collect();
    let installed = store.list();
    let mut entries: Vec<&Entry> = reg.entries.iter().collect();
    entries.sort_by_key(|e| (!e.reviewed, e.manifest.id.clone()));
    RegistryView {
        url: reg.url.clone(),
        entries: entries
            .into_iter()
            .map(|e| entry_row(e, installed.iter().find(|i| i.manifest.id == e.manifest.id)))
            .collect(),
        skipped: reg.skipped.clone(),
        revoked_now,
        legacy: reg.legacy,
    }
}

/// One entry's details; `secrets` tells which declared secrets are set (read only for installed integrations).
pub fn details(
    store: &IntegrationStore,
    reg: &Registry,
    id: &str,
    secrets: &dyn SecretStore,
) -> Result<DetailsView, ove_tools::Fail> {
    let e = reg.entry(id).ok_or_else(|| {
        ove_tools::Fail::new("integrations.unknown", format!("the registry has no integration `{id}`"))
    })?;
    let m = &e.manifest;
    let installed = store.get(id);
    let envs: Vec<String> = m.secrets.iter().map(|s| s.env.clone()).collect();
    let set = if installed.is_some() {
        integ::secrets::status(secrets, id, &envs)
    } else {
        envs.iter().map(|e| (e.clone(), false)).collect()
    };
    let plan = integ::plan(reg, id, &e.manifest_sha256, integ::find_node().as_deref());
    let perms = m.permissions.clone().unwrap_or(integ::Permissions { network: vec![], files: "none".into() });
    Ok(DetailsView {
        entry: entry_row(e, installed.as_ref()),
        skills: m.skills.clone(),
        tools: m.server.as_ref().map(|s| s.tools.clone()).unwrap_or_default(),
        asks_always: m.server.as_ref().map(|s| s.asks_always.clone()).unwrap_or_default(),
        network: perms.network,
        files: perms.files,
        secrets: m
            .secrets
            .iter()
            .map(|s| SecretRow {
                env: s.env.clone(),
                label: s.label.clone(),
                url: s.url.clone(),
                set: set.iter().any(|(env, on)| env == &s.env && *on),
            })
            .collect(),
        server_kind: m.server.as_ref().map(|s| if s.node.is_some() { "node" } else { "download" }.to_string()),
        server_unavailable: match plan {
            Ok(p) => p.server_unavailable,
            Err(f) => Some(f.message),
        },
        diff: installed.as_ref().filter(|i| i.manifest_sha256 != e.manifest_sha256).map(|i| {
            let d = integ::diff(&i.manifest, m);
            DiffView {
                from_version: i.manifest.version.clone(),
                added_hosts: d.added_hosts,
                removed_hosts: d.removed_hosts,
                files: d.files,
                added_secrets: d.added_secrets,
                added_tools: d.added_tools,
                removed_tools: d.removed_tools,
                server_changed: d.server_changed,
            }
        }),
        installed: installed.as_ref().map(installed_row),
    })
}

/// The install plan for the manifest the person saw: `sha256` is the hash the details showed, so a registry that
/// changed since is refused.
pub fn plan_seen(reg: &Registry, id: &str, sha256: &str) -> Result<integ::Plan, ove_tools::Fail> {
    integ::plan(reg, id, sha256, integ::find_node().as_deref())
}

/// Installs `plan`, or updates to it when the integration is installed.
pub fn install_plan(
    store: &IntegrationStore,
    skills: &SkillStore,
    plan: &integ::Plan,
    skills_only: bool,
    net: &dyn Fetch,
    check: integ::SignatureCheck,
) -> Result<Installed, ove_tools::Fail> {
    let now = ove_core::Clock::now_ms(&ove_core::SystemClock) as u64;
    if store.get(&plan.entry.manifest.id).is_some() {
        integ::update(store, skills, plan, skills_only, net, check, now)
    } else {
        integ::install(store, skills, plan, skills_only, net, check, now)
    }
}

fn fetch(app: &AppHandle) -> AppResult<(IntegrationStore, Registry)> {
    let st = store()?;
    let (url, _) = registry_url(&config()?, crate::assistant::skill_store(app).as_ref());
    let reg = integ::fetch_registry(&url, &Net).map_err(fail)?;
    Ok((st, reg))
}

/// Installed integrations, the registry address, Node.js and the agents. Makes no request.
#[tauri::command]
#[specta::specta]
pub async fn integrations_view(app: AppHandle) -> AppResult<IntegrationsView> {
    worker::blocking("integrations_view", move || {
        Ok(view(&store()?, &config()?, crate::assistant::skill_store(&app).as_ref()))
    })
    .await
}

/// Fetches the registry's list (the person opened or refreshed it).
#[tauri::command]
#[specta::specta]
pub async fn integrations_registry(app: AppHandle) -> AppResult<RegistryView> {
    worker::blocking("integrations_registry", move || {
        let (st, reg) = fetch(&app)?;
        Ok(registry_view(&st, &reg))
    })
    .await
}

/// One integration's details from the registry, for the install confirmation or the update offer.
#[tauri::command]
#[specta::specta]
pub async fn integration_details(app: AppHandle, id: String) -> AppResult<DetailsView> {
    worker::blocking("integration_details", move || {
        let (st, reg) = fetch(&app)?;
        details(&st, &reg, &id, &Keychain).map_err(fail)
    })
    .await
}

/// Installs or updates an integration the person confirmed; refused when the registry changed since they saw it.
#[tauri::command]
#[specta::specta]
pub async fn integration_install(
    app: AppHandle,
    id: String,
    sha256: String,
    skills_only: bool,
) -> AppResult<InstalledRow> {
    worker::blocking("integration_install", move || {
        let (st, reg) = fetch(&app)?;
        let sk = skills(&app)?;
        plan_seen(&reg, &id, &sha256)
            .and_then(|p| install_plan(&st, &sk, &p, skills_only, &Net, &integ::check_signature))
            .map(|i| installed_row(&i))
            .map_err(fail)
    })
    .await
}

/// Removes an integration: from the agents it was added to, its files, secrets and the skills not edited.
#[tauri::command]
#[specta::specta]
pub async fn integration_remove(app: AppHandle, id: String) -> AppResult<RemoveOutcome> {
    worker::blocking("integration_remove", move || {
        let st = store()?;
        let i = st.get(&id).ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("{id} is not installed.")))?;
        let not_disconnected = ove_agents::integrations::disconnect_all(&i.connected, &id);
        let r = integ::remove(&st, &skills(&app)?, &Keychain, &id).map_err(fail)?;
        Ok(RemoveOutcome { removed_skills: r.removed_skills, kept_skills: r.kept_skills, not_disconnected })
    })
    .await
}

/// Turns an integration on or off (a revoked one stays off).
#[tauri::command]
#[specta::specta]
pub async fn integration_set_enabled(id: String, on: bool) -> AppResult<InstalledRow> {
    worker::blocking("integration_set_enabled", move || {
        integ::set_enabled(&store()?, &id, on).map(|i| installed_row(&i)).map_err(fail)
    })
    .await
}

/// The "Don't ask" switch (refused for unreviewed integrations).
#[tauri::command]
#[specta::specta]
pub async fn integration_set_dont_ask(id: String, on: bool) -> AppResult<InstalledRow> {
    worker::blocking("integration_set_dont_ask", move || {
        integ::set_dont_ask(&store()?, &id, on).map(|i| installed_row(&i)).map_err(fail)
    })
    .await
}

/// Stores a secret the integration declares in the keychain; an empty value removes it. The value is never logged.
#[tauri::command]
#[specta::specta]
pub async fn integration_set_secret(id: String, env: String, value: String) -> AppResult<()> {
    worker::blocking("integration_set_secret", move || {
        let i =
            store()?.get(&id).ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("{id} is not installed.")))?;
        if !i.manifest.secrets.iter().any(|s| s.env == env) {
            return Err(AppError::new(ErrorCode::InvalidArgument, format!("{id} declares no secret {env}.")));
        }
        if value.trim().is_empty() { Keychain.delete(&id, &env) } else { Keychain.set(&id, &env, &value) }.map_err(fail)
    })
    .await
}

/// Gives an installed agent the integration's tools (its configuration runs `ove integrations serve <id>`), or
/// takes them away.
#[tauri::command]
#[specta::specta]
pub async fn integration_connect(id: String, agent: String, on: bool) -> AppResult<InstalledRow> {
    worker::blocking("integration_connect", move || {
        if !ove_agents::integrations::AGENTS.contains(&agent.as_str()) {
            return Err(AppError::new(ErrorCode::InvalidArgument, format!("{agent} cannot be given integrations.")));
        }
        let st = store()?;
        let i = st.get(&id).ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("{id} is not installed.")))?;
        let env = ove_agents::clients::ClientEnv::from_process();
        let limits = ove_agents::Limits::default();
        let program = ove_agents::integrations::program(&agent);
        if on {
            if !i.runnable() {
                return Err(AppError::new(
                    ErrorCode::InvalidArgument,
                    format!("{id} has no tool server that can run (off, revoked or skills only)."),
                ));
            }
            let ove = crate::agents::ove_program(&ove_agents::Env::from_process());
            ove_agents::integrations::connect(&agent, program.as_deref(), &env, &ove, &id, &limits)
        } else {
            ove_agents::integrations::disconnect(&agent, program.as_deref(), &env, &id, &limits).map(|_| ())
        }
        .map_err(|e| AppError::new(ErrorCode::Io, e))?;
        integ::set_connected(&st, &id, &agent, on).map(|i| installed_row(&i)).map_err(fail)
    })
    .await
}

/// Sets the registry address (https, http to this computer, or file://); empty: the public registry. Fetches nothing.
#[tauri::command]
#[specta::specta]
pub async fn integrations_set_registry(url: String) -> AppResult<()> {
    worker::blocking("integrations_set_registry", move || integ::settings::set_registry(&config()?, &url).map_err(fail))
        .await
}

#[cfg(test)]
mod tests;
