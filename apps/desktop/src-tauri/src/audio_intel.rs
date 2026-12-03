//! Audio intelligence in the editor (add-audio-intelligence): the timeline's "Synchronise selection" command lines up
//! the selected recordings against one of them, with the same planner the `sync_items` tool uses, as one revision,
//! and returns a summary per item.

use std::collections::BTreeMap;

use ove_analyze::sync::SyncParams;
use ove_analyze::sync_place::{self, BundleAudio, Mode};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::projects::{ProjectView, edit, lock, serial};

/// What to synchronise.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncRequest {
    /// The item the others line up against (usually the camera).
    pub reference: String,
    pub targets: Vec<String>,
    /// auto | timecode | audio
    pub mode: String,
}

/// One item's outcome.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncTargetView {
    pub item: String,
    /// placed | unmatched | refused
    pub status: String,
    /// timecode | audio
    pub method: Option<String>,
    pub confidence: f64,
    /// Timeline move, seconds.
    pub moved_by: Option<f64>,
    pub drift_ppm: Option<f64>,
    pub drift_applied: Option<bool>,
    pub reason: Option<String>,
}

/// The new project state and what happened to each item.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncOutcome {
    pub view: ProjectView,
    /// One line for people: how many items moved and why the others did not.
    pub summary: String,
    pub targets: Vec<SyncTargetView>,
}

fn summary_line(plan: &sync_place::SyncPlan) -> String {
    let mut parts = vec![format!(
        "Synchronised {} of {} item{}",
        plan.placed,
        plan.targets.len(),
        if plan.targets.len() == 1 { "" } else { "s" }
    )];
    for t in &plan.targets {
        if t.status == "placed" {
            if let (Some(ppm), Some(true)) = (t.drift_ppm, t.drift_applied) {
                parts.push(format!("{}: drift {ppm:+.0} ppm corrected", t.item));
            }
        } else {
            parts.push(format!("{}: {}", t.item, t.reason.as_deref().unwrap_or(t.status)));
        }
    }
    parts.join(" · ")
}

/// Lines up the targets against the reference as one revision.
#[tauri::command]
#[specta::specta]
pub async fn sync_items(app: AppHandle, request: SyncRequest) -> AppResult<SyncOutcome> {
    serial(&app, "sync_items", move |app, state| {
        let mode = Mode::parse(&request.mode)
            .ok_or_else(|| AppError::new(ErrorCode::InvalidArgument, "The sync mode is auto, timecode or audio."))?;
        let plan = {
            let g = lock(&state.projects.open)?;
            let project = g.as_ref().ok_or_else(|| AppError::new(ErrorCode::NotFound, "No project is open."))?;
            let doc = project.doc();
            let files: BTreeMap<_, _> = doc
                .registry
                .iter()
                .map(|(id, e)| {
                    let path = ove_store::media::resolve_media_path(project.bundle(), &e.native_path);
                    (id.clone(), (path, e.fields.get("contentId").and_then(|v| v.as_str()).map(str::to_string)))
                })
                .collect();
            let mut media = BundleAudio::new(project.bundle(), files);
            sync_place::plan(doc, &request.reference, &request.targets, mode, &SyncParams::default(), &mut media)
                .map_err(|e| AppError::new(ErrorCode::InvalidArgument, format!("Cannot synchronise: {e}.")))?
        };
        let summary = summary_line(&plan);
        if plan.placed == 0 {
            return Err(AppError::new(ErrorCode::InvalidArgument, format!("Nothing was synchronised. {summary}")));
        }
        let targets = plan
            .targets
            .iter()
            .map(|t| SyncTargetView {
                item: t.item.clone(),
                status: t.status.to_string(),
                method: t.method.map(str::to_string),
                confidence: t.confidence,
                moved_by: t.moved_by,
                drift_ppm: t.drift_ppm,
                drift_applied: t.drift_applied,
                reason: t.reason.clone(),
            })
            .collect();
        let label = format!("synchronise {} item{}", plan.placed, if plan.placed == 1 { "" } else { "s" });
        let view = if plan.ops.is_empty() {
            let g = lock(&state.projects.open)?;
            let project = g.as_ref().ok_or_else(|| AppError::new(ErrorCode::NotFound, "No project is open."))?;
            crate::projects::view(project)
        } else {
            edit(app, state, plan.ops, &label)?
        };
        Ok(SyncOutcome { view, summary, targets })
    })
    .await
}

