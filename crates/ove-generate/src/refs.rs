//! References in a request (D3): images, videos and audio the prompt addresses as `@Image1`, `@Video1`, `@Audio1`
//! (in the order they were added), first / last frames, and the source clip of an action. A tag without its
//! reference, or more references than the model takes, is refused before anything is uploaded or spent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::build::Inputs;
use crate::catalog::{Model, Provider};
use crate::prep::{PrepSpec, Preparer};
use crate::providers::{GenError, Result};

/// What a reference is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// The first frame of a video.
    First,
    /// The last frame of a video.
    Last,
    Image,
    Video,
    Audio,
    /// The clip an action changes (video or audio).
    Source,
}

/// One reference: a media item of the project or a file, and optionally a range of it (seconds).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ref {
    pub role: Option<Role>,
    /// Media id in the project.
    pub media: Option<String>,
    /// A file (prepared, or picked by the person).
    pub path: Option<PathBuf>,
    /// `[in, out]` seconds of the media (videos and audio).
    pub range: Option<[f64; 2]>,
    /// The source is audio (an audio action's source); else video.
    pub audio: bool,
    /// How to make the file that is sent (a trimmed range, a timeline span, a frame); `None`: send `path` as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prep: Option<PrepSpec>,
}

impl Ref {
    pub fn role(&self) -> Role {
        self.role.unwrap_or(Role::Image)
    }
}

/// How long an upload is kept by the provider (asked for with the upload) and reused here (less an hour).
pub const UPLOAD_TTL_S: i64 = 7 * 24 * 60 * 60;

