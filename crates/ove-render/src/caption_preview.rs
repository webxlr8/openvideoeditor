//! Caption style previews for the gallery (add-speakers-and-caption-tools D6): a short sample caption drawn by the
//! same renderer as export, as a few frames that the gallery loops. The frames are the export frames of a
//! one-caption document at those times, so a preview never drifts from what the export draws.

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_core::time::Micros;
use serde_json::json;

use crate::canvas::Rgba;
use crate::render::Renderer;

/// The sample words and their times (seconds from the caption start).
const SAMPLE: [(&str, f64, f64); 4] =
    [("Every", 0.0, 0.45), ("word", 0.5, 0.9), ("on", 0.95, 1.2), ("time", 1.25, 1.9)];
/// Length of the sample caption.
pub const LENGTH_US: Micros = 2_400_000;
/// Frames per preview loop.
pub const FRAMES: usize = 8;

/// The one-caption document a preview draws: the style on a sample caption with word timings, on the empty (black) frame.
pub fn sample_doc(preset: &str, aspect: &str) -> Document {
    let words: Vec<_> = SAMPLE.iter().map(|(w, s, e)| json!({"word": w, "start": s, "end": e})).collect();
    let text = SAMPLE.iter().map(|w| w.0).collect::<Vec<_>>().join(" ");
    let ops = vec![
        Op::SetAspectRatio { aspect_ratio: aspect.into() },
        Op::AddTrack { track: json!({"id": "t_cap", "name": "Captions", "order": 0, "type": "caption"}) },
        Op::AddItem {
            item: json!({"id": "cap", "trackId": "t_cap", "type": "caption", "startTime": 0, "endTime": 2.4,
                "captionText": text, "captionPresetId": preset,
                "captionSegments": [{"id": "s1", "text": text, "startTime": 0, "endTime": 2.4, "wordTimings": words}]}),
        },
    ];
    match apply_batch(&Document::new("preview", "Preview", 1), &ops) {
        Ok(a) => a.doc,
        Err(_) => Document::new("preview", "Preview", 1),
    }
}

/// The times of the preview frames: evenly through the sample, each in the middle of its slot.
pub fn times() -> Vec<Micros> {
    (0..FRAMES).map(|i| (LENGTH_US * (2 * i as i64 + 1)) / (2 * FRAMES as i64)).collect()
}

/// The preview frames of a caption style at `aspect`, `height` pixels high.
pub fn frames(preset: &str, aspect: &str, height: u32) -> Vec<Rgba> {
    let doc = sample_doc(preset, aspect);
    let mut r = Renderer::new(None, height);
    times().into_iter().map(|t| r.render(&doc, t)).collect()
}
