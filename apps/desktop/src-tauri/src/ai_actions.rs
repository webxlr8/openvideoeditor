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

fn bad(m: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::InvalidArgument, m)
}

/// The AI actions for a clip of the open project, each available or with the reason it is not (JSON array).
#[tauri::command]
#[specta::specta]
pub fn clip_actions(state: tauri::State<'_, crate::AppState>, item_id: String) -> AppResult<String> {
    let g = crate::projects::lock(&state.projects.open)?;
    let p = g.as_ref().ok_or_else(|| bad("Open a project first."))?;
    let list = ove_generate::actions::available(p.doc(), &item_id).map_err(bad)?;
    Ok(serde_json::to_string(&list).unwrap_or_default())
}

/// The control method `generation_waiting`: an agent's request went over a budget and waits for the person. The
/// window refreshes its jobs (it lists the waiting ones with Confirm and Decline) and comes forward.
pub fn waiting_notice(
    app: &tauri::AppHandle,
    params: serde_json::Value,
) -> Result<serde_json::Value, ove_control::Refusal> {
    use tauri::Manager;
    use tauri_specta::Event;
    let bundle = params["bundle"].as_str().map(std::path::PathBuf::from).unwrap_or_default();
    let id = params["jobId"].as_str().unwrap_or_default();
    let job = ove_generate::job::load(&bundle, id)
        .ok_or_else(|| ove_control::Refusal::new("job.notFound", format!("no job {id}")))?;
    let _ = crate::generation::GenerationUpdated(serde_json::to_string(&job).unwrap_or_default()).emit(app);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    Ok(serde_json::json!({"shown": true}))
}

/// The person's answer to a job waiting over a budget: confirmed, its placeholder is placed (as the job's actor, so
/// an agent's undo covers it) and it starts; declined, it is cancelled. Answers the job as JSON.
#[tauri::command]
#[specta::specta]
pub fn answer_waiting_generation(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    g: tauri::State<'_, crate::generation::Generation>,
    id: String,
    approve: bool,
) -> AppResult<String> {
    use tauri_specta::Event;
    let bundle = {
        let guard = crate::projects::lock(&state.projects.open)?;
        guard.as_ref().ok_or_else(|| bad("Open a project first."))?.bundle().to_path_buf()
    };
    let now = now_ms();
    if !approve {
        let job = ove_generate::job::decline(&bundle, &id, now).map_err(|e| bad(e.to_string()))?;
        tracing::info!(job = %id, "over-budget generation declined");
        let text = serde_json::to_string(&job).unwrap_or_default();
        let _ = crate::generation::GenerationUpdated(text.clone()).emit(&app);
        return Ok(text);
    }
    let waiting = ove_generate::job::load(&bundle, &id).ok_or_else(|| bad(format!("No job {id}.")))?;
    if waiting.awaiting.is_none() {
        return Err(bad("That job is not waiting for confirmation."));
    }
    // A voice clone asked for from the command line: the person's confirmation here runs it (in the background).
    if let Some(a) = waiting.request.action.clone().filter(|a| a.kind == "voiceclone") {
        let (key, _) = g.keys().get(ove_generate::Provider::ElevenLabs).ok_or_else(|| {
            AppError::new(ErrorCode::Unsupported, "Add your ElevenLabs API key in Settings → API keys first.")
        })?;
        let doc = {
            let guard = crate::projects::lock(&state.projects.open)?;
            guard.as_ref().ok_or_else(|| bad("Open a project first."))?.doc().clone()
        };
        let job = ove_generate::job::confirm(&bundle, &id, now).map_err(|e| bad(e.to_string()))?;
        let name = waiting.request.name.clone().unwrap_or_else(|| "Cloned voice".into());
        let (app2, actor) = (app.clone(), waiting.actor.clone());
        crate::worker::spawn_contained(&format!("voice-clone-{id}"), move || {
            let prep = ove_tools::tools::ai_prep::preparer();
            let res = ove_generate::actions::voice_clone(
                &bundle,
                &doc,
                &a,
                &name,
                &key,
                prep.as_ref(),
                actor,
                Some(&id),
                now_ms(),
            );
            if let Err(e) = &res {
                tracing::warn!(job = %id, "voice clone failed: {}", e.message);
            }
            if let Some(j) = ove_generate::job::load(&bundle, &id) {
                let _ = crate::generation::GenerationUpdated(serde_json::to_string(&j).unwrap_or_default()).emit(&app2);
            }
        })
        .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        return Ok(serde_json::to_string(&job).unwrap_or_default());
    }
    let model = ove_generate::catalog::find(Some(&waiting.model), waiting.kind).map_err(bad)?;
    if g.keys().get(model.provider).is_none() {
        return Err(AppError::new(
            ErrorCode::Unsupported,
            format!("Add your {} API key in Settings → API keys first.", model.provider.label()),
        ));
    }
    {
        let mut guard = crate::projects::lock(&state.projects.open)?;
        let p = guard.as_mut().ok_or_else(|| bad("Open a project first."))?;
        let item_id = waiting.item_id.clone().unwrap_or_else(|| format!("i_gen_{now:x}"));
        let plan = ove_generate::place::plan_job(p.doc(), waiting.kind, &waiting.request, &item_id).map_err(bad)?;
        let source =
            if waiting.actor.is_some() { ove_core::revision::Source::Agent } else { ove_core::revision::Source::Gui };
        if !plan.ops.is_empty() {
            p.apply_as(
                plan.ops.clone(),
                source,
                Some(format!("generate {}: placeholder", plan.kind.as_str())),
                waiting.actor.clone(),
            )?;
        }
        crate::projects::emit(&app, Some(p));
    }
    let job = ove_generate::job::confirm(&bundle, &id, now).map_err(|e| bad(e.to_string()))?;
    tracing::info!(job = %id, "over-budget generation confirmed by the person");
    let text = serde_json::to_string(&job).unwrap_or_default();
    let _ = crate::generation::GenerationUpdated(text.clone()).emit(&app);
    crate::generation::spawn_job(&app, bundle, job, g.keys())
        .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
    Ok(text)
}

