//! Voice cloning (ai-generation 1.5): an ElevenLabs instant voice clone made from a stretch of a media item's sound,
//! with the person's own key. The new voice then reads voice-overs like any voice in their account.
//!
//! - The person must confirm they are the speaker or have the speaker's permission; without that nothing is sent.
//! - The sample is the media's sound from `start` (seconds), at most [`MAX_SECONDS`], as a mono 44.1 kHz WAV; it is
//!   sent only to ElevenLabs. Less than [`MIN_SECONDS`] is refused (a clone needs clear speech to learn from).

use std::path::Path;

use ove_generate::Provider;
use ove_generate::providers::elevenlabs::{Sample, clone_voice as el_clone};
use ove_media::{AudioDecoder, AudioOutputSpec, SampleFormat, Samples};
use tauri::{AppHandle, Manager};

use crate::AppState;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::generation::Generation;
use crate::projects::lock;
use crate::worker;

/// Longest sample sent (ElevenLabs recommends one to two minutes; its upload limit is about 10 MB).
pub const MAX_SECONDS: f64 = 90.0;
pub const MIN_SECONDS: f64 = 10.0;
const RATE: u32 = 44_100;

fn bad(m: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::InvalidArgument, m)
}

/// A mono 16-bit WAV of `samples` (−1..1) at [`RATE`].
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for v in samples {
        out.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    out
}

/// The sound of `path` from `start` seconds for up to `seconds`, mono at [`RATE`].
pub fn sound(path: &Path, start: f64, seconds: f64) -> AppResult<Vec<f32>> {
    let media =
        |e: ove_media::MediaError| AppError::new(ErrorCode::Unsupported, format!("Could not read the sound: {e}"));
    ove_media::init();
    let mut dec =
        AudioDecoder::open(path, AudioOutputSpec { sample_rate: RATE, channels: 1, format: SampleFormat::F32 })
            .map_err(media)?;
    if start > 0.0 {
        dec.seek((start * 1e6) as i64).map_err(media)?;
    }
    let want = (seconds.max(0.0) * RATE as f64) as usize;
    let mut out = Vec::with_capacity(want);
    while out.len() < want {
        let Some(chunk) = dec.next_chunk().map_err(media)? else { break };
        if let Samples::F32(s) = chunk.samples {
            out.extend(s.into_iter().take(want - out.len()));
        }
    }
    Ok(out)
}

/// Makes an ElevenLabs voice named `name` from media `media_id`'s sound between `start` and `end` (seconds; at
/// most [`MAX_SECONDS`]). `consent` is the person's confirmation that they may clone this voice. Returns the voice
/// as JSON `{id, name, …}`.
#[tauri::command]
#[specta::specta]
pub async fn clone_voice(
    app: AppHandle,
    name: String,
    media_id: String,
    start: f64,
    end: Option<f64>,
    consent: bool,
) -> AppResult<String> {
    if !consent {
        return Err(bad("Confirm that you are the speaker or have their permission to clone this voice."));
    }
    if name.trim().is_empty() {
        return Err(bad("Give the voice a name."));
    }
    worker::blocking("clone_voice", move || {
        let (key, _) = app
            .state::<Generation>()
            .keys()
            .get(Provider::ElevenLabs)
            .ok_or_else(|| bad("Add your ElevenLabs API key in Settings → API keys."))?;
        let path = {
            let state = app.state::<AppState>();
            let g = lock(&state.projects.open)?;
            let p = g.as_ref().ok_or_else(|| bad("Open a project first."))?;
            ove_render::sources::media_path(p.doc(), Some(p.bundle()), &media_id)
                .ok_or_else(|| bad("That media is not in the project."))?
        };
        let start = if start.is_finite() { start.max(0.0) } else { 0.0 };
        if let Some(e) = end.filter(|e| !e.is_finite() || *e <= start) {
            return Err(bad(format!("The end ({e} s) must come after the start ({start} s).")));
        }
        let seconds = end.map_or(MAX_SECONDS, |e| e - start).min(MAX_SECONDS);
        let sound = sound(&path, start, seconds)?;
        let got = sound.len() as f64 / RATE as f64;
        if got < MIN_SECONDS {
            return Err(bad(format!(
                "A voice clone needs at least {MIN_SECONDS:.0} seconds of clear speech; this has {got:.1} s."
            )));
        }
        let sample = Sample { file_name: "sample.wav".into(), bytes: wav(&sound) };
        // Only the sound leaves the computer, not the file's name.
        let description = "Made in OpenVideoEditor";
        let voice = el_clone(&key, &name, description, &[sample])
            .map_err(|e| AppError::new(ErrorCode::Unsupported, e.message))?;
        serde_json::to_string(&voice).map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_mono_wavs_of_the_requested_stretch() {
        let w = wav(&[0.0, 0.5, -1.0, 2.0]);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u16::from_le_bytes([w[22], w[23]]), 1, "mono");
        assert_eq!(u32::from_le_bytes([w[24], w[25], w[26], w[27]]), RATE);
        assert_eq!(u32::from_le_bytes([w[40], w[41], w[42], w[43]]), 8);
        let s: Vec<i16> = w[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(s, vec![0, 16384, -32767, 32767], "clamped");

        // 3 s of a tone, read from 1 s for 1.5 s.
        let d = tempfile::tempdir().unwrap();
        let tone: Vec<f32> = (0..RATE as usize * 3).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let file = d.path().join("tone.wav");
        std::fs::write(&file, wav(&tone)).unwrap();
        let got = sound(&file, 1.0, 1.5).unwrap();
        assert!((got.len() as f64 - RATE as f64 * 1.5).abs() < 2.0, "{}", got.len());
        assert_eq!(sound(&file, 2.5, MAX_SECONDS).unwrap().len(), RATE as usize / 2, "ends with the file");
    }
}
