//! Preprocessing for generation (change extend-ai-generation-actions, D4) with the shared renderer: a clip's visible
//! range of its media, a span of the timeline as it plays (effects and captions included), or one composited frame,
//! downscaled and written in the encoding the model accepts.

#[cfg(feature = "media")]
use std::path::Path;

#[cfg(feature = "media")]
use ove_generate::GenError;
use ove_generate::prep::Preparer;
#[cfg(feature = "media")]
use ove_generate::prep::{PrepSource, PrepSpec};

/// The renderer-backed [`Preparer`] (media builds); without media support every step is refused.
pub fn preparer() -> Box<dyn Preparer> {
    #[cfg(feature = "media")]
    {
        Box::new(imp::RenderPrep)
    }
    #[cfg(not(feature = "media"))]
    {
        Box::new(ove_generate::prep::NoPrep)
    }
}

/// The aspect of `w`×`h` among those the canvas knows (the nearest ratio).
pub fn nearest_aspect(w: u32, h: u32) -> &'static str {
    let r = w as f64 / h.max(1) as f64;
    let known: [(&str, f64); 6] =
        [("16:9", 16.0 / 9.0), ("9:16", 9.0 / 16.0), ("1:1", 1.0), ("4:5", 0.8), ("4:3", 4.0 / 3.0), ("3:4", 0.75)];
    known.iter().min_by(|a, b| (a.1 - r).abs().total_cmp(&(b.1 - r).abs())).map_or("16:9", |k| k.0)
}

#[cfg(feature = "media")]
/// The export height that keeps the short side at most `max_short` for a canvas of `aspect` (0: the canvas's own).
pub fn height_for(aspect: &str, max_short: u32, own_height: u32) -> u32 {
    let (rw, rh) = ove_render::eval::reference_size(aspect);
    let own = own_height.max(2);
    if max_short == 0 {
        return own & !1;
    }
    let short_now = if rw < rh { rw as f64 * own as f64 / rh as f64 } else { own as f64 };
    let scale = (max_short as f64 / short_now).min(1.0);
    ((own as f64 * scale).round() as u32).max(2) & !1
}

#[cfg(feature = "media")]
fn fail(e: impl std::fmt::Display) -> GenError {
    GenError::new("prep.failed", format!("could not prepare the clip: {e}"))
}

#[cfg(feature = "media")]
mod imp {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use ove_core::model::Document;
    use ove_core::ops::{Op, apply_batch};
    use ove_render::export::{AudioCodec, AudioSettings, Container, ExportSettings, Fps, Size, VideoSettings};
    use serde_json::{Value, json};

    use super::*;

    pub struct RenderPrep;

    fn open_doc(bundle: &Path) -> Result<Document, GenError> {
        let p = ove_store::project::Project::open(
            bundle,
            ove_store::project::Mode::ReadOnly,
            Arc::new(ove_core::SystemClock),
        )
        .map_err(fail)?;
        Ok(p.doc().clone())
    }

    fn settings(spec: &PrepSpec, aspect: &str, max_short: u32, range: Option<[f64; 2]>) -> ExportSettings {
        if spec.audio_only() {
            let (container, codec) = if spec.encoding == "wav" {
                (Container::Wav, AudioCodec::Pcm)
            } else {
                (Container::M4a, AudioCodec::Aac)
            };
            return ExportSettings {
                container,
                video: None,
                audio: Some(AudioSettings { codec, ..AudioSettings::default() }),
                range,
                ..ExportSettings::default()
            };
        }
        ExportSettings {
            container: Container::Mp4,
            video: Some(VideoSettings::default()),
            audio: Some(AudioSettings::default()),
            range,
            size: Size::Height(height_for(aspect, max_short, ove_render::eval::reference_size(aspect).1)),
            fps: Fps::MatchTimeline,
            ..ExportSettings::default()
        }
    }

