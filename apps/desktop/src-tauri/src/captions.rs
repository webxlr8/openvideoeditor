//! Captions (roadmap change 10): speech-model status and download, auto-captions from clip audio (offline
//! transcription, cached per media file in the bundle), and the caption style list. A captions run is one revision:
//! caption items on a Captions track, aligned to timeline time through each clip's trim and speed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use ove_core::Document;
use ove_core::ops::Op;

use ove_transcribe::{Model, Transcript, Word, models};
use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::AppState;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::projects::{ProjectView, edit, lock, serial};
use crate::worker::{self, relock};

fn bad(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::InvalidArgument, msg)
}

/// A speech model and whether it is on this computer.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CaptionModel {
    pub id: String,
    pub label: String,
    pub size_mb: u32,
    pub installed: bool,
    pub default: bool,
}

/// Progress of a captions job (model download, transcription, applying); `done` ends it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct CaptionJobProgress {
    /// download | audio | transcribe | apply | done
    pub stage: String,
    pub fraction: f64,
    pub message: String,
    pub done: bool,
    pub error: Option<String>,
    pub cancelled: bool,
    /// Caption items created (when done).
    pub captions: Option<u32>,
    pub language: Option<String>,
    pub seconds_taken: Option<f64>,
}

/// What to caption.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AutoCaptionRequest {
    /// Clips to transcribe; empty = every clip on the Main track (or every clip with sound).
    pub item_ids: Vec<String>,
    /// ISO 639-1 code, or None / "auto" to detect.
    pub language: Option<String>,
    /// tiny | base | small
    pub model: String,
    /// Caption style for the new items.
    pub preset_id: Option<String>,
    /// Replace captions already on the Captions track in the captioned range.
    pub replace: bool,
    /// Caption building limits (add-speakers-and-caption-tools D4); the defaults when absent.
    #[serde(default)]
    pub limits: Option<CaptionLimits>,
}

/// Caption building limits from the Captions panel.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CaptionLimits {
    pub max_words: Option<u32>,
    pub max_chars: Option<u32>,
    pub max_lines: Option<u32>,
    /// Seconds, 0–2.
    pub max_gap: Option<f64>,
    /// asWritten | upper | lower | sentence
    pub case: Option<String>,
}

impl CaptionLimits {
    pub fn options(&self) -> ove_transcribe::captions::CaptionOptions {
        let d = ove_transcribe::captions::CaptionOptions::default();
        ove_transcribe::captions::CaptionOptions {
            max_words: self.max_words.filter(|n| *n > 0).map(|n| n as usize),
            max_chars: self.max_chars.filter(|n| *n > 0).map_or(d.max_chars, |n| n as usize),
            max_lines: self.max_lines.filter(|n| *n > 0).map(|n| n as usize),
            max_gap_us: self.max_gap.map_or(d.max_gap_us, |g| (g.clamp(0.0, 2.0) * 1e6).round() as i64),
            case: self.case.as_deref().and_then(ove_transcribe::captions::TextCase::parse).unwrap_or(d.case),
            ..d
        }
    }
}

fn data_dir(app: &AppHandle) -> PathBuf {
    app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("openvideoeditor"))
}

fn job() -> &'static Mutex<Option<Arc<AtomicBool>>> {
    static J: OnceLock<Mutex<Option<Arc<AtomicBool>>>> = OnceLock::new();
    J.get_or_init(|| Mutex::new(None))
}

