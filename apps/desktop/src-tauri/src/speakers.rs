//! The Speakers section of the Audio panel (add-speakers-and-caption-tools 1.6): the project's speakers with where
//! each one talks in each media file (for the waveform tint), and the actions — identify, rename, recolour, merge,
//! split — through the same registry tools agents use, as the person (source gui). Each action is one revision.

use serde_json::{Map, Value, json};
use tauri::AppHandle;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::projects::{ProjectView, lock, serial};

/// The tools the section may run.
const TOOLS: &[&str] = &["identify_speakers", "update_speaker", "merge_speakers", "split_speaker"];

/// The speakers, where each talks per media (source seconds), the files not identified yet, and whether the speaker
/// model and the runtime are installed (with the download size, host and licence for the consent prompt).
#[tauri::command]
#[specta::specta]
pub async fn speakers_view(app: AppHandle) -> AppResult<String> {
    serial(&app, "speakers_view", move |_app, state| {
        let g = lock(&state.projects.open)?;
        let p = g.as_ref().ok_or_else(|| AppError::new(ErrorCode::NotFound, "No project is open."))?;
        let doc = p.doc();
        let list = ove_tools::tools::speakers::speakers(doc);
        let mut media = Map::new();
        for id in doc.project.media.keys() {
            let identified = ove_tools::tools::speakers::speaker_map(doc, id).is_some();
            let ranges: Vec<Value> = ove_tools::tools::speakers::ranges(p.bundle(), doc, id)
                .into_iter()
                .map(|(a, b, s)| json!([a as f64 / 1e6, b as f64 / 1e6, s]))
                .collect();
            media.insert(id.clone(), json!({"identified": identified, "ranges": ranges}));
        }
        let store = ove_tools::tools::models::open_store().ok();
        let manifest = ove_models::manifest::speaker_manifest();
        let installed = store.as_ref().is_some_and(|s| s.is_installed(ove_models::manifest::SPEAKER_ID));
        let runtime = store.as_ref().is_some_and(|s| ove_models::runtime::installed_library(s).is_some())
            || ove_models::runtime::library_from_env().is_some();
        let v = json!({
            "rev": p.rev(),
            "speakers": list.iter().map(|s| json!({"id": s.id, "name": s.name, "color": s.color})).collect::<Vec<_>>(),
            "media": media,
            "model": {
                "id": manifest.id,
                "installed": installed,
                "runtimeInstalled": runtime,
                "downloadBytes": manifest.download_bytes(),
                "host": manifest.host().unwrap_or_default(),
                "licence": manifest.licence,
            },
        });
        Ok(v.to_string())
    })
    .await
}

/// Runs a speaker action on the open project as one revision and returns the new project.
#[tauri::command]
#[specta::specta]
pub async fn speakers_edit(app: AppHandle, tool: String, args: String) -> AppResult<ProjectView> {
    serial(&app, "speakers_edit", move |app, state| {
        if !TOOLS.contains(&tool.as_str()) {
            return Err(AppError::new(ErrorCode::InvalidArgument, format!("{tool} is not a speaker action")));
        }
        let a = match serde_json::from_str::<Value>(&args) {
            Ok(Value::Object(m)) => m,
            _ => return Err(AppError::new(ErrorCode::InvalidArgument, "The arguments must be a JSON object.")),
        };
        let (out, view) = crate::transcript::run(app, state, &tool, &a)?;
        if out.get("status").and_then(Value::as_str) == Some("modelNotInstalled") {
            return Err(AppError::new(
                ErrorCode::Unsupported,
                "The speaker model is not installed. Download it in the Speakers section or in Settings > Storage.",
            ));
        }
        match view {
            Some(v) => Ok(v),
            None => {
                let g = lock(&state.projects.open)?;
                let p = g.as_ref().ok_or_else(|| AppError::new(ErrorCode::NotFound, "No project is open."))?;
                Ok(crate::projects::view(p))
            }
        }
    })
    .await
}