/// One music item's beats on the timeline.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ItemBeats {
    pub item: String,
    /// Timeline seconds.
    pub beats: Vec<f64>,
    pub downbeats: Vec<f64>,
}

/// Beats of the audio items, for "Snap to beats".
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TimelineBeats {
    pub items: Vec<ItemBeats>,
    /// True when some item has no cached beats and the beat model is not installed.
    pub model_missing: bool,
}

/// The beats of every audio item in timeline seconds: cached results, else detected with the local beat model (never
/// downloaded). Nothing is written into the project.
#[tauri::command]
#[specta::specta]
pub async fn timeline_beats(app: AppHandle) -> AppResult<TimelineBeats> {
    use ove_tools::tools::audio_intel::{MediaBeats, media_beats};
    serial(&app, "timeline_beats", move |_app, state| {
        let (doc, bundle) = {
            let g = lock(&state.projects.open)?;
            let project = g.as_ref().ok_or_else(|| AppError::new(ErrorCode::NotFound, "No project is open."))?;
            (project.doc().clone(), project.bundle().to_path_buf())
        };
        let mut items = Vec::new();
        let mut model_missing = false;
        let mut by_media: BTreeMap<String, Option<ove_analyze::beats::BeatAnalysis>> = BTreeMap::new();
        for item in doc.project.items.values().filter(|i| i.kind == "audio") {
            let Some(media) = item.media_id() else { continue };
            if !by_media.contains_key(media) {
                let a = match media_beats(&doc, &bundle, media) {
                    Ok(MediaBeats::Ready { analysis, .. }) => Some(analysis),
                    Ok(MediaBeats::NotInstalled { .. }) => {
                        model_missing = true;
                        None
                    }
                    Err(_) => None,
                };
                by_media.insert(media.to_string(), a);
            }
            if let Some(Some(a)) = by_media.get(media) {
                items.push(ItemBeats {
                    item: item.id.clone(),
                    beats: ove_analyze::beats::to_timeline(item, &a.beats),
                    downbeats: ove_analyze::beats::to_timeline(item, &a.downbeats),
                });
            }
        }
        Ok(TimelineBeats { items, model_missing })
    })
    .await
}

/// The media files that need a cleaned copy: online media used by an item with a denoise amount above 0 and no
/// cached cleaned copy yet, as (content id, file, seconds).
pub fn denoise_needed(
    bundle: &std::path::Path,
    doc: &ove_core::Document,
    online: &std::collections::BTreeSet<&str>,
) -> Vec<(String, std::path::PathBuf, f64)> {
    let mut seen = std::collections::BTreeSet::new();
    doc.project
        .items
        .values()
        .filter(|i| i.fields.get("denoise").and_then(serde_json::Value::as_f64).is_some_and(|d| d > 0.0))
        .filter_map(|i| {
            let mid = i.media_id()?;
            let e = doc.registry.get(mid).filter(|_| online.contains(mid))?;
            let cid = e.fields.get("contentId")?.as_str()?.to_string();
            if !seen.insert(cid.clone()) || ove_tools::tools::audio_intel::wet_path(bundle, &cid).is_file() {
                return None;
            }
            let secs = doc.project.media.get(mid).and_then(|m| m.data()?.get("duration")?.as_f64()).unwrap_or(60.0);
            Some((cid, ove_store::media::resolve_media_path(bundle, &e.native_path), secs))
        })
        .collect()
}