/// Claims the single captions job slot.
fn start_job() -> AppResult<Arc<AtomicBool>> {
    let mut slot = relock(job());
    if slot.is_some() {
        return Err(bad("Captions are already being made. Wait for them to finish or cancel."));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    *slot = Some(cancel.clone());
    Ok(cancel)
}

fn end_job() {
    *relock(job()) = None;
}

/// Ends a captions job when dropped, however its task ends (result, error, panic, or cancelled before it started):
/// frees the job slot and sends the final `done` event.
struct JobEnd {
    app: AppHandle,
    cancel: Arc<AtomicBool>,
    end: Option<CaptionJobProgress>,
}

impl Drop for JobEnd {
    fn drop(&mut self) {
        let end = self.end.take().unwrap_or_else(|| {
            if self.cancel.load(Ordering::SeqCst) {
                finished_with(ove_transcribe::TranscribeError::Cancelled)
            } else {
                CaptionJobProgress {
                    stage: "done".into(),
                    done: true,
                    error: Some("Captions stopped because of an internal error. Details are in the log.".into()),
                    ..Default::default()
                }
            }
        });
        end_job();
        let _ = end.emit(&self.app);
    }
}

/// Memory a transcription is planned with: the model loaded, plus decoding and recognition buffers.
fn transcription_mem(model: Model) -> u64 {
    model.size_bytes() * 2 + 128 * 1024 * 1024
}

/// The speech models (none ship with the app; each downloads on first use).
#[tauri::command]
#[specta::specta]
pub async fn caption_models(app: AppHandle) -> AppResult<Vec<CaptionModel>> {
    worker::blocking("caption_models", move || {
        let dir = models::model_dir(&data_dir(&app));
        Ok(Model::ALL
            .iter()
            .map(|m| CaptionModel {
                id: m.id().into(),
                label: m.label().into(),
                size_mb: (m.size_bytes() / 1_000_000) as u32,
                installed: models::is_installed(&dir, *m),
                default: *m == Model::Base,
            })
            .collect())
    })
    .await
}

/// The caption styles as JSON (`[{id, label, fontSize, textColor, highlightColor, animation, …}]`).
#[tauri::command]
#[specta::specta]
pub fn caption_presets() -> String {
    ove_render::captions_presets::presets_json().to_string()
}

/// Stops the running captions job (download or transcription).
#[tauri::command]
#[specta::specta]
pub fn cancel_captions() -> AppResult<()> {
    if let Some(c) = relock(job()).as_ref() {
        c.store(true, Ordering::SeqCst);
    }
    Ok(())
}

fn progress(app: &AppHandle, stage: &str, fraction: f64, message: impl Into<String>) {
    let _ =
        CaptionJobProgress { stage: stage.into(), fraction, message: message.into(), ..Default::default() }.emit(app);
}

fn ensure(app: &AppHandle, model: Model, cancel: &AtomicBool) -> Result<PathBuf, ove_transcribe::TranscribeError> {
    let dir = models::model_dir(&data_dir(app));
    let label = model.label();
    let mut last = -1i64;
    models::ensure_model(
        &dir,
        model,
        &mut |done, total| {
            let permille = (done * 1000 / total.max(1)) as i64;
            if permille != last {
                last = permille;
                progress(
                    app,
                    "download",
                    done as f64 / total.max(1) as f64,
                    format!("Downloading the {label} speech model ({} of {} MB)", done / 1_000_000, total / 1_000_000),
                );
            }
        },
        cancel,
    )
}

/// Downloads a speech model in the background (progress as `captionJobProgress`).
#[tauri::command]
#[specta::specta]
pub fn download_caption_model(app: AppHandle, model: String) -> AppResult<()> {
    let m = Model::parse(&model).ok_or_else(|| bad(format!("Unknown speech model {model:?}.")))?;
    let cancel = start_job()?;
    crate::worker::spawn_contained("caption model download", move || {
        let end = match ensure(&app, m, &cancel) {
            Ok(_) => CaptionJobProgress { stage: "done".into(), fraction: 1.0, done: true, ..Default::default() },
            Err(e) => finished_with(e),
        };
        end_job();
        let _ = end.emit(&app);
    })
    .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
    Ok(())
}

fn finished_with(e: ove_transcribe::TranscribeError) -> CaptionJobProgress {
    let cancelled = matches!(e, ove_transcribe::TranscribeError::Cancelled);
    CaptionJobProgress {
        stage: "done".into(),
        done: true,
        cancelled,
        error: (!cancelled).then(|| e.to_string()),
        ..Default::default()
    }
}

/// A clip whose sound is captioned (the shared timeline-transcript mapping, add-transcript-editing 1.3).
pub use ove_transcribe::timeline::{SourceClip, timeline_words};

/// The clips to caption: the given ids, else everything on the Main track, else every clip with sound.
pub fn source_clips(doc: &Document, bundle: &Path, ids: &[String]) -> AppResult<Vec<SourceClip>> {
    ove_transcribe::timeline::source_clips(doc, ids, &|m| ove_render::sources::media_path(doc, Some(bundle), m))
        .map_err(|e| {
            bad(match e {
                ove_transcribe::timeline::NoClips::Timeline => {
                    "There is no clip with sound to caption. Add a video or audio clip first."
                }
                ove_transcribe::timeline::NoClips::Selection => "The selected clips have no sound to caption.",
            })
        })
}

/// Ops that put the captions built from `words` (timeline times) with `limits` on the Captions track (the shared
/// caption builder and placement of the `caption_from_transcript` tool). Returns the ops and the caption count.
pub fn caption_ops(
    doc: &Document,
    words: &[Word],
    preset_id: Option<&str>,
    replace: bool,
    limits: &ove_transcribe::captions::CaptionOptions,
) -> (Vec<Op>, usize) {
    let built = ove_tools::tools::captions::build_for(doc, words, limits, preset_id);
    let n = built.captions.len();
    (ove_tools::tools::captions::caption_ops(doc, &built.captions, preset_id, replace, None), n)
}

/// Transcribes one media file (or takes the bundle's cached transcript).
fn transcript_for(
    app: &AppHandle,
    bundle: &Path,
    (model_path, model): (&Path, Model),
    (clip, content_id): (&SourceClip, Option<&str>),
    language: Option<&str>,
    cancel: &Arc<AtomicBool>,
    (index, count): (usize, usize),
) -> Result<Transcript, ove_transcribe::TranscribeError> {
    // Keyed by content id, so a moved or relinked file keeps its transcript. An entry under the older key (path,
    // size, time) that the migration on open has not moved yet is moved here.
    let legacy = ove_transcribe::cache::key(&clip.path, model.id(), language);
    let key = match content_id {
        Some(cid) => ove_transcribe::cache::content_key(cid, model.id(), language),
        None => legacy.clone(),
    };
    if let Some(t) = ove_transcribe::cache::load(bundle, &key) {
        return Ok(t);
    }
    if key != legacy
        && let Some(t) = ove_transcribe::cache::load(bundle, &legacy)
    {
        ove_transcribe::cache::store(bundle, &key, &t);
        return Ok(t);
    }
    let name = clip.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if cancel.load(Ordering::SeqCst) {
        return Err(ove_transcribe::TranscribeError::Cancelled);
    }
    let opts = ove_transcribe::Options {
        language: language.map(str::to_string),
        model_name: model.id().into(),
        ..Default::default()
    };
    let app2 = app.clone();
    let label = if count > 1 {
        format!("Transcribing {name} ({} of {count})", index + 1)
    } else {
        format!("Transcribing {name}")
    };
    let label2 = label.clone();
    progress(app, "transcribe", index as f64 / count as f64, label);
    // Decoded and recognised window by window, so a long recording never needs all of its audio in memory.
    let t = ove_transcribe::transcribe_file(
        model_path,
        &clip.path,
        &opts,
        move |pct| progress(&app2, "transcribe", (index as f64 + pct as f64 / 100.0) / count as f64, label2.clone()),
        cancel.clone(),
    )?;
    ove_transcribe::cache::store(bundle, &key, &t);
    Ok(t)
}

/// Makes captions from the sound of clips, in the background: downloads the model if needed, transcribes (offline),
/// and adds the caption items as one revision. Progress and the result arrive as `captionJobProgress` events.
#[tauri::command]
#[specta::specta]
pub async fn auto_caption(app: AppHandle, request: AutoCaptionRequest) -> AppResult<()> {
    worker::blocking("auto_caption", move || {
        let state = app.state::<AppState>();
        let state = &*state;
        let model =
            Model::parse(&request.model).ok_or_else(|| bad(format!("Unknown speech model {:?}.", request.model)))?;
        let (doc, bundle) = {
            let g = lock(&state.projects.open)?;
            let p = g.as_ref().ok_or_else(|| bad("Open a project first."))?;
            (p.doc().clone(), p.bundle().to_path_buf())
        };
        let clips = source_clips(&doc, &bundle, &request.item_ids)?;
        let content_ids: std::collections::HashMap<String, String> = doc
            .registry
            .values()
            .filter_map(|e| Some((e.media_id.clone(), e.fields.get("contentId")?.as_str()?.to_string())))
            .collect();
        let cancel = start_job()?;
        let language = request.language.clone().filter(|l| !l.is_empty() && l != "auto");
        let spec = ove_tasks::TaskSpec::new(
            "captions",
            format!("Captions ({} clip{})", clips.len(), if clips.len() == 1 { "" } else { "s" }),
            ove_tasks::Priority::Analysis,
            ove_tasks::Class::Inference,
        )
        .project(crate::tasks::project_key(&bundle))
        .memory(transcription_mem(model));
        let token = ove_tasks::CancelToken::from_shared(cancel.clone());
        let tasks = state.tasks.clone();
        let mut finish = JobEnd { app: app.clone(), cancel: cancel.clone(), end: None };
        tasks.submit_with(spec, token, move |ctx| {
            let started = std::time::Instant::now();
            let run = || -> Result<(usize, String), ove_transcribe::TranscribeError> {
                let model_path = ensure(&app, model, &cancel)?;
                // Removing the model in Settings → Storage waits until this job ends.
                let _in_use = models::lease(&models::model_dir(&data_dir(&app)), model);
                let mut words = Vec::new();
                let mut detected = String::new();
                for (i, clip) in clips.iter().enumerate() {
                    // Between clips: stops when cancelled, waits while background work is paused.
                    ctx.checkpoint().map_err(|_| ove_transcribe::TranscribeError::Cancelled)?;
                    match transcript_for(
                        &app,
                        &bundle,
                        (&model_path, model),
                        (clip, content_ids.get(&clip.media_id).map(String::as_str)),
                        language.as_deref(),
                        &cancel,
                        (i, clips.len()),
                    ) {
                        Ok(t) => {
                            if detected.is_empty() {
                                detected = t.language.clone();
                            }
                            words.extend(timeline_words(clip, &t));
                        }
                        // A clip without sound is skipped; the others still get captions.
                        Err(ove_transcribe::TranscribeError::NoAudio) => continue,
                        Err(e) => return Err(e),
                    }
                }
                words.sort_by_key(|w| w.start_us);
                progress(&app, "apply", 1.0, "Adding captions");
                let state = app.state::<AppState>();
                // The project may have changed while transcribing: build the ops on the current document.
                let doc = {
                    let g = lock(&state.projects.open).map_err(|e| ove_transcribe::TranscribeError::Io(e.message))?;
                    match g.as_ref() {
                        Some(p) if p.bundle() == bundle => p.doc().clone(),
                        _ => return Err(ove_transcribe::TranscribeError::Io("The project was closed.".into())),
                    }
                };
                let limits = request.limits.clone().unwrap_or_default().options();
                let (ops, n) = caption_ops(&doc, &words, request.preset_id.as_deref(), request.replace, &limits);
                if n > 0 {
                    edit(&app, &state, ops, "auto captions")
                        .map_err(|e| ove_transcribe::TranscribeError::Io(e.message))?;
                }
                Ok((n, detected))
            };
            let result = run();
            let outcome = match &result {
                Ok(_) => Ok(()),
                Err(ove_transcribe::TranscribeError::Cancelled) => Err(ove_tasks::TaskError::Cancelled),
                Err(e) => Err(ove_tasks::TaskError::Failed(e.to_string())),
            };
            finish.end = Some(match result {
                Ok((n, language)) => {
                    tracing::info!(captions = n, seconds = started.elapsed().as_secs_f64(), "auto captions finished");
                    CaptionJobProgress {
                        stage: "done".into(),
                        fraction: 1.0,
                        done: true,
                        captions: Some(n as u32),
                        language: (!language.is_empty()).then_some(language),
                        seconds_taken: Some(started.elapsed().as_secs_f64()),
                        message: if n == 0 { "No speech was found.".into() } else { String::new() },
                        ..Default::default()
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %e, "auto captions did not finish");
                    finished_with(e)
                }
            });
            // `finish` drops here (or while unwinding): frees the slot and sends the final event.
            drop(finish);
            outcome
        });
        Ok(())
    })
    .await
}

/// Applies a caption style to caption items (all of them when `item_ids` is empty), clearing per-item overrides of
/// size and colours so the style shows as designed. One revision.
#[tauri::command]
#[specta::specta]
pub async fn apply_caption_style(app: AppHandle, preset_id: String, item_ids: Vec<String>) -> AppResult<ProjectView> {
    serial(&app, "apply_caption_style", move |app, state| {
        let preset = ove_render::captions_presets::preset(&preset_id)
            .ok_or_else(|| bad(format!("Unknown caption style {preset_id:?}.")))?;
        let ids: Vec<String> = {
            let g = lock(&state.projects.open)?;
            let p = g.as_ref().ok_or_else(|| bad("Open a project first."))?;
            let doc = p.doc();
            doc.project
                .items
                .values()
                .filter(|i| i.kind == "caption" && (item_ids.is_empty() || item_ids.contains(&i.id)))
                .map(|i| i.id.clone())
                .collect()
        };
        if ids.is_empty() {
            return Err(bad("There are no captions to style yet."));
        }
        let ops = style_ops(&ids, preset.id);
        edit(app, state, ops, &format!("caption style {}", preset.label.to_lowercase()))
    })
    .await
}

/// Imports an SRT or WebVTT file as a new caption track (one revision). `path: None` asks with an open dialog;
/// `None` when cancelled.
#[tauri::command]
#[specta::specta]
pub async fn import_subtitles_file(app: AppHandle, path: Option<String>) -> AppResult<Option<ProjectView>> {
    use tauri_plugin_dialog::DialogExt;
    let path = match path {
        Some(p) => PathBuf::from(p),
        None => {
            let a = app.clone();
            let picked = worker::blocking("pick_subtitles", move || {
                Ok(match crate::scripted_dialogs::open() {
                    Some(paths) => paths.into_iter().next(),
                    None => a
                        .dialog()
                        .file()
                        .add_filter("Subtitles", &["srt", "vtt"])
                        .blocking_pick_file()
                        .and_then(|p| p.into_path().ok()),
                })
            })
            .await?;
            match picked {
                Some(p) => p,
                None => return Ok(None),
            }
        }
    };
    serial(&app, "import_subtitles_file", move |app, state| {
        let mut a = serde_json::Map::new();
        a.insert("file".into(), json!(path.display().to_string()));
        let (_, view) = crate::transcript::run(app, state, "import_subtitles", &a)?;
        Ok(view)
    })
    .await
}

/// Writes the first caption track as SRT or WebVTT (`format` srt | vtt), with WebVTT word timestamps when asked.
/// `path: None` asks with a save dialog. Returns the path written, or `None` when cancelled.
#[tauri::command]
#[specta::specta]
pub async fn export_subtitles_file(
    app: AppHandle,
    format: String,
    path: Option<String>,
    word_timestamps: bool,
) -> AppResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let ext = if format == "vtt" { "vtt" } else { "srt" };
    let path = match path {
        Some(p) => PathBuf::from(p),
        None => {
            let a = app.clone();
            let name = format!("captions.{ext}");
            let picked = worker::blocking("pick_subtitles_out", move || {
                Ok(match crate::scripted_dialogs::save(&name) {
                    Some(scripted) => scripted,
                    None => a
                        .dialog()
                        .file()
                        .add_filter(if ext == "vtt" { "WebVTT" } else { "SubRip" }, &[ext])
                        .set_file_name(&name)
                        .blocking_save_file()
                        .and_then(|p| p.into_path().ok()),
                })
            })
            .await?;
            match picked {
                Some(p) => p,
                None => return Ok(None),
            }
        }
    };
    serial(&app, "export_subtitles_file", move |app, state| {
        let mut a = serde_json::Map::new();
        a.insert("out".into(), json!(path.display().to_string()));
        a.insert("format".into(), json!(ext));
        a.insert("wordTimestamps".into(), json!(word_timestamps));
        crate::transcript::run(app, state, "export_subtitles", &a)?;
        Ok(Some(path.display().to_string()))
    })
    .await
}

