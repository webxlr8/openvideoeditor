//! Decoded-frame sources for the compositor: one decoder per (item, size), read sequentially and sought only on
//! jumps, so playback and export decode each frame once. Images are decoded once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ove_core::model::Document;
use ove_core::time::Micros;
use ove_media::{
    DecodeWorker, DecoderOptions, FallbackDecoder, HwAccel, OutputFormat, VideoDecoder, VideoFrame, WorkerEvent,
};

use crate::canvas::Rgba;

/// Resolves a media item's file: `~/`, absolute, or relative to the bundle.
pub fn media_path(doc: &Document, bundle: Option<&Path>, media_id: &str) -> Option<PathBuf> {
    let e = doc.registry.get(media_id)?;
    let native = e.native_path.as_str();
    if let Some(rest) = native.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
    {
        return Some(PathBuf::from(home).join(rest));
    }
    let p = PathBuf::from(native);
    Some(if p.is_absolute() { p } else { bundle.map(|b| b.join(&p)).unwrap_or(p) })
}

fn to_rgba(f: VideoFrame) -> Option<Rgba> {
    if f.format != ove_media::PixelFormat::Rgba8 {
        return None;
    }
    let p = f.planes.into_iter().next()?;
    let row = f.width as usize * 4;
    let data = if p.stride == row {
        p.data
    } else {
        p.data.chunks(p.stride).take(f.height as usize).flat_map(|r| r[..row].iter().copied()).collect()
    };
    Some(Rgba { w: f.width, h: f.height, data })
}

/// A decoder read in the caller's thread, or one decoding ahead on its own thread (see [`Sources::read_ahead`]).
enum Dec {
    Inline(FallbackDecoder),
    Ahead(DecodeWorker),
}

/// How long a frame decoded ahead is waited for before the source counts as failed for this frame.
const AHEAD_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

struct Entry {
    dec: Option<Dec>,
    /// (pts, end, image) of the frame shown last.
    current: Option<(Micros, Micros, Arc<Rgba>)>,
    image: bool,
    eof: bool,
    /// Not read or sought yet: positioned at the start of the stream.
    fresh: bool,
    /// The frame (see [`Sources::next_frame`]) this decoder was last used in.
    used: u64,
}

/// Closes decoders on a short-lived thread of their own: closing one joins FFmpeg's frame threads and frees its frames
/// (about 100 MB at 4K), which must not hold up the frame being rendered.
fn close_off_thread(closed: Vec<Entry>) {
    if closed.is_empty() {
        return;
    }
    // When no thread can be started, the refused closure is dropped here, and the decoders with it.
    let _ = std::thread::Builder::new().name("close decoders".into()).spawn(move || drop(closed));
}

/// Frames decoded ahead per video layer in playback and export: enough to absorb a slow frame (a keyframe, a
/// scene change) without holding many frames (8 MB each at 1080p).
pub const READ_AHEAD_FRAMES: usize = 3;

/// Cache of open decoders keyed by item and decode height.
pub struct Sources {
    entries: HashMap<(String, u32), Entry>,
    /// Frames rendered so far ([`Sources::next_frame`]); decoders remember the frame they were last used in.
    frame: u64,
    /// How far ahead (µs) decoding forward is preferred over seeking.
    pub forward_window: Micros,
    pub hwaccel: HwAccel,
    /// Frames each video decoder decodes ahead on a thread of its own (0: decode in the caller's thread when a frame
    /// is asked for). Playback and export read frames in order, so decoding (and the conversion to RGBA) of every
    /// layer then runs in parallel with each other and with compositing; one-off frames (agents, thumbnails) keep 0
    /// so they decode nothing they do not show.
    pub read_ahead: usize,
}

impl Default for Sources {
    fn default() -> Self {
        Sources { entries: HashMap::new(), frame: 0, forward_window: 2_000_000, hwaccel: HwAccel::Off, read_ahead: 0 }
    }
}

