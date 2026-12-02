//! `package_project` (improve-interchange-and-packaging, design D7–D8): queues a project package in the export queue,
//! and the package runner the queue's worker calls for it, with trim to used through the export pipeline.

use crate::ctx::ToolCtx;
use crate::fail::Fail;
use crate::receipt::Receipt;
use crate::spec::Kind::{Bool, Num, Str};
use crate::spec::{Arg, Args, arg, req};

pub const PACKAGE_PROJECT_ABOUT: &str = "Copy a project and every media file it uses into one folder that opens on another computer (media deduplicated by content; offline files listed). Runs in the export queue: returns a job id (follow it with job_status), or with `wait` the package path and report.";
pub const PACKAGE_PROJECT_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("dest", Str, "The package folder to create (must not exist)"),
    arg("trim_to_used", Bool, "Copy only the used ranges of video and audio files, plus handles"),
    arg("handles", Num, "Seconds kept each side of a used range when trimming (default 2)"),
    arg("include_proxies", Bool, "Copy the project's proxies too"),
    arg("zip", Bool, "Write <dest>.zip instead of a folder"),
    arg("strict", Bool, "Fail when any media file is offline"),
    arg("wait", Bool, "Return when the package is done, with its report"),
];

#[cfg(feature = "media")]
mod imp {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    use ove_core::model::Document;
    use ove_core::ops::{Op, apply_batch};
    use ove_render::export::{
        AudioCodec, AudioSettings, Container, ExportSettings, Fps, Size, VideoCodec, VideoSettings,
    };
    use ove_render::queue::{ExportJob, PackageOutcome, PackageSpec};
    use ove_store::package::{PackageOptions, TrimRequest, Trimmed};
    use serde_json::json;

    use super::*;
    use crate::tools::export_queue::{
        ensure_worker, finished_receipt, job_json, pin_key, queue, requested_by, wait_job,
    };

    pub fn package_project(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
        let dest = PathBuf::from(a.req_str("dest")?);
        let dest = std::path::absolute(&dest).unwrap_or(dest);
        let spec = PackageSpec {
            dest: dest.clone(),
            trim_to_used: a.bool("trim_to_used"),
            handles: a.f64("handles").unwrap_or(2.0),
            include_proxies: a.bool("include_proxies"),
            zip: a.bool("zip"),
            strict: a.bool("strict"),
        };
        if !(0.0..=600.0).contains(&spec.handles) {
            return Err(Fail::new("argument.invalid", "handles must be 0 to 600 seconds"));
        }
        let opts = options(&spec);
        // Refused at once, before a job exists: a destination that exists, and (strict) offline media.
        let result = opts.result_path();
        if result.exists() || dest.exists() {
            return Err(Fail::new(
                "package.destinationExists",
                format!("{} already exists; choose another destination", result.display()),
            ));
        }
        let bundle = ctx.bundle(a.project())?;
        let (doc, bundle, rev) = crate::ctx::snapshot(ctx, &bundle)?;
        if spec.strict {
            let offline: Vec<String> = ove_store::media::media_status(&bundle, &doc)
                .into_iter()
                .filter(|s| s.state == ove_store::media::MediaState::Offline)
                .map(|s| s.path.display().to_string())
                .collect();
            if !offline.is_empty() {
                return Err(Fail::new(
                    "package.missingMedia",
                    format!("media is offline, so the strict package was not made: {}", offline.join(", ")),
                ));
            }
        }
        let q = queue()?;
        let job = q
            .enqueue_package(&bundle, &doc.project.name, rev, spec, &requested_by(ctx))
            .map_err(|e| Fail::new("export.queue", format!("could not queue the package: {e}")))?;
        if let Err(e) = ove_store::pins::pin(&bundle, &pin_key(&job), rev) {
            tracing::warn!(job = %job.id, error = %e, "could not pin the package's revision");
        }
        ensure_worker(&q)?;
        if !a.bool("wait") {
            let text = format!(
                "{} queued (package of {} → {}); follow it with job_status {{\"job_id\": \"{}\"}}",
                job.id,
                doc.project.name,
                result.display(),
                job.id
            );
            return Ok(Receipt::new(job_json(&job), text));
        }
        let done = wait_job(ctx, &q, &job.id, std::time::Duration::from_secs(24 * 3600))?;
        finished_receipt(done)
    }