/// Queues the speech clean-up bake of each media file (an analysis task, inference class): the cleaned copy is
/// written once to `cache/audio/<contentId>_dfn3.flac`. A file whose bake already exists is not repeated.
pub fn queue_denoise(
    scheduler: &ove_tasks::Scheduler,
    project: &str,
    bundle: &std::path::Path,
    needed: Vec<(String, std::path::PathBuf, f64)>,
    done: impl Fn(&str, bool) + Send + Sync + Clone + 'static,
) {
    use ove_tasks::{Class, Priority, TaskError, TaskSpec};
    for (cid, source, secs) in needed {
        let name = source.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let out = ove_tools::tools::audio_intel::wet_path(bundle, &cid);
        // Decoded sound, spectrum and model buffers: about 12 times the 32-bit samples.
        let memory = ((secs.max(1.0) * 48_000.0 * 4.0 * 12.0) as u64).max(64 * 1024 * 1024);
        let spec = TaskSpec::new("denoise", format!("Denoise: {name}"), Priority::Analysis, Class::Inference)
            .project(project)
            .memory(memory)
            .key(format!("denoise:{}", out.display()));
        let done = done.clone();
        scheduler.submit(spec, move |ctx| {
            if out.is_file() {
                done(&cid, true);
                return Ok(());
            }
            let r = ove_tools::tools::audio_intel::bake_denoise(&source, &out, &mut |f| {
                ctx.progress(f);
                ctx.checkpoint().is_ok()
            });
            match r {
                Ok(Some(_)) => {
                    done(&cid, true);
                    Ok(())
                }
                Ok(None) => Err(TaskError::Cancelled),
                Err(e) => {
                    done(&cid, false);
                    Err(TaskError::Failed(format!("The sound of “{name}” could not be cleaned: {}", e.message)))
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use ove_core::model::Document;
    use ove_core::ops::{Op, apply_batch};
    use serde_json::json;

    use super::*;

    fn doc(path: &std::path::Path, cid: &str, amounts: &[f64]) -> Document {
        let mut ops = vec![
            json!({"op": "addTrack", "track": {"id": "a", "name": "A", "order": 0, "type": "audio"}}),
            json!({"op": "addMedia", "media": {"id": "m", "data": {"type": "audio", "fileName": "talk.wav", "duration": 2, "hasAudio": true}},
                "entry": {"mediaId": "m", "nativePath": path.display().to_string(), "ownedByBundle": false, "contentId": cid}}),
        ];
        for (k, d) in amounts.iter().enumerate() {
            ops.push(json!({"op": "addItem", "item": {"id": format!("i{k}"), "trackId": "a", "type": "audio",
                "startTime": k as f64 * 2.0, "endTime": k as f64 * 2.0 + 2.0, "mediaItemId": "m", "denoise": d}}));
        }
        let ops: Vec<Op> = serde_json::from_value(serde_json::Value::Array(ops)).unwrap();
        apply_batch(&Document::new("p", "t", 1), &ops).unwrap().doc
    }

    #[test]
    fn only_media_with_a_denoise_amount_and_no_cleaned_copy_is_baked() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("p.ove");
        let file = crate::waveforms::testing::wav(dir.path(), "talk.wav", 440.0, 0.5, 2.0);
        let online: BTreeSet<&str> = ["m"].into_iter().collect();
        assert!(denoise_needed(&bundle, &doc(&file, "cid1", &[0.0]), &online).is_empty());
        let d = doc(&file, "cid1", &[70.0, 30.0]);
        assert_eq!(denoise_needed(&bundle, &d, &online).len(), 1, "one bake per media");
        assert!(denoise_needed(&bundle, &d, &BTreeSet::new()).is_empty(), "offline media waits");
        let wet = ove_tools::tools::audio_intel::wet_path(&bundle, "cid1");
        std::fs::create_dir_all(wet.parent().unwrap()).unwrap();
        std::fs::write(&wet, b"x").unwrap();
        assert!(denoise_needed(&bundle, &d, &online).is_empty(), "a cleaned copy is not made again");
    }

    #[test]
    fn the_bake_runs_as_a_background_task() {
        let models = std::env::var_os("OVE_MODELS_DIR").map(std::path::PathBuf::from);
        if !models.is_some_and(|m| m.join("deepfilternet3").exists())
            || std::env::var_os("OVE_ONNXRUNTIME_LIB").is_none()
        {
            eprintln!("skipped: install deepfilternet3 in OVE_MODELS_DIR and set OVE_ONNXRUNTIME_LIB");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("p.ove");
        let file = crate::waveforms::testing::wav(dir.path(), "talk.wav", 440.0, 0.5, 2.0);
        let online: BTreeSet<&str> = ["m"].into_iter().collect();
        let needed = denoise_needed(&bundle, &doc(&file, "cid2", &[70.0]), &online);
        let s = crate::tasks::testing::scheduler();
        let (tx, rx) = channel();
        let tx = std::sync::Arc::new(std::sync::Mutex::new(tx));
        queue_denoise(&s, "p", &bundle, needed, move |cid, ok| {
            let _ = tx.lock().map(|t| t.send((cid.to_string(), ok)));
        });
        let (cid, ok) = rx.recv_timeout(Duration::from_secs(60)).expect("the bake finishes");
        assert_eq!((cid.as_str(), ok), ("cid2", true));
        assert!(ove_tools::tools::audio_intel::wet_path(&bundle, "cid2").is_file());
    }
}
