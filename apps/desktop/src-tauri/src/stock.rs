//! Stock media (ai-generation 1.5): search Pexels with the person's own key and add photos and video to the project.
//!
//! - The key is the Pexels key in Settings → API keys (or `PEXELS_API_KEY`); without it the search says where to add
//!   one. Searching sends only the words typed.
//! - Adding downloads each file into the bundle (`media/stock/`), once, and imports them as one revision: the media
//!   go in a "Stock" folder, named after the photo's description, tagged "Pexels" and with the author, and
//!   `media/stock/CREDITS.md` lists who made what (Pexels asks for credit where it can be given).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ove_core::revision::Source;
use ove_generate::Provider;
use ove_generate::providers::pexels::{self, StockItem, StockKind};
use serde_json::{Map, Value, json};
use tauri::{AppHandle, Manager};

use crate::AppState;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::generation::Generation;
use crate::projects::{ImportExtra, ProjectView, lock};
use crate::worker;

fn bad(m: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::InvalidArgument, m)
}

fn gen_error(e: ove_generate::providers::GenError) -> AppError {
    let code = match e.code.as_str() {
        "provider.auth" => ErrorCode::InvalidArgument,
        "network" => ErrorCode::Io,
        _ => ErrorCode::Internal,
    };
    AppError::new(code, e.message)
}

fn pexels_key(app: &AppHandle) -> AppResult<String> {
    app.state::<Generation>()
        .keys()
        .get(Provider::Pexels)
        .map(|(k, _)| k)
        .ok_or_else(|| bad("Add a Pexels key in Settings → API keys to search stock photos and video (it is free)."))
}

/// Searches Pexels: `kind` is `photo` or `video`; `orientation` is `landscape`, `portrait` or `square`. JSON
/// `{items, total, page, more}`.
#[tauri::command]
#[specta::specta]
pub async fn stock_search(
    app: AppHandle,
    kind: String,
    query: String,
    orientation: Option<String>,
    page: Option<u32>,
) -> AppResult<String> {
    let kind = StockKind::parse(&kind).ok_or_else(|| bad("Search photos or videos."))?;
    worker::blocking("stock_search", move || {
        let key = pexels_key(&app)?;
        let found = pexels::search(&key, kind, &query, orientation.as_deref(), page.unwrap_or(1)).map_err(gen_error)?;
        serde_json::to_string(&found).map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))
    })
    .await
}

/// The media fields a stock file is imported with.
pub fn media_fields(item: &StockItem) -> Map<String, Value> {
    let name = if item.alt.trim().is_empty() {
        format!("{} by {}", if item.kind == StockKind::Photo { "Photo" } else { "Video" }, item.author)
    } else {
        item.alt.trim().chars().take(80).collect()
    };
    let mut tags = vec![json!("Pexels")];
    if !item.author.is_empty() {
        tags.push(json!(format!("by {}", item.author)));
    }
    let mut m = Map::new();
    m.insert("folder".into(), json!("Stock"));
    m.insert("name".into(), json!(name));
    m.insert("tags".into(), Value::Array(tags));
    m
}

/// Adds lines for new files to `CREDITS.md` in `dir` (one per file id, kept once).
pub fn write_credits(dir: &Path, items: &[StockItem]) -> std::io::Result<()> {
    let path = dir.join("CREDITS.md");
    let mut text = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| "# Stock media credits\n\nFrom Pexels (https://www.pexels.com), free to use.\n\n".into());
    for i in items {
        if text.contains(&format!("`{}`", i.id)) {
            continue;
        }
        let marker = format!("({})", i.page_url);
        let what = if i.kind == StockKind::Photo { "Photo" } else { "Video" };
        let by = if i.author.is_empty() { String::new() } else { format!(" by [{}]({})", i.author, i.author_url) };
        text.push_str(&format!("- `{}`: [{what}]{marker}{by} on Pexels\n", i.id));
    }
    std::fs::write(path, text)
}

/// Downloads stock results (JSON array of the items `stock_search` returned) into the project and imports them.
#[tauri::command]
#[specta::specta]
pub async fn stock_import(app: AppHandle, items_json: String) -> AppResult<ProjectView> {
    let items: Vec<StockItem> = serde_json::from_str(&items_json).map_err(|e| bad(format!("Bad stock items: {e}")))?;
    if items.is_empty() {
        return Err(bad("Pick something to add."));
    }
    if let Some(i) = items.iter().find(|i| !pexels::is_pexels_file(&i.download) || !pexels::valid_id(&i.id, i.kind)) {
        return Err(bad(format!("{} is not a Pexels file.", i.id)));
    }
    let a = app.clone();
    let (paths, extra) = worker::blocking("stock_import", move || {
        let bundle = {
            let state = a.state::<AppState>();
            let g = lock(&state.projects.open)?;
            g.as_ref().ok_or_else(|| bad("Open or create a project first."))?.bundle().to_path_buf()
        };
        let dir = bundle.join("media").join("stock");
        let mut paths = Vec::new();
        let mut extra: HashMap<PathBuf, ImportExtra> = HashMap::new();
        for item in &items {
            let path = pexels::download(item, &dir).map_err(gen_error)?;
            // The file lives in the bundle: registered as the bundle's own, by a relative path, so it travels with
            // the project when it is moved or copied.
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut entry = Map::new();
            entry.insert("ownedByBundle".into(), json!(true));
            entry.insert("nativePath".into(), json!(format!("media/stock/{name}")));
            let key = dunce::canonicalize(&path).unwrap_or_else(|_| path.clone());
            extra.insert(key, ImportExtra { media: media_fields(item), entry });
            paths.push(path.display().to_string());
        }
        write_credits(&dir, &items).map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        Ok((paths, extra))
    })
    .await?;
    crate::projects::import_paths_with(app, paths, Source::Gui, extra).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, alt: &str) -> StockItem {
        StockItem {
            id: id.into(),
            kind: StockKind::Photo,
            width: 1880,
            height: 1253,
            duration: None,
            thumb: "https://images.pexels.com/t.jpg".into(),
            download: "https://images.pexels.com/p.jpg".into(),
            author: "Ana".into(),
            author_url: "https://www.pexels.com/@ana".into(),
            page_url: format!("https://www.pexels.com/photo/{id}/"),
            alt: alt.into(),
        }
    }

    #[test]
    fn stock_media_land_in_a_folder_with_credits() {
        let f = media_fields(&item("pexels-photo-1", "A red kite over a field"));
        assert_eq!(f["folder"], "Stock");
        assert_eq!(f["name"], "A red kite over a field");
        assert_eq!(f["tags"], json!(["Pexels", "by Ana"]));
        assert_eq!(media_fields(&item("pexels-photo-2", " "))["name"], "Photo by Ana");

        let d = tempfile::tempdir().unwrap();
        write_credits(d.path(), &[item("pexels-photo-1", "")]).unwrap();
        write_credits(d.path(), &[item("pexels-photo-1", ""), item("pexels-photo-2", "")]).unwrap();
        let text = std::fs::read_to_string(d.path().join("CREDITS.md")).unwrap();
        assert_eq!(text.matches("`pexels-photo-1`").count(), 1, "kept once:\n{text}");
        assert!(text.contains(
            "[Photo](https://www.pexels.com/photo/pexels-photo-2/) by [Ana](https://www.pexels.com/@ana) on Pexels"
        ));
    }
}