/// The upload cache of a project: content hash to the uploaded URL and when it expires.
fn cache_path(bundle: &Path) -> PathBuf {
    bundle.join("cache").join("uploads.json")
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cached {
    url: String,
    /// ms since the epoch.
    expires_at: i64,
}

fn load_cache(bundle: &Path) -> BTreeMap<String, Cached> {
    std::fs::read(cache_path(bundle)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_cache(bundle: &Path, c: &BTreeMap<String, Cached>) {
    let path = cache_path(bundle);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(c).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(tmp, path);
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("mp4") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("m4a") => "audio/mp4",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        _ => "application/octet-stream",
    }
}

/// fal's storage API root (`OVE_FAL_REST_URL` overrides it in development builds, like the queue root).
pub const FAL_REST_URL: &str = "https://rest.fal.ai";

/// Uploads a file to the provider's storage with the person's key, or reuses an upload of the same content that has
/// not expired. Returns the file's URL.
///
/// fal (task 2.1): `POST <rest>/storage/upload/initiate?storage_type=fal-cdn-v3` with `{content_type, file_name}`
/// and the lifecycle header gives `upload_url` and `file_url`; the bytes then go to `upload_url` with a `PUT` that
/// carries no key.
pub fn upload(bundle: &Path, provider: Provider, key: &str, path: &Path, now_ms: i64) -> Result<String> {
    let bytes =
        std::fs::read(path).map_err(|e| GenError::new("file.unreadable", format!("{}: {e}", path.display())))?;
    let hash = format!("{}:{}", provider.id(), sha256_hex(&bytes));
    let mut cache = load_cache(bundle);
    if let Some(c) = cache.get(&hash).filter(|c| c.expires_at - 3_600_000 > now_ms) {
        return Ok(c.url.clone());
    }
    if provider != Provider::Fal {
        return Err(GenError::new("refs.unsupported", format!("{} takes no uploaded references", provider.label())));
    }
    ove_guard::register_secret(key);
    let root = crate::providers::base("OVE_FAL_REST_URL", FAL_REST_URL);
    let initiate = format!("{root}/storage/upload/initiate?storage_type=fal-cdn-v3");
    if !crate::providers::fal::key_allowed(&initiate, &root) {
        return Err(GenError::new("provider.failed", "fal.ai: the storage address is not on fal.ai"));
    }
    let ctype = content_type(path);
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "reference".into());
    let reply: serde_json::Value = crate::providers::agent()
        .post(&initiate)
        .set("Authorization", &format!("Key {key}"))
        .set("X-Fal-Object-Lifecycle", &serde_json::json!({"expiration_duration_seconds": UPLOAD_TTL_S}).to_string())
        .send_json(serde_json::json!({"content_type": ctype, "file_name": name}))
        .map_err(|e| crate::providers::http_error("fal.ai storage", e))?
        .into_json()
        .map_err(|e| GenError::new("provider.failed", format!("fal.ai storage: {e}")))?;
    let field = |k: &str| reply.get(k).and_then(serde_json::Value::as_str).map(str::to_string);
    let (Some(upload_url), Some(file_url)) = (field("upload_url"), field("file_url")) else {
        return Err(GenError::new("provider.failed", format!("fal.ai storage: unexpected reply {reply}")));
    };
    let acceptable = |u: &str| {
        ove_guard::endpoint::origin(u)
            .is_some_and(|o| o.scheme == "https" || ove_guard::endpoint::is_loopback_host(&o.host))
    };
    if !acceptable(&upload_url) || !acceptable(&file_url) {
        return Err(GenError::new("provider.failed", "fal.ai storage: the upload address is not https"));
    }
    // The upload URL is pre-signed: no key goes with the bytes.
    crate::providers::download_agent()
        .put(&upload_url)
        .set("Content-Type", ctype)
        .send_bytes(&bytes)
        .map_err(|e| crate::providers::http_error("fal.ai storage", e))?;
    cache.retain(|_, c| c.expires_at > now_ms);
    cache.insert(hash, Cached { url: file_url.clone(), expires_at: now_ms + UPLOAD_TTL_S * 1000 });
    save_cache(bundle, &cache);
    Ok(file_url)
}

/// The file a reference sends: prepared into `work` when it has a [`PrepSpec`], else its own file.
fn file_of(bundle: &Path, r: &Ref, n: usize, work: &Path, prep: &dyn Preparer) -> Result<PathBuf> {
    if let Some(spec) = &r.prep {
        std::fs::create_dir_all(work).map_err(|e| GenError::new("file.unwritable", e.to_string()))?;
        let out = work.join(format!("ref{n}.{}", spec.ext()));
        prep.prepare(bundle, spec, &out)?;
        return Ok(out);
    }
    let p = r.path.as_ref().ok_or_else(|| GenError::new("refs.missing", "a reference has no file"))?;
    // Media the project owns is recorded relative to the bundle.
    let p = &if p.is_relative() { bundle.join(p) } else { p.clone() };
    if !p.is_file() {
        return Err(GenError::new("file.notFound", format!("{} is not a file", p.display())));
    }
    Ok(p.clone())
}

/// Prepares and uploads every reference of a request, in order, and returns them as the call's inputs (with the
/// legacy `image` as a `data:` URI as before).
pub fn resolve(
    bundle: &Path,
    job_id: &str,
    model: &Model,
    req: &crate::job::Request,
    key: &str,
    prep: &dyn Preparer,
    now_ms: i64,
) -> Result<Inputs> {
    let mut i = Inputs::legacy(model.kind, req)?;
    let work = crate::prep::work_dir(bundle, job_id);
    for (n, r) in req.refs.iter().enumerate() {
        let file = file_of(bundle, r, n, &work, prep)?;
        let url = upload(bundle, model.provider, key, &file, now_ms)?;
        match r.role() {
            Role::First => i.first = Some(url),
            Role::Last => i.last = Some(url),
            Role::Image => i.images.push(url),
            Role::Video => i.videos.push(url),
            Role::Audio => i.audios.push(url),
            Role::Source if r.audio => i.source_audio = Some(url),
            Role::Source => i.source_video = Some(url),
        }
    }
    Ok(i)
}

/// The tag words and the kind of reference each addresses.
pub const TAG_KINDS: &[(&str, &str)] = &[("Image", "image"), ("Video", "video"), ("Audio", "audio")];

/// The `(kind, number)` of every tag in a prompt (`@Image2` → `("image", 2)`).
pub fn tags(prompt: &str) -> Vec<(&'static str, usize)> {
    let mut out = Vec::new();
    for (i, _) in prompt.match_indices('@') {
        let after = &prompt[i + 1..];
        for (word, kind) in TAG_KINDS {
            if let Some(rest) = after.strip_prefix(word) {
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                if let Ok(n) = digits.parse::<usize>() {
                    out.push((*kind, n));
                }
            }
        }
    }
    out
}

/// How many references of each kind a request has: (images, videos, audios).
pub fn counts(refs: &[Ref]) -> (usize, usize, usize) {
    let n = |r: Role| refs.iter().filter(|x| x.role() == r).count();
    (n(Role::Image), n(Role::Video), n(Role::Audio))
}

/// Fills each reference's file from the project's media registry (a reference by media id), and checks it exists.
pub fn attach_media(doc: &ove_core::model::Document, refs: &mut [Ref]) -> Result<()> {
    for r in refs.iter_mut().filter(|r| r.path.is_none() && r.prep.is_none()) {
        let id =
            r.media.as_deref().ok_or_else(|| GenError::new("refs.missing", "a reference names no media or file"))?;
        let entry = doc
            .registry
            .get(id)
            .ok_or_else(|| GenError::new("media.notFound", format!("there is no media {id} in the project")))?;
        r.path = Some(PathBuf::from(&entry.native_path));
    }
    Ok(())
}

/// Checks tags and limits: every tag has its reference, and the model takes this many references of each kind
/// (and frames together with references when it allows that).
pub fn validate(model: &Model, prompt: &str, refs: &[Ref]) -> Result<()> {
    let (images, videos, audios) = counts(refs);
    for (kind, n) in tags(prompt) {
        let have = match kind {
            "image" => images,
            "video" => videos,
            _ => audios,
        };
        if n == 0 || n > have {
            let word = TAG_KINDS.iter().find(|(_, k)| *k == kind).map_or("Image", |(w, _)| w);
            return Err(GenError::new(
                "refs.missing",
                format!(
                    "the prompt mentions @{word}{n} but {have} {kind} reference(s) are attached; nothing was spent"
                ),
            ));
        }
    }
    let caps = &model.caps;
    for (kind, have, max) in
        [("image", images, caps.max_images), ("video", videos, caps.max_videos), ("audio", audios, caps.max_audios)]
    {
        if have > max as usize {
            return Err(GenError::new(
                "refs.tooMany",
                format!("{} takes at most {max} {kind} reference(s); {have} are attached", model.label),
            ));
        }
    }
    let frames = refs.iter().any(|r| matches!(r.role(), Role::First | Role::Last));
    if frames && images + videos + audios > 0 && caps.frames_exclude_refs {
        return Err(GenError::new(
            "refs.conflict",
            format!("{} cannot use first / last frames and references together", model.label),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_found_in_order() {
        assert_eq!(
            tags("@Image1 walks into @Image2 with @Audio1, mail a@b"),
            [("image", 1), ("image", 2), ("audio", 1)]
        );
        assert!(tags("@image1 lower case is not a tag").is_empty());
    }
}
