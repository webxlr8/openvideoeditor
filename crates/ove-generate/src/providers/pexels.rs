//! Pexels stock media (`Authorization: <key>` header): photo search `GET /v1/search`, video search
//! `GET /videos/search`. Free with a key. Results carry the photographer or videographer for credits; the files
//! themselves come from Pexels' CDN, without the key.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Data, GenError, Result, agent, base, download_agent, download_to, http_error};

/// Results per page.
pub const PER_PAGE: u32 = 24;
const MAX_PHOTO: u64 = 64 << 20;
const MAX_VIDEO: u64 = 2 << 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StockKind {
    Photo,
    Video,
}

impl StockKind {
    pub fn parse(s: &str) -> Option<StockKind> {
        match s {
            "photo" | "photos" | "image" | "images" => Some(StockKind::Photo),
            "video" | "videos" => Some(StockKind::Video),
            _ => None,
        }
    }
}

/// One search result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockItem {
    /// `pexels-photo-<id>` or `pexels-video-<id>`.
    pub id: String,
    pub kind: StockKind,
    pub width: u32,
    pub height: u32,
    /// Seconds (videos).
    pub duration: Option<f64>,
    /// A small preview picture.
    pub thumb: String,
    /// The file that is downloaded: a large photo (about 1880 px wide) or the best MP4 up to 1080p.
    pub download: String,
    pub author: String,
    pub author_url: String,
    /// The result's page on Pexels.
    pub page_url: String,
    /// The photo's description, when Pexels has one.
    pub alt: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockPage {
    pub items: Vec<StockItem>,
    pub total: u64,
    pub page: u32,
    pub more: bool,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn n(v: &Value, k: &str) -> u32 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0) as u32
}

fn photo(v: &Value) -> Option<StockItem> {
    let src = v.get("src")?;
    let pick = |k: &str| src.get(k).and_then(Value::as_str).map(str::to_string);
    Some(StockItem {
        id: format!("pexels-photo-{}", v.get("id")?.as_u64()?),
        kind: StockKind::Photo,
        width: n(v, "width"),
        height: n(v, "height"),
        duration: None,
        thumb: pick("medium").or_else(|| pick("small"))?,
        download: pick("large2x").or_else(|| pick("large")).or_else(|| pick("original"))?,
        author: s(v, "photographer"),
        author_url: s(v, "photographer_url"),
        page_url: s(v, "url"),
        alt: s(v, "alt"),
    })
}

/// The MP4 to download: the largest whose shorter side is at most 1080, else the smallest there is.
fn video_file(files: &[Value]) -> Option<&Value> {
    let mp4: Vec<&Value> =
        files.iter().filter(|f| s(f, "file_type") == "video/mp4" && !s(f, "link").is_empty()).collect();
    let short = |f: &Value| n(f, "width").min(n(f, "height"));
    mp4.iter()
        .copied()
        .filter(|f| short(f) <= 1080)
        .max_by_key(|f| short(f))
        .or_else(|| mp4.into_iter().min_by_key(|f| short(f)))
}

fn video(v: &Value) -> Option<StockItem> {
    let file = video_file(v.get("video_files")?.as_array()?)?;
    let user = v.get("user").cloned().unwrap_or(Value::Null);
    Some(StockItem {
        id: format!("pexels-video-{}", v.get("id")?.as_u64()?),
        kind: StockKind::Video,
        width: n(file, "width"),
        height: n(file, "height"),
        duration: v.get("duration").and_then(Value::as_f64),
        thumb: s(v, "image"),
        download: s(file, "link"),
        author: s(&user, "name"),
        author_url: s(&user, "url"),
        page_url: s(v, "url"),
        alt: String::new(),
    })
}

