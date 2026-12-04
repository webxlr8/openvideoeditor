//! `list_models_local`: the local machine-learning models in the shared model store (`ove-models`), the same list as
//! `ove models list` and Settings → Storage in the app. Read-only: installing a model over 50 MB needs the person's
//! consent, which no agent call can give.

use ove_models::{ModelError, ModelStatus, Store};
use serde_json::{Value, json};

use crate::ctx::ToolCtx;
use crate::fail::Fail;
use crate::receipt::Receipt;
use crate::spec::Args;

impl From<ModelError> for Fail {
    fn from(e: ModelError) -> Self {
        Fail::new(e.code(), e.to_string())
    }
}

/// A session for the model file `model` in the shared model worker (`ove model-worker`, add-model-runtime D5). ONNX
/// Runtime and the model load in the worker, never in this process, so the editor keeps its memory budget: the
/// worker exits after 120 s without work and gives its memory back. Callers check the runtime first
/// (`ove_models::runtime::library_path`), so a missing runtime is reported before anything starts.
pub fn worker_session(model: &std::path::Path) -> Box<dyn ove_models::infer::Session> {
    Box::new(ove_models::worker::SharedWorkerSession::new(crate::tools::search::shared_worker(), model))
}

/// The model store at its usual place (`OVE_MODELS_DIR`, else the app's data folder). Speech models saved there by
/// earlier versions are recorded where they are, the first time they are seen.
pub fn open_store() -> Result<Store, Fail> {
    let root = ove_models::default_root()
        .ok_or_else(|| Fail::new("model.store", "could not find the app data folder (set OVE_MODELS_DIR)"))?;
    let store = Store::open(root);
    store.adopt_root_files();
    Ok(store)
}

fn status_json(s: &ModelStatus) -> Value {
    serde_json::to_value(s).unwrap_or(Value::Null)
}

/// Every known model with its size, purpose, licence, state and folder.
pub fn list(store: &Store) -> Receipt {
    let models = store.list();
    let mut text = String::new();
    for m in &models {
        let state = if m.installed { "installed" } else { "not installed" };
        let size = ove_models::error::size_text(m.bytes);
        text.push_str(&format!("{:<16} {:>9}  {:<13}  {} (licence {})\n", m.id, size, state, m.purpose, m.licence));
        if let Some(loc) = &m.location {
            text.push_str(&format!("{:<16} {}\n", "", loc.display()));
        }
    }
    text.push_str(&format!("store: {}", store.root().display()));
    let installed_bytes: u64 = models.iter().filter(|m| m.installed).map(|m| m.bytes).sum();
    Receipt::new(
        json!({
            "root": store.root(),
            "installedBytes": installed_bytes,
            "models": models.iter().map(status_json).collect::<Vec<_>>(),
        }),
        text,
    )
}

pub fn list_models_local(_: &mut dyn ToolCtx, _: &Args) -> Result<Receipt, Fail> {
    Ok(list(&open_store()?))
}