/// The open project's generation spend: the ledger (estimates and outcomes of its jobs), the totals, the project's
/// budget and each provider's usage page (JSON).
#[tauri::command]
#[specta::specta]
pub fn generation_ledger(state: tauri::State<'_, crate::AppState>) -> AppResult<String> {
    use ove_generate::spend::ledger;
    let g = crate::projects::lock(&state.projects.open)?;
    let Some(p) = g.as_ref() else {
        return Ok(serde_json::json!({"project": null, "entries": []}).to_string());
    };
    let entries = ledger::entries(p.bundle());
    let (spent, not_billed) = ledger::totals(&entries);
    let usage: Vec<serde_json::Value> = ove_generate::Provider::ALL
        .iter()
        .filter(|x| **x != ove_generate::Provider::Pexels)
        .map(|x| serde_json::json!({"provider": x.label(), "url": x.usage_url()}))
        .collect();
    Ok(serde_json::json!({
        "project": p.doc().project.name,
        "projectId": p.doc().project.id,
        "entries": entries,
        "spentUsd": spent,
        "notBilledUsd": not_billed,
        "budgetUsd": ledger::project_budget(ove_tools::session::config_dir().as_deref(), &p.doc().project.id),
        "sessionCapUsd": ove_tools::session::spend_cap_usd(ove_tools::session::config_dir().as_deref()),
        "usage": usage,
    })
    .to_string())
}

/// Sets (or with `None` removes) the open project's generation budget. Returns it as saved.
#[tauri::command]
#[specta::specta]
pub fn set_project_budget(state: tauri::State<'_, crate::AppState>, usd: Option<f64>) -> AppResult<Option<f64>> {
    let id = {
        let g = crate::projects::lock(&state.projects.open)?;
        g.as_ref().ok_or_else(|| bad("Open a project first."))?.doc().project.id.clone()
    };
    ove_generate::spend::ledger::set_project_budget(&config()?, &id, usd).map_err(bad)
}

/// Clones the voice of a clip of the open project (the person's consent is required). Answers the new voice (JSON).
#[tauri::command]
#[specta::specta]
pub async fn clone_voice_from_clip(
    app: tauri::AppHandle,
    item_id: String,
    name: String,
    consent: bool,
) -> AppResult<String> {
    use tauri::Manager;
    let a = ove_generate::actions::ActionRequest { kind: "voiceclone".into(), item_id, consent, ..Default::default() };
    ove_generate::actions::check_consent(&a).map_err(|e| bad(e.message))?;
    let (bundle, doc) = {
        let state = app.state::<crate::AppState>();
        let g = crate::projects::lock(&state.projects.open)?;
        let p = g.as_ref().ok_or_else(|| bad("Open a project first."))?;
        (p.bundle().to_path_buf(), p.doc().clone())
    };
    let keys = app.state::<crate::generation::Generation>().keys();
    crate::worker::blocking("clone_voice_from_clip", move || {
        let (key, _) = keys.get(ove_generate::Provider::ElevenLabs).ok_or_else(|| {
            AppError::new(ErrorCode::Unsupported, "Add your ElevenLabs API key in Settings → API keys first.")
        })?;
        let prep = ove_tools::tools::ai_prep::preparer();
        let v = ove_generate::actions::voice_clone(&bundle, &doc, &a, &name, &key, prep.as_ref(), None, None, now_ms())
            .map_err(|e| bad(e.message))?;
        Ok(serde_json::to_string(&v).unwrap_or_default())
    })
    .await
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