    fn export(doc: &Document, bundle: &Path, out: &Path, s: &ExportSettings) -> Result<(), GenError> {
        ove_render::export::export(doc, Some(bundle), out, s, &AtomicBool::new(false), |_| {}).map_err(fail)?;
        Ok(())
    }

    /// A document that plays `media` from `range.0` to `range.1` and nothing else, on a canvas of the media's aspect.
    fn media_doc(
        src: &Document,
        media: &str,
        range: Option<[f64; 2]>,
    ) -> Result<(Document, String, u32, f64), GenError> {
        let m = src
            .project
            .media
            .get(media)
            .ok_or_else(|| GenError::new("media.notFound", format!("there is no media {media} in the project")))?;
        let entry = src
            .registry
            .get(media)
            .ok_or_else(|| GenError::new("media.notFound", format!("media {media} has no file")))?;
        let data = m.data().cloned().unwrap_or_default();
        let num = |k: &str| data.get(k).and_then(Value::as_f64);
        let (w, h) = (num("width").unwrap_or(1920.0) as u32, num("height").unwrap_or(1080.0) as u32);
        let length = num("duration").unwrap_or(0.0);
        let [a, b] = range.unwrap_or([0.0, length]);
        if !(b > a && a >= 0.0) {
            return Err(GenError::new("prep.range", format!("the range {a}–{b} s of {media} is empty")));
        }
        let audio = data.get("type").and_then(Value::as_str) == Some("audio");
        let aspect = nearest_aspect(w, h);
        let ops = vec![
            Op::AddMedia { media: m.to_json(), entry: Some(entry.to_json()) },
            Op::AddTrack {
                track: json!({"id": "t", "name": "Source", "order": 0, "type": if audio { "audio" } else { "video" }}),
            },
            Op::AddItem {
                item: json!({"id": "src", "trackId": "t", "type": if audio { "audio" } else { "video" },
                    "mediaItemId": media, "startTime": 0, "endTime": b - a, "trimStart": a}),
            },
        ];
        // The canvas takes the media's aspect (a project's aspect is fixed once made, so it is set before the ops).
        let mut empty = Document::new("prep", "Prep", 0);
        empty.project.aspect_ratio = aspect.to_string();
        let doc = apply_batch(&empty, &ops).map_err(fail)?.doc;
        Ok((doc, aspect.to_string(), w.min(h), b - a))
    }

    impl Preparer for RenderPrep {
        fn prepare(&self, bundle: &Path, spec: &PrepSpec, out: &Path) -> Result<(), GenError> {
            let doc = open_doc(bundle)?;
            match &spec.source {
                PrepSource::Media { media, range } => {
                    let (d, aspect, short, len) = media_doc(&doc, media, *range)?;
                    // Never larger than the source.
                    let max = if spec.max_short_side == 0 { short } else { spec.max_short_side.min(short) };
                    export(&d, bundle, out, &settings(spec, &aspect, max, Some([0.0, len])))
                }
                PrepSource::Span { start, end } => {
                    if !(end > start && *start >= 0.0) {
                        return Err(GenError::new("prep.range", format!("the span {start}–{end} s is empty")));
                    }
                    let aspect = doc.project.aspect_ratio.clone();
                    export(&doc, bundle, out, &settings(spec, &aspect, spec.max_short_side, Some([*start, *end])))
                }
                PrepSource::Frame { at } => {
                    let (rw, rh) = ove_render::eval::reference_size(&doc.project.aspect_ratio);
                    let short = rw.min(rh) as f64;
                    let scale =
                        if spec.max_short_side == 0 { 1.0 } else { (spec.max_short_side as f64 / short).min(1.0) };
                    let width = ((rw as f64 * scale).round() as u32).max(2);
                    let img = ove_analyze::look(&doc, Some(bundle), &[*at], width)
                        .map_err(fail)?
                        .into_iter()
                        .next()
                        .ok_or_else(|| fail("no frame"))?;
                    let png = img.png().map_err(fail)?;
                    std::fs::write(out, png).map_err(fail)
                }
            }
        }
    }
}