/// The next frame of `dec` (`Ok(None)` at the end of the stream).
fn next(dec: &mut Dec) -> Result<Option<VideoFrame>, String> {
    match dec {
        Dec::Inline(d) => d.next_frame().map_err(|e| e.to_string()),
        Dec::Ahead(w) => match w.recv_timeout(AHEAD_WAIT) {
            Some(WorkerEvent::Frame(f)) => Ok(Some(f)),
            Some(WorkerEvent::Eof) => Ok(None),
            Some(WorkerEvent::Error(e)) => Err(e.to_string()),
            None => Err("no frame decoded in time".into()),
        },
    }
}

impl Sources {
    /// Frame of `path` for item `key` at source time `src_us`, decoded to fit `max_h` pixels high.
    pub fn frame(&mut self, key: &str, path: &Path, src_us: Micros, max_h: u32, image: bool) -> Option<Arc<Rgba>> {
        let tick = self.frame;
        let hw = self.hwaccel.clone();
        let ahead = self.read_ahead;
        let e = self.entries.entry((key.to_string(), max_h)).or_insert_with(|| {
            let opts = DecoderOptions {
                hwaccel: hw,
                output: OutputFormat::Rgba { max_width: 0, max_height: max_h },
                inject_hw_failure_after: None,
            };
            let dec = ove_media::open_video(path, opts)
                .inspect_err(|e| tracing::warn!(path = %path.display(), error = %e, "cannot decode media"))
                .ok()
                .and_then(|d| match (image, ahead) {
                    (false, n) if n > 0 => match DecodeWorker::spawn(Box::new(d), n) {
                        Ok(w) => Some(Dec::Ahead(w)),
                        Err(e) => {
                            tracing::warn!(error = %e, "cannot decode ahead");
                            None
                        }
                    },
                    (_, _) => Some(Dec::Inline(d)),
                });
            Entry { dec, current: None, image, eof: false, fresh: true, used: tick }
        });
        e.used = tick;
        let dec = e.dec.as_mut()?;
        if let Some((pts, end, img)) = &e.current
            && (e.image || (*pts <= src_us && src_us < *end) || (e.eof && src_us >= *pts))
        {
            return Some(img.clone());
        }
        let forward = e.image
            || (e.fresh && src_us < self.forward_window)
            || e.current.as_ref().is_some_and(|(pts, _, _)| src_us > *pts && src_us - *pts < self.forward_window);
        e.fresh = false;
        if !forward {
            match dec {
                Dec::Inline(d) => {
                    if d.seek(src_us).is_err() {
                        return e.current.as_ref().map(|c| c.2.clone());
                    }
                }
                // Queued frames are dropped; the next one is the frame at `src_us` (or an error event).
                Dec::Ahead(w) => w.seek(src_us),
            }
            e.eof = false;
        }
        if let Dec::Ahead(w) = dec {
            // Frames that end before this request are not needed: a reader that jumped ahead (the player catching
            // up) does not pay for converting the frames it skips.
            w.skip_before(src_us);
        }
        loop {
            match next(dec) {
                Ok(Some(f)) => {
                    let pts = f.pts_us;
                    let dur = if f.duration_us > 0 { f.duration_us } else { 33_333 };
                    let img = to_rgba(f)?;
                    e.current = Some((pts, pts + dur, Arc::new(img)));
                    if e.image || pts + dur > src_us {
                        break;
                    }
                }
                Ok(None) => {
                    // Past the end of the source: hold the last frame.
                    e.eof = true;
                    break;
                }
                Err(err) => {
                    tracing::warn!(error = %err, "decode error");
                    break;
                }
            }
        }
        e.current.as_ref().map(|c| c.2.clone())
    }

    /// Starts the next output frame: decoders used from now on count as used in it.
    pub fn next_frame(&mut self) {
        self.frame += 1;
    }

    /// Closes the decoders not used in the last `keep` frames (least recently used first goes). Each open decoder
    /// holds its own frames: a 4K H.264 decoder about 100 MB, so a timeline of 4K clips played through would otherwise
    /// keep one per clip.
    pub fn trim(&mut self, keep: u64) {
        let frame = self.frame;
        let closed: Vec<Entry> = self.entries.extract_if(|_, e| frame - e.used > keep).map(|(_, e)| e).collect();
        close_off_thread(closed);
    }

    /// Closes every decoder (an idle preview gives their memory back; the next frame reopens what it needs).
    pub fn clear(&mut self) {
        close_off_thread(self.entries.drain().map(|(_, e)| e).collect());
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