fn preview_cache() -> &'static Mutex<std::collections::HashMap<String, Vec<String>>> {
    static C: OnceLock<Mutex<std::collections::HashMap<String, Vec<String>>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

fn png_data_url(img: &ove_render::Rgba) -> Option<String> {
    use base64::Engine;
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.w, img.h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().ok()?.write_image_data(&img.data).ok()?;
    }
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

/// A caption style's gallery preview (add-speakers-and-caption-tools D6): the frames of a short sample caption drawn
/// by the export renderer at the project's aspect, as PNG data URLs for the gallery to loop. Cached per style and
/// aspect.
#[tauri::command]
#[specta::specta]
pub async fn caption_preview(preset_id: String, aspect: String) -> AppResult<Vec<String>> {
    worker::blocking("caption_preview", move || {
        if ove_render::captions_presets::preset(&preset_id).is_none() {
            return Err(bad(format!("Unknown caption style {preset_id:?}.")));
        }
        let aspect = if ove_core::schema::ASPECT_RATIOS.contains(&aspect.as_str()) { aspect } else { "16:9".into() };
        let key = format!("{preset_id}@{aspect}");
        if let Some(v) = relock(preview_cache()).get(&key) {
            return Ok(v.clone());
        }
        let frames: Vec<String> =
            ove_render::caption_preview::frames(&preset_id, &aspect, 180).iter().filter_map(png_data_url).collect();
        relock(preview_cache()).insert(key, frames.clone());
        Ok(frames)
    })
    .await
}

