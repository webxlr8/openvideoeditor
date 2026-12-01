//! Project packages (improve-interchange-and-packaging, design D7): a copy of a project and every media file it uses,
//! in one folder that opens on another computer.
//!
//! 1. Refuse a destination that exists; delete a stale `<dest>.partial` from an interrupted attempt.
//! 2. Refuse strict packaging when media is offline, naming the files.
//! 3. Check free space at the destination against the estimate (bundle and media bytes plus 10 %).
//! 4. Copy the bundle with its revision log into `<dest>.partial` (no lock files, scratch files, revision pins or,
//!    unless asked, proxies).
//! 5. Copy each media file once into `media/`, deduplicated by content (the sampled content id, confirmed by a full
//!    hash), with unique names. With trim to used, video and audio files are replaced by their used ranges plus
//!    handles, written by the caller's trimmer (the export pipeline).
//! 6. Apply one batch to the copy that points every media entry at its packaged file and marks it owned by the bundle
//!    (and moves trimmed items' in-points). Nothing writes `project.json` directly.
//! 7. Write `package-report.json`, then rename `<dest>.partial` to `<dest>` (or zip it into `<dest>.zip`).
//!
//! Offline media stays referenced and is listed in the report. Cancelling removes `<dest>.partial`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde::Serialize;
use serde_json::{Map, Value, json};

use ove_core::model::Document;
use ove_core::ops::Op;
use ove_core::revision::Source;
use ove_core::time::{Micros, json_to_micros, micros_to_json};

use crate::media::{content_id, full_content_id, identity_fields, resolve_media_path};
use crate::project::{Mode, Project};

/// The report's file name inside a package.
pub const REPORT_FILE: &str = "package-report.json";

/// Estimate margin over the bytes to copy.
const MARGIN: f64 = 0.10;

/// Copy buffer; cancel is checked between buffers.
const CHUNK: usize = 1 << 20;

/// What to package and how.
#[derive(Debug, Clone, PartialEq)]
pub struct PackageOptions {
    /// The package folder to create (must not exist).
    pub dest: PathBuf,
    /// Copy only the used ranges of video and audio files, plus `handles` seconds each side.
    pub trim_to_used: bool,
    pub handles: f64,
    /// Copy the project's proxies too.
    pub include_proxies: bool,
    /// Write `<dest>.zip` instead of a folder.
    pub zip: bool,
    /// Fail when any media file is offline.
    pub strict: bool,
    /// Free bytes to assume at the destination instead of asking the file system (tests).
    pub free_space: Option<u64>,
}

impl PackageOptions {
    pub fn new(dest: impl Into<PathBuf>) -> PackageOptions {
        PackageOptions {
            dest: dest.into(),
            trim_to_used: false,
            handles: 2.0,
            include_proxies: false,
            zip: false,
            strict: false,
            free_space: None,
        }
    }

    /// Where the result ends up: the folder, or `<dest>.zip`.
    pub fn result_path(&self) -> PathBuf {
        if self.zip { with_suffix(&self.dest, ".zip") } else { self.dest.clone() }
    }