/// Searches Pexels. `orientation` is `landscape`, `portrait` or `square` (anything else: all).
pub fn search(key: &str, kind: StockKind, query: &str, orientation: Option<&str>, page: u32) -> Result<StockPage> {
    ove_guard::register_secret(key);
    let query = query.trim();
    if query.is_empty() {
        return Err(GenError::new("argument.invalid", "Type what to look for."));
    }
    let root = base("OVE_PEXELS_URL", "https://api.pexels.com");
    let path = match kind {
        StockKind::Photo => "/v1/search",
        StockKind::Video => "/videos/search",
    };
    let page = page.max(1);
    let mut req = agent()
        .get(&format!("{root}{path}"))
        .set("Authorization", key)
        .query("query", query)
        .query("per_page", &PER_PAGE.to_string())
        .query("page", &page.to_string());
    if let Some(o) = orientation.filter(|o| matches!(*o, "landscape" | "portrait" | "square")) {
        req = req.query("orientation", o);
    }
    let v: Value = req
        .call()
        .map_err(|e| http_error("Pexels", e))?
        .into_json()
        .map_err(|e| GenError::new("provider.failed", format!("Pexels: {e}")))?;
    let list = v.get(if kind == StockKind::Photo { "photos" } else { "videos" }).and_then(Value::as_array);
    let items: Vec<StockItem> = list
        .map(|a| a.iter().filter_map(if kind == StockKind::Photo { photo } else { video }).collect())
        .unwrap_or_default();
    Ok(StockPage {
        total: v.get("total_results").and_then(Value::as_u64).unwrap_or(items.len() as u64),
        more: v.get("next_page").is_some_and(|n| !n.is_null()),
        page,
        items,
    })
}

/// Whether a download link points at Pexels' own servers (the only files [`download`] fetches).
/// Test builds also accept a local stand-in (loopback, where endpoint overrides are allowed).
pub fn is_pexels_file(url: &str) -> bool {
    ove_guard::endpoint::origin(url).is_some_and(|o| {
        (o.scheme == "https" && (o.host_within("pexels.com") || o.host_within("vimeo.com")))
            || (ove_guard::endpoint::overrides_allowed() && ove_guard::endpoint::is_loopback_host(&o.host))
    })
}

/// Whether `id` is a result id [`search`] makes for `kind` (`pexels-photo-<n>` or `pexels-video-<n>`): it names the
/// downloaded file, so nothing else is accepted.
pub fn valid_id(id: &str, kind: StockKind) -> bool {
    let prefix = if kind == StockKind::Photo { "pexels-photo-" } else { "pexels-video-" };
    id.strip_prefix(prefix).is_some_and(|n| !n.is_empty() && n.len() <= 20 && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Downloads a result's file to `dir/<id>.<jpg|mp4>` (kept if it is already there) and returns its path.
pub fn download(item: &StockItem, dir: &Path) -> Result<PathBuf> {
    if !is_pexels_file(&item.download) || !valid_id(&item.id, item.kind) {
        return Err(GenError::new("argument.invalid", "That file is not on Pexels."));
    }
    let ext = if item.kind == StockKind::Photo { "jpg" } else { "mp4" };
    let dest = dir.join(format!("{}.{ext}", item.id));
    if dest.is_file() {
        return Ok(dest);
    }
    let resp = download_agent().get(&item.download).call().map_err(|e| http_error("Pexels", e))?;
    // CDNs redirect: the file must still come from Pexels' own servers (no key is ever sent on downloads).
    if !is_pexels_file(resp.get_url()) {
        return Err(GenError::new("argument.invalid", "The file was redirected away from Pexels; not saved."));
    }
    let limit = if item.kind == StockKind::Photo { MAX_PHOTO } else { MAX_VIDEO };
    match download_to(resp, dir, limit)? {
        Data::File(f) => {
            f.persist(&dest).map_err(|e| GenError::new("file.unwritable", format!("{}: {e}", dest.display())))?;
        }
        Data::Bytes(b) => std::fs::write(&dest, b)
            .map_err(|e| GenError::new("file.unwritable", format!("{}: {e}", dest.display())))?,
    }
    Ok(dest)
}