pub fn style_ops(ids: &[String], preset_id: &str) -> Vec<Op> {
    let overrides = ["captionFontSize", "captionTextColor", "captionHighlightColor", "captionPosition"];
    ids.iter()
        .flat_map(|id| {
            let mut set = serde_json::Map::new();
            set.insert("captionPresetId".into(), preset_id.into());
            [
                Op::UnsetItemFields { id: id.clone(), fields: overrides.iter().map(|s| s.to_string()).collect() },
                Op::UpdateItem { id: id.clone(), set },
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ove_core::ops::apply_batch;

    fn doc() -> Document {
        let mut ops = crate::projects::default_tracks();
        ops.push(Op::AddMedia {
            media: json!({"id": "m", "data": {"type": "video", "fileName": "talk.mp4", "duration": 60, "hasAudio": true}}),
            entry: Some(json!({"mediaId": "m", "nativePath": "/media/talk.mp4", "ownedByBundle": false})),
        });
        // Plays source 2 s – 8 s at double speed from timeline 10 s to 13 s.
        ops.push(Op::AddItem {
            item: json!({"id": "v", "trackId": "t_main", "type": "video", "startTime": 10, "endTime": 13,
                "mediaItemId": "m", "trimStart": 2, "playbackSpeed": 2}),
        });
        ops.push(Op::AddItem {
            item: json!({"id": "old", "trackId": "t_captions", "type": "caption", "startTime": 10, "endTime": 11,
                "captionText": "old"}),
        });
        apply_batch(&Document::new("p", "p", 1), &ops).unwrap().doc
    }

    fn w(t: &str, s: f64, e: f64) -> Word {
        Word { text: t.into(), start_us: (s * 1e6) as i64, end_us: (e * 1e6) as i64, confidence: 0.9 }
    }

    fn transcript() -> Transcript {
        Transcript {
            language: "en".into(),
            model: "base".into(),
            words: vec![
                w("Before", 0.5, 1.0),
                w("Hello", 2.5, 3.0),
                w("there.", 3.0, 3.5),
                w("Second", 6.0, 6.6),
                w("line", 6.6, 7.0),
                w("After", 9.0, 9.5),
            ],
            duration_us: 60_000_000,
        }
    }

    // `words_follow_trim_and_speed` moved to `ove_transcribe::timeline` with the mapping (add-transcript-editing 1.3).

    #[test]
    fn captions_are_one_revision_on_the_captions_track() {
        let d = doc();
        let clips = source_clips(&d, Path::new("/bundle"), &["v".into()]).unwrap();
        let words = timeline_words(&clips[0], &transcript());
        let (ops, n) = caption_ops(&d, &words, Some("word-pop"), true, &Default::default());
        assert_eq!(n, 2, "a sentence break makes two captions");
        let after = apply_batch(&d, &ops).unwrap().doc;
        let caps = after.items_on_track("t_captions");
        assert_eq!(caps.len(), 2, "the overlapping old caption was replaced");
        assert_eq!(caps[0].start, 10_250_000);
        assert_eq!(caps[0].fields["captionText"], "Hello there.");
        assert_eq!(caps[0].fields["captionPresetId"], "word-pop");
        let timings = &caps[1].fields["captionSegments"][0]["wordTimings"];
        assert_eq!(timings[0]["word"], "Second");
        assert_eq!(timings[0]["start"], 0.0, "word times are relative to the item");
        // Without replace, the new captions go on a new track and the old one stays.
        let (ops, _) = caption_ops(&d, &words, None, false, &Default::default());
        let after = apply_batch(&d, &ops).unwrap().doc;
        assert_eq!(after.items_on_track("t_captions").len(), 1);
        assert_eq!(after.project.tracks.iter().filter(|t| t.kind == "caption").count(), 2);
        // Styling clears overrides.
        let styled = apply_batch(&after, &style_ops(&["old".into()], "classic")).unwrap().doc;
        assert_eq!(styled.item("old").unwrap().fields["captionPresetId"], "classic");
    }

    #[test]
    fn nothing_to_caption_is_explained() {
        let d = apply_batch(&Document::new("p", "p", 1), &crate::projects::default_tracks()).unwrap().doc;
        let e = source_clips(&d, Path::new("/b"), &[]).unwrap_err();
        assert!(e.message.contains("no clip with sound"));
    }
}