    /// The staging folder.
    pub fn partial(&self) -> PathBuf {
        with_suffix(&self.dest, ".partial")
    }
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// One range of a source file the trimmer writes: source time in microseconds.
#[derive(Debug, Clone, PartialEq)]
pub struct TrimRequest {
    pub media_id: String,
    pub source: PathBuf,
    pub start: Micros,
    pub end: Micros,
    /// The file to write (in the package's `media/` folder; the trimmer may change the extension and says so).
    pub out: PathBuf,
    /// The source has a picture (else sound only).
    pub video: bool,
}

/// What the trimmer wrote.
#[derive(Debug, Clone, PartialEq)]
pub struct Trimmed {
    pub path: PathBuf,
    /// Source time of the file's first frame (may be before the requested start, on a key frame).
    pub start: Micros,
    pub duration: Micros,
}

/// Writes one trimmed range (the export pipeline); `Err` is a message. Checks the cancel flag itself.
pub type Trimmer<'a> = dyn FnMut(&TrimRequest, &AtomicBool) -> Result<Trimmed, String> + 'a;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Collected {
    pub media_id: String,
    pub from: PathBuf,
    /// Path inside the package.
    pub to: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deduplicated {
    pub media_id: String,
    pub from: PathBuf,
    /// The packaged file it shares.
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Missing {
    pub media_id: String,
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrimmedMedia {
    pub media_id: String,
    pub from: PathBuf,
    pub to: String,
    /// Source seconds the packaged file starts at and how long it is.
    pub start: f64,
    pub duration: f64,
    pub bytes: u64,
}

/// What a packaging run did (written as `package-report.json`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageReport {
    /// The package folder or zip.
    pub package: PathBuf,
    pub source: PathBuf,
    /// The source revision packaged.
    pub rev: i64,
    /// Files copied into `media/` (whole or trimmed).
    pub files_collected: usize,
    pub collected: Vec<Collected>,
    pub deduplicated: Vec<Deduplicated>,
    pub missing: Vec<Missing>,
    pub trimmed: Vec<TrimmedMedia>,
    /// Bytes written: the bundle and the media.
    pub bytes_copied: u64,
    /// The estimate the free-space check used.
    pub bytes_estimated: u64,
    /// Fonts the project's text uses; fonts are not copied into packages.
    pub fonts_not_included: Vec<String>,
    pub proxies_included: bool,
    pub seconds: f64,
    /// Megabytes (10⁶ bytes) written per second.
    pub mb_per_second: f64,
}

/// Why packaging stopped; nothing exists at the destination after any of them.
#[derive(Debug, thiserror::Error)]
pub enum PackageError {
    #[error("{0} already exists; choose another destination")]
    DestinationExists(PathBuf),
    #[error("not enough space at {path}: the package needs about {} and {} is free", human(*.needed), human(*.free))]
    Space { path: PathBuf, needed: u64, free: u64 },
    #[error("media is offline, so the strict package was not made: {}", .0.join(", "))]
    MissingMedia(Vec<String>),
    #[error("packaging was cancelled")]
    Cancelled,
    #[error("could not trim {name}: {message}")]
    Trim { name: String, message: String },
    #[error("{0}")]
    Source(String),
    #[error("{message}: {source}")]
    Io { message: String, source: std::io::Error },
}

impl PackageError {
    pub fn code(&self) -> &'static str {
        match self {
            PackageError::DestinationExists(_) => "package.destinationExists",
            PackageError::Space { .. } => "package.space",
            PackageError::MissingMedia(_) => "package.missingMedia",
            PackageError::Cancelled => "package.cancelled",
            PackageError::Trim { .. } => "package.trim",
            PackageError::Source(_) => "package.source",
            PackageError::Io { .. } => "package.io",
        }
    }
}

fn io(message: impl Into<String>) -> impl FnOnce(std::io::Error) -> PackageError {
    let message = message.into();
    move |source| PackageError::Io { message, source }
}

/// Bytes as GB / MB / KB with one decimal.
pub fn human(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{:.1} KB", b / 1e3)
    }
}

/// Free bytes on the volume holding `path` (or its nearest existing ancestor).
pub fn free_space(path: &Path) -> Option<u64> {
    let mut p = path;
    while !p.exists() {
        p = p.parent()?;
    }
    imp::free_space(p)
}

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    pub fn free_space(path: &Path) -> Option<u64> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut free: u64 = 0;
        // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call; `free` is a valid, writable u64 and
        // the other out-pointers are null, which the function allows.
        let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
        (ok != 0).then_some(free)
    }
}

#[cfg(unix)]
mod imp {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    pub fn free_space(path: &Path) -> Option<u64> {
        let c = CString::new(path.as_os_str().as_bytes()).ok()?;
        // SAFETY: `libc::statvfs` is a plain C struct of integers, for which all-zero bytes are a valid value.
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `c` is a NUL-terminated path that outlives the call and `s` is a valid, writable `statvfs`.
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        Some(s.f_bavail as u64 * s.f_frsize as u64)
    }
}

