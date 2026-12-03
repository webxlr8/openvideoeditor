//! Generation catalog settings, AI actions on clips, AI transitions and the generation spend ledger in the app
//! (change extend-ai-generation-actions). The work itself is in `ove-generate` and the `ove-tools` registry; this
//! module only exposes it to the window.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::{AppError, AppResult, ErrorCode};

fn config() -> AppResult<std::path::PathBuf> {
    ove_tools::session::config_dir()
        .ok_or_else(|| AppError::new(ErrorCode::Io, "The app has no configuration folder on this computer."))
}

fn now_ms() -> i64 {
    ove_core::Clock::now_ms(&ove_core::SystemClock)
}

/// Loads the verified cached catalog (no network), then refreshes it in the background when the person turned
/// refresh on and the last check is a day old.
pub fn init_catalog() {
    let dir = ove_tools::session::config_dir();
    ove_generate::catalog::init(dir.as_deref());
    if let Some(dir) = dir
        && ove_generate::catalog::remote::settings(&dir).refresh
    {
        let _ = std::thread::Builder::new().name("catalog-refresh".into()).spawn(move || {
            let r = ove_generate::catalog::remote::refresh(&dir, now_ms(), false);
            tracing::info!(status = %r.status, "generation catalog refresh: {}", r.message);
        });
    }
}

/// Settings → Generation → Model catalog.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogSettings {
    /// Check for a newer signed catalog at most once a day (off by default).
    pub refresh: bool,
    /// The catalog address; empty: the built-in one (none yet).
    pub url: String,
    /// A local signed catalog file instead.
    pub file: String,
    /// Extra trusted public keys (base64).
    pub trusted_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogView {
    pub settings: ModelCatalogSettings,
    /// The built-in address (empty until the owner decides where the catalog is hosted).
    pub default_url: String,
    /// How many release keys are compiled in (zero until the owner names the key holder).
    pub release_keys: u32,
    pub models: u32,
    pub price_as_of: String,
    /// ms since the epoch; 0: never.
    pub last_check_ms: f64,
    pub last_result: String,
    pub source: String,
}

fn view(dir: &std::path::Path) -> ModelCatalogView {
    let s = ove_generate::catalog::remote::settings(dir);
    let st = ove_generate::catalog::remote::state(dir);
    let c = ove_generate::catalog::current();
    ModelCatalogView {
        settings: ModelCatalogSettings { refresh: s.refresh, url: s.url, file: s.file, trusted_keys: s.trusted_keys },
        default_url: ove_generate::catalog::remote::DEFAULT_URL.into(),
        release_keys: ove_generate::catalog::remote::RELEASE_KEYS.len() as u32,
        models: c.models.len() as u32,
        price_as_of: c.price_as_of.clone(),
        last_check_ms: st.last_check_ms as f64,
        last_result: st.last_result,
        source: st.source,
    }
}

#[tauri::command]
#[specta::specta]
pub fn catalog_settings() -> AppResult<ModelCatalogView> {
    Ok(view(&config()?))
}

#[tauri::command]
#[specta::specta]
pub fn set_catalog_settings(settings: ModelCatalogSettings) -> AppResult<ModelCatalogView> {
    let dir = config()?;
    let s = ove_generate::catalog::remote::Settings {
        refresh: settings.refresh,
        url: settings.url.trim().to_string(),
        file: settings.file.trim().to_string(),
        trusted_keys: settings.trusted_keys.iter().map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect(),
    };
    ove_generate::catalog::remote::save_settings(&dir, &s).map_err(|e| AppError::new(ErrorCode::InvalidArgument, e))?;
    // A removed key may have signed the catalog in use: load again from what verifies now.
    ove_generate::catalog::reset();
    ove_generate::catalog::init(Some(&dir));
    Ok(view(&dir))
}

/// Checks for a newer catalog now (the person asked). Answers the result message.
#[tauri::command]
#[specta::specta]
pub async fn refresh_catalog() -> AppResult<String> {
    let dir = config()?;
    crate::worker::blocking("refresh_catalog", move || {
        Ok(ove_generate::catalog::remote::refresh(&dir, now_ms(), true).message)
    })
    .await
}