    pub fn options(spec: &PackageSpec) -> PackageOptions {
        PackageOptions {
            trim_to_used: spec.trim_to_used,
            handles: spec.handles,
            include_proxies: spec.include_proxies,
            zip: spec.zip,
            strict: spec.strict,
            ..PackageOptions::new(&spec.dest)
        }
    }

    /// The queue worker's package runner.
    pub fn run(job: &ExportJob, cancel: &AtomicBool, progress: &mut dyn FnMut(f64)) -> PackageOutcome {
        let Some(spec) = job.package.as_ref() else {
            return Err(("package.invalid".into(), "not a package job".into()));
        };
        if !job.project.is_dir() {
            return Err((
                "package.source".into(),
                format!("project not found: {} (moved or deleted?)", job.project.display()),
            ));
        }
        let opts = options(spec);
        let mut trimmer = trim;
        let r = ove_store::package::package(
            &job.project,
            &opts,
            cancel,
            progress,
            Some(&mut trimmer),
            ove_core::revision::Source::Cli,
        );
        match r {
            Ok(report) => Ok(serde_json::to_value(&report).unwrap_or_default()),
            Err(e) => Err((e.code().to_string(), e.to_string())),
        }
    }

    /// Writes one used range of a file through the export pipeline: ProRes 422 HQ with 24-bit PCM sound in a MOV
    /// for video, 24-bit WAV for sound only, at the source's own size and rate.
    pub fn trim(r: &TrimRequest, cancel: &AtomicBool) -> Result<Trimmed, String> {
        let info = ove_media::probe(&r.source).map_err(|e| format!("could not read {}: {e}", r.source.display()))?;
        let video = info.video.as_ref().filter(|_| r.video);
        let (w, h) = video.map(|v| (v.width, v.height)).unwrap_or((16, 16));
        let fps = video.and_then(|v| v.frame_rate.as_f64()).filter(|f| *f > 0.0).unwrap_or(30.0);
        let aspect = if h > w { "9:16" } else { "16:9" };
        let out = if video.is_some() { r.out.with_extension("mov") } else { r.out.with_extension("wav") };
        let dur = (r.end - r.start).max(1);
        let has_audio = info.audio.is_some();
        let item = json!({
            "id": "i", "trackId": "t", "type": if video.is_some() { "video" } else { "audio" },
            "startTime": ove_core::time::micros_to_json(0), "endTime": ove_core::time::micros_to_json(dur),
            "mediaItemId": "m", "trimStart": ove_core::time::micros_to_json(r.start), "autoReframe": false,
        });
        let ops: Vec<Op> = serde_json::from_value(json!([
            {"op": "setAspectRatio", "aspectRatio": aspect},
            {"op": "addTrack", "track": {"id": "t", "name": "T", "order": 0, "type": if video.is_some() { "video" } else { "audio" }}},
            {"op": "addMedia", "media": {"id": "m", "data": {"type": if video.is_some() { "video" } else { "audio" },
                "duration": info.duration_us.unwrap_or(r.end) as f64 / 1e6, "width": w, "height": h, "hasAudio": has_audio}},
             "entry": {"mediaId": "m", "nativePath": r.source.display().to_string(), "ownedByBundle": false}},
            {"op": "addItem", "item": item}
        ]))
        .map_err(|e| e.to_string())?;
        let doc = apply_batch(&Document::new("trim", "trim", 0), &ops).map_err(|e| e.to_string())?.doc;
        let pcm = AudioSettings { codec: AudioCodec::Pcm, bit_depth: Some(24), ..AudioSettings::default() };
        let settings = ExportSettings {
            container: if video.is_some() { Container::Mov } else { Container::Wav },
            video: video.map(|_| VideoSettings { codec: VideoCodec::Prores, ..VideoSettings::default() }),
            audio: has_audio.then_some(pcm),
            size: Size::Height(h & !1),
            fps: Fps::Rate(fps.round().max(1.0) as u32),
            ..ExportSettings::default()
        };
        ove_render::export::export(&doc, None::<&Path>, &out, &settings, cancel, |_| {}).map_err(|e| e.to_string())?;
        Ok(Trimmed { path: out, start: r.start, duration: dur })
    }
}

#[cfg(feature = "media")]
pub use imp::{package_project, run};

#[cfg(not(feature = "media"))]
pub fn package_project(_: &mut dyn ToolCtx, _: &Args) -> Result<Receipt, Fail> {
    Err(Fail::new("export.unavailable", "this build of ove has no export queue; build it with `--features media`"))
}