/// Bundle entries a package leaves out (relative paths, `/`-separated): locks, scratch files and revision pins.
fn skipped(rel: &str, include_proxies: bool) -> bool {
    matches!(rel, ".lock" | ".lock.holder")
        || rel.starts_with(".scratch/")
        || rel.starts_with("cache/pins/")
        || (!include_proxies && rel.starts_with("proxies/"))
        || rel.ends_with(".tmp")
}

/// Files of a bundle to copy: (relative path, size).
fn bundle_files(bundle: &Path, include_proxies: bool) -> Result<Vec<(String, u64)>, PackageError> {
    let mut out = Vec::new();
    let mut stack = vec![bundle.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir).map_err(io(format!("could not read {}", dir.display())))?;
        for e in entries {
            let e = e.map_err(io(format!("could not read {}", dir.display())))?;
            let path = e.path();
            let rel = path.strip_prefix(bundle).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            let ft = e.file_type().map_err(io(format!("could not read {}", path.display())))?;
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() && !skipped(&rel, include_proxies) {
                out.push((rel, e.metadata().map(|m| m.len()).unwrap_or(0)));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Copies `from` to `to` in chunks, checking `cancel` and reporting bytes.
fn copy_file(from: &Path, to: &Path, cancel: &AtomicBool, on_bytes: &mut dyn FnMut(u64)) -> Result<u64, PackageError> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(io(format!("could not create {}", parent.display())))?;
    }
    let mut src = std::fs::File::open(from).map_err(io(format!("could not read {}", from.display())))?;
    let mut dst = std::fs::File::create(to).map_err(io(format!("could not write {}", to.display())))?;
    let mut buf = vec![0u8; CHUNK];
    let mut total = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(PackageError::Cancelled);
        }
        let n = src.read(&mut buf).map_err(io(format!("could not read {}", from.display())))?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n]).map_err(io(format!("could not write {}", to.display())))?;
        total += n as u64;
        on_bytes(n as u64);
    }
    dst.sync_all().map_err(io(format!("could not write {}", to.display())))?;
    if let Ok(t) = std::fs::metadata(from).and_then(|m| m.modified()) {
        let _ = dst.set_modified(t);
    }
    Ok(total)
}

/// A name in `media/` not used yet (case-insensitively): `name`, else `stem-2.ext`, `stem-3.ext`, ….
fn unique_name(taken: &mut std::collections::BTreeSet<String>, name: &str) -> String {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    let mut candidate = name.to_string();
    let mut n = 1;
    while taken.contains(&candidate.to_lowercase()) {
        n += 1;
        candidate = format!("{stem}-{n}{ext}");
    }
    taken.insert(candidate.to_lowercase());
    candidate
}

