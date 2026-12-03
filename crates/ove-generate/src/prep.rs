//! Preprocessing as data (D4): what to send of a clip or of the timeline, at what size and in what encoding. This crate
//! does not decode or render media; the caller runs a [`PrepSpec`] with the shared renderer (`ove-tools`,
//! `ai_prep`), so a timeline span looks exactly as the person sees it, effects and captions included.
//!
//! Temporary files go to `cache/prep/<job id>/` in the bundle and are deleted when the job ends.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::providers::{GenError, Result};

/// What is sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "from")]
pub enum PrepSource {
    /// A range of a media file (seconds of the media): a clip's visible range.
    Media { media: String, range: Option<[f64; 2]> },
    /// A span of the main timeline (seconds), composited as it plays.
    Span { start: f64, end: f64 },
    /// One composited frame of the main timeline at `at` seconds (transition frames).
    Frame { at: f64 },
}

/// A preprocessing step: the source, the largest short side and the encoding the model accepts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepSpec {
    pub source: PrepSource,
    /// Largest short side in pixels (0: as it is).
    #[serde(default)]
    pub max_short_side: u32,
    /// `h264` (MP4), `aac` (M4A), `wav`, `png` or `jpeg`.
    pub encoding: String,
}

impl PrepSpec {
    /// The file extension of the result.
    pub fn ext(&self) -> &'static str {
        match self.encoding.as_str() {
            "aac" => "m4a",
            "wav" => "wav",
            "png" => "png",
            "jpeg" => "jpg",
            _ => "mp4",
        }
    }

    /// The result is sound only.
    pub fn audio_only(&self) -> bool {
        matches!(self.encoding.as_str(), "aac" | "wav")
    }

    /// The result is one still image.
    pub fn still(&self) -> bool {
        matches!(self.encoding.as_str(), "png" | "jpeg")
    }
}

/// Runs preprocessing steps (implemented with the shared renderer by the caller).
pub trait Preparer {
    /// Writes the result of `spec` for the project in `bundle` into `out` (a file path with the right extension).
    fn prepare(&self, bundle: &Path, spec: &PrepSpec, out: &Path) -> Result<()>;
}

/// No preprocessing available (a build without media support): every step is refused.
pub struct NoPrep;

impl Preparer for NoPrep {
    fn prepare(&self, _: &Path, _: &PrepSpec, _: &Path) -> Result<()> {
        Err(GenError::new("prep.unavailable", "this build cannot prepare clips for generation"))
    }
}

/// The job's temporary folder.
pub fn work_dir(bundle: &Path, job_id: &str) -> PathBuf {
    bundle.join("cache").join("prep").join(job_id)
}

/// Deletes the job's temporary files.
pub fn cleanup(bundle: &Path, job_id: &str) {
    if crate::job::check_id(job_id).is_ok() {
        let _ = std::fs::remove_dir_all(work_dir(bundle, job_id));
    }
}