/// Fonts the project's text and captions use.
fn fonts(doc: &Document) -> Vec<String> {
    let mut out: Vec<String> = doc
        .project
        .items
        .values()
        .flat_map(|i| ["fontFamily", "captionFontFamily"].map(|k| i.fields.get(k).and_then(Value::as_str)))
        .flatten()
        .map(str::to_string)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// One external media file to collect.
struct Source0 {
    media_id: String,
    name: String,
    path: PathBuf,
    kind: String,
    duration: Option<Micros>,
    size: u64,
}

/// A used source range of one media file, with the items that use it.
#[derive(Debug, Clone)]
struct Segment {
    start: Micros,
    end: Micros,
    items: Vec<String>,
}

/// The used ranges of `media_id` (source time, with `handles` each side, clamped to the file, overlaps merged).
fn used_segments(doc: &Document, media_id: &str, handles: Micros, duration: Option<Micros>) -> Vec<Segment> {
    let mut ranges: Vec<(Micros, Micros, String)> = doc
        .project
        .items
        .values()
        .filter(|i| i.media_id() == Some(media_id) && !i.is_pending())
        .map(|i| {
            let speed = i.fields.get("playbackSpeed").and_then(Value::as_f64).unwrap_or(1.0).max(0.01);
            let start = i.time_field("trimStart");
            let len = ((i.end - i.start) as f64 * speed).ceil() as Micros;
            let lo = (start - handles).max(0);
            let hi = start + len + handles;
            (lo, duration.map_or(hi, |d| hi.min(d)), i.id.clone())
        })
        .collect();
    ranges.sort_by_key(|r| r.0);
    let mut out: Vec<Segment> = Vec::new();
    for (lo, hi, id) in ranges {
        match out.last_mut() {
            Some(s) if lo <= s.end => {
                s.end = s.end.max(hi);
                s.items.push(id);
            }
            _ => out.push(Segment { start: lo, end: hi, items: vec![id] }),
        }
    }
    out
}

/// Packages the project at `bundle`. `trimmer` writes trimmed ranges (needed for `trim_to_used`); `progress` gets
/// 0–1; `source` is recorded on the package's relink revision.
pub fn package(
    bundle: &Path,
    opts: &PackageOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f64),
    trimmer: Option<&mut Trimmer>,
    source: Source,
) -> Result<PackageReport, PackageError> {
    let started = Instant::now();
    let result = opts.result_path();
    if result.exists() || (opts.zip && opts.dest.exists()) {
        return Err(PackageError::DestinationExists(result));
    }
    let partial = opts.partial();
    if partial.exists() {
        std::fs::remove_dir_all(&partial).map_err(io(format!("could not remove {}", partial.display())))?;
    }
    let clock: Arc<dyn ove_core::Clock> = Arc::new(ove_core::SystemClock);
    let (doc, rev) = {
        let p = Project::open(bundle, Mode::ReadOnly, clock.clone())
            .map_err(|e| PackageError::Source(format!("could not open {}: {e}", bundle.display())))?;
        (p.doc().clone(), p.rev())
    };

    // Media to collect, and what is offline.
    let mut sources: Vec<Source0> = Vec::new();
    let mut missing: Vec<Missing> = Vec::new();
    for e in doc.registry.values() {
        let media = doc.project.media.get(&e.media_id);
        let name = media.and_then(|m| m.file_name()).unwrap_or(&e.native_path).to_string();
        let path = resolve_media_path(bundle, &e.native_path);
        let owned_inside = e.owned_by_bundle && path.starts_with(bundle);
        match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => {
                if !owned_inside {
                    let data = media.and_then(|m| m.data());
                    sources.push(Source0 {
                        media_id: e.media_id.clone(),
                        name,
                        path,
                        kind: data.and_then(|d| d.get("type")).and_then(Value::as_str).unwrap_or("video").to_string(),
                        duration: data.and_then(|d| d.get("duration")).and_then(json_to_micros),
                        size: m.len(),
                    });
                }
            }
            _ => missing.push(Missing { media_id: e.media_id.clone(), name, path }),
        }
    }
    if opts.strict && !missing.is_empty() {
        return Err(PackageError::MissingMedia(missing.iter().map(|m| m.path.display().to_string()).collect()));
    }

    // Space: the bundle plus each distinct media path, plus the margin.
    let files = bundle_files(bundle, opts.include_proxies)?;
    let bundle_bytes: u64 = files.iter().map(|f| f.1).sum();
    let mut by_path: BTreeMap<PathBuf, u64> = BTreeMap::new();
    for s in &sources {
        by_path.insert(s.path.clone(), s.size);
    }
    let media_bytes: u64 = by_path.values().sum();
    let estimate = ((bundle_bytes + media_bytes) as f64 * (1.0 + MARGIN)).ceil() as u64;
    let parent = opts.dest.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let free = opts.free_space.or_else(|| free_space(&parent)).unwrap_or(u64::MAX);
    if free < estimate {
        return Err(PackageError::Space { path: parent, needed: estimate, free });
    }

    let staged = (|| -> Result<PackageReport, PackageError> {
        let total = (bundle_bytes + media_bytes).max(1) as f64;
        let mut done: u64 = 0;
        let tick = |n: u64, done: &mut u64, progress: &mut dyn FnMut(f64)| {
            *done += n;
            progress((*done as f64 / total).min(0.99));
        };
        std::fs::create_dir_all(&partial).map_err(io(format!("could not create {}", partial.display())))?;
        for dir in crate::bundle::BUNDLE_DIRS {
            std::fs::create_dir_all(partial.join(dir)).map_err(io(format!("could not create {dir}")))?;
        }
        let mut bytes_copied = 0;
        for (rel, _) in &files {
            bytes_copied +=
                copy_file(&bundle.join(rel), &partial.join(rel), cancel, &mut |n| tick(n, &mut done, progress))?;
        }
        // Names already in the copied `media/` folder.
        let mut taken: std::collections::BTreeSet<String> = std::fs::read_dir(partial.join("media"))
            .map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_lowercase()).collect())
            .unwrap_or_default();

        let mut ops: Vec<Op> = Vec::new();
        let mut collected = Vec::new();
        let mut deduplicated = Vec::new();
        let mut trimmed = Vec::new();
        let relink = |media_id: &str, rel: &str, file: &Path| {
            let mut entry_set = identity_fields(file);
            entry_set.insert("nativePath".into(), rel.into());
            entry_set.insert("ownedByBundle".into(), true.into());
            Op::UpdateMedia { id: media_id.to_string(), set: Map::new(), unset: vec![], entry_set, entry_unset: vec![] }
        };
        let handles = (opts.handles.max(0.0) * 1e6).round() as Micros;
        let mut trimmer = trimmer;
        // Packaged files by sampled content id: (packaged path, source path, full id once computed).
        let mut by_content: BTreeMap<String, Vec<(String, PathBuf, Option<String>)>> = BTreeMap::new();
        for s in &sources {
            if cancel.load(Ordering::Relaxed) {
                return Err(PackageError::Cancelled);
            }
            let trim = opts.trim_to_used && matches!(s.kind.as_str(), "video" | "audio");
            if trim {
                let Some(trimmer) = trimmer.as_deref_mut() else {
                    return Err(PackageError::Trim {
                        name: s.name.clone(),
                        message: "trimming needs the export pipeline, which this build does not have".into(),
                    });
                };
                let segments = used_segments(&doc, &s.media_id, handles, s.duration);
                if segments.is_empty() {
                    // Not used on the timeline: copied whole below.
                } else {
                    for (n, seg) in segments.iter().enumerate() {
                        let stem = Path::new(&s.name)
                            .file_stem()
                            .map(|x| x.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let name = unique_name(&mut taken, &format!("{stem}-used{}.mov", n + 1));
                        let req = TrimRequest {
                            media_id: s.media_id.clone(),
                            source: s.path.clone(),
                            start: seg.start,
                            end: seg.end,
                            out: partial.join("media").join(&name),
                            video: s.kind == "video",
                        };
                        let out = trimmer(&req, cancel).map_err(|message| {
                            if cancel.load(Ordering::Relaxed) {
                                PackageError::Cancelled
                            } else {
                                PackageError::Trim { name: s.name.clone(), message }
                            }
                        })?;
                        let rel = format!(
                            "media/{}",
                            out.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or(name)
                        );
                        let bytes = std::fs::metadata(&out.path).map(|m| m.len()).unwrap_or(0);
                        bytes_copied += bytes;
                        // The first range keeps the media entry; later ranges become new media entries.
                        let target_id = if n == 0 {
                            ops.push(relink(&s.media_id, &rel, &out.path));
                            let mut set = Map::new();
                            set.insert("duration".into(), micros_to_json(out.duration));
                            ops.push(Op::UpdateMedia {
                                id: s.media_id.clone(),
                                set: Map::from_iter([("data".to_string(), {
                                    let mut d = doc
                                        .project
                                        .media
                                        .get(&s.media_id)
                                        .and_then(|m| m.data())
                                        .cloned()
                                        .unwrap_or_default();
                                    d.insert("duration".into(), micros_to_json(out.duration));
                                    Value::Object(d)
                                })]),
                                unset: vec![],
                                entry_set: Map::new(),
                                entry_unset: vec![],
                            });
                            s.media_id.clone()
                        } else {
                            let id = format!("{}_p{}", s.media_id, n + 1);
                            let media =
                                doc.project.media.get(&s.media_id).map(|m| m.to_json()).unwrap_or_else(|| json!({}));
                            let mut media = media;
                            media["id"] = id.clone().into();
                            if let Some(d) = media.get_mut("data").and_then(Value::as_object_mut) {
                                d.insert("duration".into(), micros_to_json(out.duration));
                                d.remove("thumbnailIds");
                                d.remove("waveformId");
                            }
                            let mut entry = identity_fields(&out.path);
                            entry.insert("mediaId".into(), id.clone().into());
                            entry.insert("nativePath".into(), rel.clone().into());
                            entry.insert("ownedByBundle".into(), true.into());
                            ops.push(Op::AddMedia { media, entry: Some(Value::Object(entry)) });
                            id
                        };
                        for item_id in &seg.items {
                            let Some(it) = doc.item(item_id) else { continue };
                            let mut set = Map::new();
                            set.insert(
                                "trimStart".into(),
                                micros_to_json((it.time_field("trimStart") - out.start).max(0)),
                            );
                            if target_id != s.media_id {
                                set.insert("mediaItemId".into(), target_id.clone().into());
                            }
                            ops.push(Op::UpdateItem { id: item_id.clone(), set });
                        }
                        trimmed.push(TrimmedMedia {
                            media_id: target_id,
                            from: s.path.clone(),
                            to: rel,
                            start: out.start as f64 / 1e6,
                            duration: out.duration as f64 / 1e6,
                            bytes,
                        });
                    }
                    tick(s.size, &mut done, progress);
                    continue;
                }
            }
            // Whole file, once per content.
            let sampled = content_id(&s.path).map_err(io(format!("could not read {}", s.path.display())))?;
            let mut same: Option<String> = None;
            if let Some(list) = by_content.get_mut(&sampled) {
                for (packaged, from, full) in list.iter_mut() {
                    if *from == s.path {
                        same = Some(packaged.clone());
                        break;
                    }
                    // Same sampled id: confirm on every byte before sharing the file.
                    if full.is_none() {
                        *full = full_content_id(from).ok();
                    }
                    let mine = full_content_id(&s.path).ok();
                    if mine.is_some() && *full == mine {
                        same = Some(packaged.clone());
                        break;
                    }
                }
            }
            match same {
                Some(rel) => {
                    ops.push(relink(&s.media_id, &rel, &partial.join(&rel)));
                    deduplicated.push(Deduplicated { media_id: s.media_id.clone(), from: s.path.clone(), to: rel });
                    tick(s.size, &mut done, progress);
                }
                None => {
                    let file_name =
                        s.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| s.name.clone());
                    let name = unique_name(&mut taken, &file_name);
                    let rel = format!("media/{name}");
                    let to = partial.join(&rel);
                    let bytes = copy_file(&s.path, &to, cancel, &mut |n| tick(n, &mut done, progress))?;
                    bytes_copied += bytes;
                    ops.push(relink(&s.media_id, &rel, &to));
                    by_content.entry(sampled).or_default().push((rel.clone(), s.path.clone(), None));
                    collected.push(Collected { media_id: s.media_id.clone(), from: s.path.clone(), to: rel, bytes });
                }
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(PackageError::Cancelled);
        }
        if !ops.is_empty() {
            let n = collected.len() + deduplicated.len() + trimmed.len();
            let mut copy = Project::open(&partial, Mode::Write, clock.clone())
                .map_err(|e| PackageError::Source(format!("could not open the package copy: {e}")))?;
            copy.apply(ops, source, Some(format!("package: {n} media files moved into the package")))
                .map_err(|e| PackageError::Source(format!("could not relink the package's media: {e}")))?;
            copy.close().map_err(|e| PackageError::Source(format!("could not save the package: {e}")))?;
        }
        let seconds = started.elapsed().as_secs_f64();
        Ok(PackageReport {
            package: result.clone(),
            source: bundle.to_path_buf(),
            rev,
            files_collected: collected.len() + trimmed.len(),
            collected,
            deduplicated,
            missing: missing.clone(),
            trimmed,
            bytes_copied,
            bytes_estimated: estimate,
            fonts_not_included: fonts(&doc),
            proxies_included: opts.include_proxies,
            seconds,
            mb_per_second: if seconds > 0.0 { bytes_copied as f64 / 1e6 / seconds } else { 0.0 },
        })
    })();
    let report = match staged {
        Ok(r) => r,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&partial);
            return Err(e);
        }
    };
    let finish = || -> Result<(), PackageError> {
        let text = serde_json::to_string_pretty(&report).unwrap_or_default();
        std::fs::write(partial.join(REPORT_FILE), text).map_err(io("could not write the package report"))?;
        if opts.zip {
            zip_folder(&partial, &result, cancel)?;
            let _ = std::fs::remove_dir_all(&partial);
        } else {
            crate::fsio::rename_with_retry(&partial, &opts.dest)
                .map_err(io(format!("could not move the package to {}", opts.dest.display())))?;
        }
        Ok(())
    };
    if let Err(e) = finish() {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(e);
    }
    progress(1.0);
    Ok(report)
}

/// Zips `dir` (its contents at the root of a folder named like the package) into `out`, via `<out>.partial`.
fn zip_folder(dir: &Path, out: &Path, cancel: &AtomicBool) -> Result<(), PackageError> {
    use zip::write::SimpleFileOptions;
    let tmp = with_suffix(out, ".partial");
    let root = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "package".into());
    let made = (|| -> Result<(), PackageError> {
        let f = std::fs::File::create(&tmp).map_err(io(format!("could not write {}", tmp.display())))?;
        let mut z = zip::ZipWriter::new(std::io::BufWriter::new(f));
        let files = bundle_files(dir, true)?;
        for (rel, _) in files {
            if cancel.load(Ordering::Relaxed) {
                return Err(PackageError::Cancelled);
            }
            // Media is already compressed; text compresses well.
            let text = [".json", ".tsx", ".jsonl", ".log", ".txt"].iter().any(|e| rel.ends_with(e));
            let method = if text { zip::CompressionMethod::Deflated } else { zip::CompressionMethod::Stored };
            let o = SimpleFileOptions::default().compression_method(method).large_file(true);
            z.start_file(format!("{root}/{rel}"), o)
                .map_err(|e| PackageError::Io { message: "could not write the zip".into(), source: e.into() })?;
            let mut src = std::fs::File::open(dir.join(&rel)).map_err(io(format!("could not read {rel}")))?;
            std::io::copy(&mut src, &mut z).map_err(io("could not write the zip"))?;
        }
        let mut w =
            z.finish().map_err(|e| PackageError::Io { message: "could not write the zip".into(), source: e.into() })?;
        w.flush().map_err(io("could not write the zip"))?;
        drop(w);
        crate::fsio::rename_with_retry(&tmp, out).map_err(io(format!("could not move the zip to {}", out.display())))
    })();
    if made.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_skips() {
        let mut taken = std::collections::BTreeSet::new();
        assert_eq!(unique_name(&mut taken, "A.mov"), "A.mov");
        assert_eq!(unique_name(&mut taken, "a.mov"), "a-2.mov");
        assert_eq!(unique_name(&mut taken, "a.mov"), "a-3.mov");
        assert!(skipped(".lock", false) && skipped("cache/pins/export-1.rev", true) && skipped("proxies/a.mp4", false));
        assert!(!skipped("proxies/a.mp4", true) && !skipped(".revs/log", false) && !skipped("project.json", false));
        assert_eq!(human(1_500_000_000), "1.5 GB");
        assert_eq!(with_suffix(Path::new("/x/Pack"), ".partial"), PathBuf::from("/x/Pack.partial"));
    }
}
