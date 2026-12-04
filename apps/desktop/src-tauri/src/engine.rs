//! The playback engine thread: real decode (`ove-media`, hardware first with software fallback) driven by the
//! transport, clock and scheduler of `ove-playback`, with audio output when a device exists. Decoded frames go to the
//! viewer thread; state changes go to the UI as `playbackChanged` events.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SendError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ove_core::model::Document;
use ove_media::{AudioDecoder, AudioOutputSpec, DecodeWorker, DecoderOptions, SampleFormat, Samples};
use ove_playback::{
    AudioOutput, Command, FrameSource, Player, PlayerConfig, PresentableFrame, SourcePoll, SystemTime, TimeSource,
    WorkerSource,
};
use tauri::AppHandle;
use tauri_specta::Event;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::media::{self, MediaInfo};
use crate::timeline::{TimelineFrame, TimelineSource};
use crate::transport::{PlaybackState, TransportCommand};
use crate::viewer::ViewerMsg;
use crate::worker::relock;
use crate::{AppErrorRaised, PlaybackChanged};

/// Audio kept decoded ahead of the play head.
const AUDIO_AHEAD_US: i64 = 600_000;
/// A timeline preview left alone this long (paused, nothing waiting, no request) gives its memory back
/// ([`TimelineSource::park`]): with a 4K clip open the app's idle memory falls from 267–270 to 111–113 MB (Windows,
/// RTX 4070). The next transport command resumes it: the first frame waits for a decoder to open (57–69 ms at 4K), and
/// a play request waits until the renderer is ahead again.
const PARK_AFTER: Duration = Duration::from_secs(10);

pub enum EngineMsg {
    Open(PathBuf, Sender<AppResult<MediaInfo>>),
    /// Play the composited timeline of a project (document, bundle path), replying with its info.
    OpenTimeline(Arc<Document>, PathBuf, Sender<AppResult<MediaInfo>>),
    /// The open project changed (keeps position and play state). The preview renders again only when a frame is
    /// needed: while it plays, or when the viewer is shown and the frame at the play head changed. Otherwise the
    /// document waits ([`Session::pending`]) and a parked preview stays parked.
    UpdateDoc(Arc<Document>, PathBuf),
    /// The viewer was shown again: render a document change that waited while it was hidden.
    ViewerShown,
    /// A transient document (a handle drag in the viewer): re-render the current frame with it, keeping the
    /// renderer and decoders. Nothing is saved; the next `UpdateDoc` replaces it.
    PreviewDoc(Arc<Document>, PathBuf),
    Close,
    Transport(TransportCommand),
    Volume(f64, bool),
}

/// Diagnostics the overlay shows.
#[derive(Debug, Clone, Default)]
pub struct EngineDiag {
    pub decode_path: String,
    pub dropped_frames: u64,
    pub presented_frames: u64,
    pub av_offset_ms: Option<f64>,
    pub seek_p95_ms: Option<f64>,
    /// The audio output device in use, and how many times the output moved to another device (desktop-shell 3.2).
    pub audio_device: Option<String>,
    pub audio_device_changes: u32,
}

/// What other threads read.
#[derive(Default)]
pub struct Shared {
    pub state: Mutex<PlaybackState>,
    pub diag: Mutex<EngineDiag>,
    pub media: Mutex<Option<MediaInfo>>,
    /// When the engine loop last went round (ms on [`now_ms`]'s clock).
    beat: AtomicU64,
}

/// An engine that has not gone round its loop for this long while a request waits is considered stuck.
const STALL_MS: u64 = 5_000;
/// More restarts than this within [`RESTART_WINDOW`] means something is persistently wrong: stop restarting.
const MAX_RESTARTS: usize = 3;
const RESTART_WINDOW: Duration = Duration::from_secs(60);

fn now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

impl Shared {
    fn beat(&self) {
        self.beat.store(now_ms(), Ordering::Relaxed);
    }

    fn stalled(&self) -> bool {
        now_ms().saturating_sub(self.beat.load(Ordering::Relaxed)) > STALL_MS
    }
}

/// The playback engine as the rest of the app sees it. The engine runs on its own thread with panics contained; a
/// panic ends that thread, and the next message restarts it (fresh state, same volume). A stuck engine is replaced
/// when a request to it times out.
pub struct EngineHandle {
    tx: Mutex<Sender<EngineMsg>>,
    pub shared: Arc<Shared>,
    app: AppHandle,
    viewer: Sender<ViewerMsg>,
    restarts: Mutex<Vec<Instant>>,
}

fn not_running() -> AppError {
    AppError::new(
        ErrorCode::WorkerPanic,
        "The playback engine keeps failing, so it was not restarted. Your project is saved; restart the app to play \
         again.",
    )
}

impl EngineHandle {
    /// Sends a message to the engine, restarting it first if it stopped.
    pub fn send(&self, msg: EngineMsg) -> AppResult<()> {
        let mut tx = relock(&self.tx);
        match tx.send(msg) {
            Ok(()) => Ok(()),
            Err(SendError(msg)) => {
                tracing::warn!("the playback engine had stopped; restarting it");
                *tx = self.restart()?;
                tx.send(msg).map_err(|_| not_running())
            }
        }
    }

    /// Sends a request built around a reply channel and waits up to `timeout` for the answer (`what` names the
    /// request in errors: "opening the file").
    pub fn request<T>(
        &self,
        make: impl FnOnce(Sender<AppResult<T>>) -> EngineMsg,
        timeout: Duration,
        what: &str,
    ) -> AppResult<T> {
        let (reply, rx) = channel();
        self.send(make(reply))?;
        match rx.recv_timeout(timeout) {
            Ok(r) => r,
            Err(RecvTimeoutError::Disconnected) => Err(AppError::new(
                ErrorCode::WorkerPanic,
                format!("Playback stopped by an internal error while {what}. It restarts on its own; try again."),
            )),
            Err(RecvTimeoutError::Timeout) if self.shared.stalled() => {
                tracing::error!(what, "the playback engine stopped responding; replacing it");
                let mut tx = relock(&self.tx);
                // Dropping the old sender ends the stuck engine's loop if it ever returns.
                *tx = self.restart()?;
                Err(AppError::new(
                    ErrorCode::Internal,
                    format!("Playback stopped responding while {what} and was restarted. Try again."),
                ))
            }
            Err(RecvTimeoutError::Timeout) => {
                Err(AppError::new(ErrorCode::Internal, format!("Playback took too long {what}. Try again.")))
            }
        }
    }

    fn restart(&self) -> AppResult<Sender<EngineMsg>> {
        {
            let mut r = relock(&self.restarts);
            r.retain(|t| t.elapsed() < RESTART_WINDOW);
            if r.len() >= MAX_RESTARTS {
                tracing::error!(restarts = r.len(), "the playback engine keeps failing; not restarting it");
                return Err(not_running());
            }
            r.push(Instant::now());
        }
        start(self.app.clone(), self.viewer.clone(), self.shared.clone()).map_err(|e| {
            tracing::error!(error = %e, "could not restart the playback engine");
            not_running()
        })
    }
}

struct Audio {
    out: AudioOutput,
    feed: Feed,
    /// Media time the ring is filled up to.
    filled_to: i64,
    eof: bool,
}

enum Feed {
    /// A file's own audio track.
    Decoder(AudioDecoder),
    /// The timeline's mixdown.
    Mix(Box<ove_render::audio::Mixer>, Arc<Document>),
}

/// A file (decode worker) or the composited timeline.
enum AnySource {
    Media(WorkerSource),
    Timeline(TimelineSource),
}

enum AnyFrame {
    Media(ove_media::VideoFrame),
    Timeline(TimelineFrame),
}

impl PresentableFrame for AnyFrame {
    fn pts_us(&self) -> i64 {
        match self {
            AnyFrame::Media(f) => f.pts_us,
            AnyFrame::Timeline(f) => f.pts_us,
        }
    }
    fn duration_us(&self) -> i64 {
        match self {
            AnyFrame::Media(f) => f.duration_us,
            AnyFrame::Timeline(f) => f.duration_us,
        }
    }
}

fn map_poll<F>(p: SourcePoll<F>, wrap: impl FnOnce(F) -> AnyFrame) -> SourcePoll<AnyFrame> {
    match p {
        SourcePoll::Frame(f) => SourcePoll::Frame(wrap(f)),
        SourcePoll::Pending => SourcePoll::Pending,
        SourcePoll::Eof => SourcePoll::Eof,
        SourcePoll::Error(e) => SourcePoll::Error(e),
    }
}

impl FrameSource for AnySource {
    type Frame = AnyFrame;
    fn seek(&mut self, t_us: i64) {
        match self {
            AnySource::Media(s) => s.seek(t_us),
            AnySource::Timeline(s) => s.seek(t_us),
        }
    }
    fn poll(&mut self) -> SourcePoll<AnyFrame> {
        match self {
            AnySource::Media(s) => map_poll(s.poll(), AnyFrame::Media),
            AnySource::Timeline(s) => map_poll(s.poll(), AnyFrame::Timeline),
        }
    }
}

struct Session {
    player: Player<AnySource>,
    info: MediaInfo,
    fps: f64,
    audio: Option<Audio>,
    /// Set in timeline mode: the bundle being played.
    timeline: Option<PathBuf>,
    /// Timeline mode: the document the preview renders.
    doc: Option<Arc<Document>>,
    /// Timeline mode: a newer document that needed no frame yet (a parked preview, a hidden viewer). It is applied
    /// before the next transport command, or when the viewer is shown and the frame changed.
    pending: Option<Arc<Document>>,
}

/// Whether the viewer is shown (its rectangle is visible and not empty). Unknown at start: shown.
static VIEWER_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Records whether the viewer is shown; when it is shown again, the engine renders a change that waited.
pub fn set_viewer_shown(engine: &EngineHandle, shown: bool) {
    let was = VIEWER_SHOWN.swap(shown, std::sync::atomic::Ordering::SeqCst);
    if shown && !was {
        let _ = engine.send(EngineMsg::ViewerShown);
    }
}

fn viewer_shown() -> bool {
    VIEWER_SHOWN.load(std::sync::atomic::Ordering::SeqCst)
}

/// A decoded frame as the viewer takes it, with its transfer: HDR sources arrive as P010 with PQ or HLG
/// (`OutputFormat::DisplayHdr`) and the viewer tone-maps them on the GPU (harden-for-alpha 4.2).
fn to_gpu_frame(f: ove_media::VideoFrame) -> Option<(ove_gpu::VideoFrame, ove_gpu::Transfer)> {
    use ove_gpu::{PixelFormat as G, YuvMatrix};
    let format = match f.format {
        ove_media::PixelFormat::Nv12 => G::Nv12,
        ove_media::PixelFormat::P010 => G::P010,
        ove_media::PixelFormat::Rgba8 => G::Rgba8,
        ove_media::PixelFormat::Native(_) => return None,
    };
    let matrix = match f.color.matrix {
        ove_media::ColorMatrix::Bt601 => YuvMatrix::Bt601,
        ove_media::ColorMatrix::Bt709 => YuvMatrix::Bt709,
        ove_media::ColorMatrix::Bt2020 => YuvMatrix::Bt2020,
    };
    let transfer = match f.color.transfer {
        ove_media::Transfer::Pq => ove_gpu::Transfer::Pq,
        ove_media::Transfer::Hlg => ove_gpu::Transfer::Hlg,
        _ => ove_gpu::Transfer::Sdr,
    };
    let strides = f.planes.iter().map(|p| p.stride as u32).collect();
    let planes = f.planes.into_iter().map(|p| Arc::<[u8]>::from(p.data)).collect();
    let frame = ove_gpu::VideoFrame {
        width: f.width,
        height: f.height,
        format,
        planes,
        strides,
        pts: f.pts_us,
        matrix,
        full_range: f.color.full_range,
    };
    Some((frame, transfer))
}

/// How the single-file viewer decodes: HDR stays 10-bit YUV with its transfer, and the viewer tone-maps it on the
/// GPU (or on the CPU without one) instead of the decoder tone-mapping every frame on the CPU.
fn viewer_decoder_options() -> DecoderOptions {
    DecoderOptions { output: ove_media::OutputFormat::DisplayHdr, ..Default::default() }
}

fn friendly(path: &std::path::Path, e: &ove_media::MediaError) -> AppError {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    AppError::new(ErrorCode::Corrupt, format!("“{name}” can't be played: {e}."))
}

impl Session {
    fn open(path: &std::path::Path, time: &Arc<dyn TimeSource>, audio_ok: &mut bool) -> AppResult<Session> {
        let probe = ove_media::probe(path).map_err(|e| friendly(path, &e))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let duration_us = probe.duration_us.unwrap_or(0).max(0);
        let video = probe.video.clone().ok_or_else(|| {
            AppError::new(
                ErrorCode::Unsupported,
                format!("“{name}” has no video stream; audio-only preview arrives with the timeline."),
            )
        })?;
        let fps = video.frame_rate.as_f64().filter(|f| *f > 0.0).unwrap_or(30.0);
        let interval = (1_000_000.0 / fps).round() as i64;
        let decoder = ove_media::open_video(path, viewer_decoder_options()).map_err(|e| friendly(path, &e))?;
        let worker =
            DecodeWorker::spawn(Box::new(decoder), ove_media::DEFAULT_QUEUE_FRAMES).map_err(|e| friendly(path, &e))?;
        let source = AnySource::Media(WorkerSource::new(worker));
        let last_frame = (duration_us - interval).max(0);

        let audio = match (&probe.audio, AudioOutput::open_default(time.clone())) {
            (Some(_), Ok(out)) => {
                let (rate, channels) = out.ring().format();
                let spec = AudioOutputSpec { sample_rate: rate, channels, format: SampleFormat::F32 };
                match AudioDecoder::open(path, spec) {
                    Ok(decoder) => Some(Audio { out, feed: Feed::Decoder(decoder), filled_to: 0, eof: false }),
                    Err(e) => {
                        tracing::warn!(error = %e, "audio decode unavailable; video plays on the system clock");
                        None
                    }
                }
            }
            (_, Err(e)) => {
                *audio_ok = false;
                no_audio_device(&e);
                None
            }
            (None, Ok(_)) => None,
        };
        if audio.is_some() {
            *audio_ok = true;
        }
        let ring = audio.as_ref().map(|a| a.out.ring().clone());
        let player = Player::new(
            source,
            PlayerConfig { frame_interval_us: interval, last_frame_us: last_frame },
            ring,
            time.now_us(),
        );
        let total_frames = ((duration_us as f64 / 1e6) * fps).round().max(1.0) as u32;
        let info = MediaInfo {
            path: path.display().to_string(),
            name,
            duration_seconds: duration_us as f64 / 1e6,
            width: video.width,
            height: video.height,
            frame_rate: fps,
            total_frames,
            video_codec: match &video.profile {
                Some(p) => format!("{} ({p})", video.codec),
                None => video.codec.clone(),
            },
            audio_layout: probe.audio.as_ref().map(|a| format!("{} {} Hz {}", a.codec, a.sample_rate, a.layout)),
            placeholder: false,
        };
        Ok(Session { player, info, fps, audio, timeline: None, doc: None, pending: None })
    }

    /// Applies a document that waited ([`Session::pending`]) without a new renderer when its frame size, rate and
    /// duration are the old ones: the preview renders with it from the next seek (a parked one stays parked until
    /// then). Returns the document when the session must be opened again for it instead.
    fn apply_pending(&mut self) -> Option<Arc<Document>> {
        let doc = self.pending.take()?;
        // The renderer keeps its decoders by media: a relinked or changed media opens the session again.
        let fits = self.doc.as_ref().is_some_and(|old| {
            old.fps() == doc.fps()
                && old.duration() == doc.duration()
                && old.project.aspect_ratio == doc.project.aspect_ratio
                && old.registry == doc.registry
                && crate::timeline::same_media(old, &doc)
        });
        if !fits {
            return Some(doc);
        }
        if let AnySource::Timeline(t) = self.player.source_mut() {
            t.set_doc(doc.clone());
        }
        if let Some(Audio { feed: Feed::Mix(_, d), .. }) = self.audio.as_mut() {
            *d = doc.clone();
        }
        self.doc = Some(doc);
        None
    }

    /// The composited timeline of a project, starting at `at_us`. Reuses an audio output when one is given.
    fn open_timeline(
        doc: Arc<Document>,
        bundle: PathBuf,
        at_us: i64,
        time: &Arc<dyn TimeSource>,
        reuse: Option<AudioOutput>,
        audio_ok: &mut bool,
    ) -> Session {
        let fps = doc.fps();
        let interval = (1_000_000.0 / fps).round() as i64;
        let duration_us = doc.duration().max(interval);
        let out = match reuse {
            Some(o) => Some(o),
            None => match AudioOutput::open_default(time.clone()) {
                Ok(o) => Some(o),
                Err(e) => {
                    no_audio_device(&e);
                    None
                }
            },
        };
        *audio_ok = out.is_some();
        let audio = out.map(|out| Audio {
            out,
            feed: Feed::Mix(Box::new(ove_render::audio::Mixer::new(Some(&bundle))), doc.clone()),
            filled_to: 0,
            eof: false,
        });
        let ring = audio.as_ref().map(|a| a.out.ring().clone());
        let info = timeline_info(&doc, &bundle);
        let doc_kept = doc.clone();
        let source = AnySource::Timeline(TimelineSource::new(doc, bundle.clone()));
        let mut player = Player::new(
            source,
            PlayerConfig { frame_interval_us: interval, last_frame_us: (duration_us - interval).max(0) },
            ring,
            time.now_us(),
        );
        if at_us > 0 {
            player.command(Command::Seek(at_us.min(duration_us - 1)), time.now_us());
        }
        Session { player, info, fps, audio, timeline: Some(bundle), doc: Some(doc_kept), pending: None }
    }

    /// Keeps the ring filled ahead of the play head.
    fn feed_audio(&mut self, meters: &mut crate::meters::Meters) {
        let Some(a) = self.audio.as_mut() else { return };
        if a.eof {
            return;
        }
        let ring = a.out.ring().clone();
        // The ring knows the rate it plays at. At a rate other than 1× the audio is silent but keeps its retimed
        // length, so the audio clock still masters the picture (no licence-approved pitch-kept stretcher yet).
        let speed = ring.speed();
        let mut budget = 16;
        while ring.queued_us() < AUDIO_AHEAD_US && budget > 0 {
            budget -= 1;
            match &mut a.feed {
                Feed::Decoder(dec) => match dec.next_chunk() {
                    Ok(Some(chunk)) => {
                        let samples: Vec<f32> = match chunk.samples {
                            Samples::F32(v) => v,
                            Samples::S16(v) => v.into_iter().map(|s| s as f32 / 32768.0).collect(),
                        };
                        let (_, channels) = ring.format();
                        ring.push(chunk.pts_us, &ove_playback::playback_audio(&samples, channels as usize, speed));
                        a.filled_to = chunk.pts_us;
                    }
                    Ok(None) => {
                        a.eof = true;
                        ring.set_ended();
                        break;
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "audio decode error; continuing without audio");
                        a.eof = true;
                        ring.set_ended();
                        break;
                    }
                },
                Feed::Mix(mixer, doc) => {
                    const BLOCK: usize = 1024;
                    if a.filled_to >= doc.duration() {
                        a.eof = true;
                        ring.set_ended();
                        break;
                    }
                    // `speed` blocks of timeline audio per block of device time.
                    let frames = ((BLOCK as f64) * speed).round().max(1.0) as usize;
                    let mixed = mixer.mix(doc, a.filled_to, frames);
                    meters.tap(a.filled_to, &mixed);
                    let (rate, channels) = ring.format();
                    let retimed = ove_playback::playback_audio(&mixed, 2, speed);
                    ring.push(a.filled_to, &to_device(&retimed, rate, channels));
                    a.filled_to += (frames as i64 * 1_000_000) / ove_render::audio::RATE as i64;
                }
            }
        }
    }

    fn restart_audio(&mut self, t_us: i64) {
        if let Some(a) = self.audio.as_mut() {
            a.out.ring().clear();
            a.eof = match &mut a.feed {
                Feed::Decoder(d) => d.seek(t_us).is_err(),
                Feed::Mix(..) => false,
            };
            if a.eof {
                a.out.ring().set_ended();
            }
            a.filled_to = t_us;
        }
    }
}

/// Opens the timeline again with `doc` at the old session's position, play state and loop, reusing its audio output.
fn reopen(old: Session, doc: Arc<Document>, time: &Arc<dyn TimeSource>, audio_ok: &mut bool) -> Session {
    let at = old.player.transport().position;
    let playing = old.player.transport().is_playing();
    let looping = old.player.transport().looping;
    let bundle = old.timeline.clone().unwrap_or_default();
    let reuse = old.audio.map(|a| a.out);
    let mut s = Session::open_timeline(doc, bundle, at, time, reuse, audio_ok);
    let now = time.now_us();
    if looping {
        s.player.command(Command::SetLoop(true), now);
    }
    if playing {
        s.player.command(Command::Play, now);
    }
    s
}

/// What the viewer reports about a project's composited timeline.
fn timeline_info(doc: &Document, bundle: &std::path::Path) -> MediaInfo {
    let fps = doc.fps();
    let interval = (1_000_000.0 / fps).round() as i64;
    let duration_us = doc.duration().max(interval);
    let (rw, rh) = ove_render::eval::reference_size(&doc.project.aspect_ratio);
    MediaInfo {
        path: bundle.display().to_string(),
        name: doc.project.name.clone(),
        duration_seconds: duration_us as f64 / 1e6,
        width: rw,
        height: rh,
        frame_rate: fps,
        total_frames: ((duration_us as f64 / 1e6) * fps).ceil().max(1.0) as u32,
        video_codec: "timeline".into(),
        audio_layout: Some("stereo mix".into()),
        placeholder: false,
    }
}

/// Converts 48 kHz stereo to the device format (nearest-sample rate change, channel up/down-mix).
pub(crate) fn to_device(stereo: &[f32], rate: u32, channels: u16) -> Vec<f32> {
    let src_rate = ove_render::audio::RATE;
    if rate == src_rate && channels == 2 {
        return stereo.to_vec();
    }
    let frames_in = stereo.len() / 2;
    let frames_out = (frames_in as u64 * rate as u64 / src_rate as u64) as usize;
    let ch = channels.max(1) as usize;
    let mut out = Vec::with_capacity(frames_out * ch);
    for i in 0..frames_out {
        let j = ((i as u64 * src_rate as u64 / rate as u64) as usize).min(frames_in.saturating_sub(1));
        let (l, r) = (stereo[j * 2], stereo[j * 2 + 1]);
        for c in 0..ch {
            out.push(match (ch, c) {
                (1, _) => (l + r) * 0.5,
                (_, 0) => l,
                (_, 1) => r,
                _ => 0.0,
            });
        }
    }
    out
}

fn map_command(cmd: TransportCommand, s: &Session) -> Vec<Command> {
    match cmd {
        TransportCommand::Play => vec![Command::Play],
        TransportCommand::Pause => vec![Command::Pause],
        TransportCommand::TogglePlay => vec![Command::TogglePlay],
        // Steps are queued by the engine loop (one at a time, each after the previous frame arrived).
        TransportCommand::Step { .. } => vec![],
        TransportCommand::GoToStart => vec![Command::GoToStart],
        TransportCommand::GoToEnd => vec![Command::GoToEnd],
        TransportCommand::ShuttleForward => vec![Command::ShuttleForward],
        TransportCommand::ShuttleReverse => vec![Command::ShuttleReverse],
        TransportCommand::SeekFrame { frame } => {
            // The middle of the frame's interval, so the frame whose interval contains the time is shown.
            let t = ((f64::from(frame) + 0.5) / s.fps * 1e6) as i64;
            vec![Command::Seek(t)]
        }
        TransportCommand::SetLoop { enabled } => vec![Command::SetLoop(enabled)],
        TransportCommand::SetRate { rate } => vec![Command::SetRate(rate)],
    }
}

/// Index of the frame whose presentation interval contains `pts_us` (tolerant of microsecond rounding and float
/// error: 2.88 s × 25 fps is frame 72, not 71).
pub fn frame_index(pts_us: i64, fps: f64) -> u32 {
    // Timestamps are rounded to whole microseconds, so a frame start can sit up to 0.5 µs early.
    ((pts_us as f64 + 1.0) * fps / 1e6).floor().max(0.0) as u32
}

/// Logs a missing audio output once as a warning (every timeline change reopens the output), then at debug level.
fn no_audio_device(e: &dyn std::fmt::Display) {
    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tracing::debug!(error = %e, "no audio output device; playback runs on the system clock");
    } else {
        tracing::warn!(error = %e, "no audio output device; playback runs on the system clock");
    }
}

fn snapshot(s: Option<&Session>, volume: f64, muted: bool, audio_available: bool) -> PlaybackState {
    match s {
        None => PlaybackState {
            has_media: false,
            frame: 0,
            total_frames: 0,
            frame_rate: 30.0,
            playing: false,
            speed: 0.0,
            looping: false,
            volume,
            muted,
            audio_available,
            rate: 1.0,
        },
        Some(s) => {
            let t = s.player.transport();
            let frame = frame_index(t.position, s.fps);
            PlaybackState {
                has_media: true,
                frame: frame.min(s.info.total_frames.saturating_sub(1)),
                total_frames: s.info.total_frames,
                frame_rate: s.fps,
                playing: t.is_playing(),
                speed: if t.is_playing() { t.speed.factor() } else { 0.0 },
                looping: t.looping,
                volume,
                muted,
                audio_available,
                rate: t.rate,
            }
        }
    }
}

pub fn spawn(app: AppHandle, viewer: Sender<ViewerMsg>) -> std::io::Result<EngineHandle> {
    let shared = Arc::new(Shared::default());
    let tx = start(app.clone(), viewer.clone(), shared.clone())?;
    Ok(EngineHandle { tx: Mutex::new(tx), shared, app, viewer, restarts: Mutex::new(Vec::new()) })
}

/// Starts an engine thread. When it panics, the UI is told playback stopped; the thread then ends, which closes its
/// channel, so the next message restarts it.
fn start(app: AppHandle, viewer: Sender<ViewerMsg>, shared: Arc<Shared>) -> std::io::Result<Sender<EngineMsg>> {
    let (tx, rx) = channel::<EngineMsg>();
    shared.beat();
    std::thread::Builder::new().name("playback".into()).spawn(move || {
        let a = app.clone();
        let sh = shared.clone();
        if crate::worker::contain("playback", move || run(a, viewer, rx, sh)).is_err() {
            *relock(&shared.media) = None;
            let snap = {
                let mut s = relock(&shared.state);
                s.has_media = false;
                s.playing = false;
                s.speed = 0.0;
                s.clone()
            };
            let _ = PlaybackChanged(snap).emit(&app);
            let _ = AppErrorRaised(AppError::new(
                ErrorCode::WorkerPanic,
                "Playback stopped because of an internal error. Open the clip or timeline again to continue.",
            ))
            .emit(&app);
        }
    })?;
    Ok(tx)
}

fn run(app: AppHandle, viewer: Sender<ViewerMsg>, rx: Receiver<EngineMsg>, shared: Arc<Shared>) {
    let time: Arc<dyn TimeSource> = Arc::new(SystemTime::new());
    let mut session: Option<Session> = None;
    // A restarted engine keeps the volume the user set.
    let (mut volume, mut muted) = {
        let s = relock(&shared.state);
        (s.volume, s.muted)
    };
    let mut audio_available = false;
    let mut last_sent: Option<PlaybackState> = None;
    // Frames still to step (positive forward, negative back); any other transport command cancels them.
    let mut pending_steps: i64 = 0;
    let mut meters = crate::meters::Meters::default();
    // When the engine last had something to do (a request, playback, a seek or step waiting for its frame).
    let mut active = Instant::now();
    // Set while a parked timeline preview resumes: when the resume began, to log the first frame's latency.
    let mut resumed: Option<Instant> = None;
    // A play request that resumed a parked preview, held until the renderer has frames ahead (at most RESUME_WAIT).
    let mut deferred: Option<(TransportCommand, Instant)> = None;
    loop {
        shared.beat();
        let busy = pending_steps != 0
            || deferred.is_some()
            || session.as_ref().is_some_and(|s| s.player.transport().is_playing() || !s.player.is_settled());
        let msg = if busy { recv_busy(&rx) } else { rx.recv_timeout(IDLE_WAIT) };
        if busy || msg.is_ok() {
            active = Instant::now();
        }
        match msg {
            Ok(EngineMsg::Open(path, reply)) => {
                let opened = Session::open(&path, &time, &mut audio_available);
                let result = opened.map(|s| {
                    let info = s.info.clone();
                    if let Some(a) = &s.audio {
                        a.out.ring().set_volume(volume as f32);
                        a.out.ring().set_muted(muted);
                    }
                    // A failed open keeps the previous file playing; a successful one replaces it.
                    session = Some(s);
                    *relock(&shared.media) = Some(info.clone());
                    info
                });
                if let Err(e) = &result {
                    tracing::warn!(path = %path.display(), "open failed: {}", e.message);
                }
                let _ = reply.send(result);
            }
            Ok(EngineMsg::OpenTimeline(doc, bundle, reply)) => {
                pending_steps = 0;
                crate::scopes::forget();
                let reuse = session.take().and_then(|s| s.audio.map(|a| a.out));
                let s = Session::open_timeline(doc, bundle, 0, &time, reuse, &mut audio_available);
                if let Some(a) = &s.audio {
                    a.out.ring().set_volume(volume as f32);
                    a.out.ring().set_muted(muted);
                }
                let info = s.info.clone();
                *relock(&shared.media) = Some(info.clone());
                session = Some(s);
                let _ = reply.send(Ok(info));
            }
            Ok(EngineMsg::UpdateDoc(doc, bundle)) => {
                // Only a session playing this project's timeline follows edits.
                if let Some(s) = session.as_mut().filter(|s| s.timeline.as_ref() == Some(&bundle)) {
                    let at = s.player.transport().position;
                    let playing = s.player.transport().is_playing();
                    // The frame on screen is the one rendered from `s.doc`.
                    let same = s.doc.as_ref().is_some_and(|old| crate::timeline::same_frame(old, &doc, at));
                    s.info = timeline_info(&doc, &bundle);
                    *relock(&shared.media) = Some(s.info.clone());
                    if !playing && (!viewer_shown() || same) {
                        // No frame is needed now: the frame on screen stays right (or nobody sees it). A parked
                        // preview stays parked; the document is applied before the next transport command.
                        s.pending = Some(doc);
                    } else if let Some(old) = session.take() {
                        session = Some(reopen(old, doc, &time, &mut audio_available));
                    }
                }
            }
            Ok(EngineMsg::ViewerShown) => {
                if let Some(s) = session.as_mut()
                    && let Some(doc) = s.pending.clone()
                    && !s
                        .doc
                        .as_ref()
                        .is_some_and(|old| crate::timeline::same_frame(old, &doc, s.player.transport().position))
                {
                    // The frame changed while the viewer was hidden: show the current one.
                    let now = time.now_us();
                    match s.apply_pending() {
                        None => {
                            let at = s.player.transport().position;
                            s.player.command(Command::Seek(at), now);
                        }
                        Some(doc) => {
                            if let Some(old) = session.take() {
                                session = Some(reopen(old, doc, &time, &mut audio_available));
                            }
                        }
                    }
                }
            }
            Ok(EngineMsg::PreviewDoc(doc, bundle)) => {
                if let Some(s) = session.as_mut().filter(|s| s.timeline.as_ref() == Some(&bundle))
                    && !s.player.transport().is_playing()
                    && let AnySource::Timeline(src) = s.player.source_mut()
                {
                    src.set_doc(doc);
                    let at = s.player.transport().position;
                    s.player.command(Command::Seek(at), time.now_us());
                }
            }
            Ok(EngineMsg::Close) => {
                session = None;
                crate::scopes::forget();
                pending_steps = 0;
                *relock(&shared.media) = None;
            }
            Ok(EngineMsg::Transport(cmd)) => {
                // A document that waited is applied first: a parked preview takes it as it resumes; one whose size,
                // rate or duration changed opens again.
                let mut reopened = false;
                if let Some(s) = session.as_mut().filter(|s| s.pending.is_some()) {
                    let parked = matches!(s.player.source_mut(), AnySource::Timeline(t) if t.is_parked());
                    match s.apply_pending() {
                        Some(doc) => {
                            if let Some(old) = session.take() {
                                session = Some(reopen(old, doc, &time, &mut audio_available));
                                reopened = true;
                            }
                        }
                        // A preview that is not parked rendered ahead with the old document: render from the play
                        // head again (a parked one does so as it resumes, below).
                        None if !parked => {
                            let at = s.player.transport().position;
                            s.player.command(Command::Seek(at), time.now_us());
                        }
                        None => {}
                    }
                }
                if let Some(s) = session.as_mut() {
                    let now = time.now_us();
                    // A session opened again for a waiting document resumes like a parked preview.
                    let was_parked = unpark(s, now) || reopened;
                    if was_parked {
                        resumed = Some(Instant::now());
                    }
                    if was_parked && starts_playback(cmd) {
                        // Nothing is rendered ahead yet: starting the clock now would drop the frames still being
                        // rendered. The request plays once the renderer is ahead (below).
                        deferred = Some((cmd, Instant::now()));
                    } else {
                        // Any other command replaces a deferred play; a second toggle cancels it.
                        let cancelled = deferred.take().is_some() && cmd == TransportCommand::TogglePlay;
                        if !cancelled {
                            transport(s, cmd, now, &mut pending_steps);
                        }
                    }
                }
            }
            Ok(EngineMsg::Volume(v, m)) => {
                (volume, muted) = (v.clamp(0.0, 1.0), m);
                if let Some(s) = session.as_mut() {
                    s.player.set_volume(volume as f32);
                    s.player.set_muted(muted);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if let Some(s) = session.as_mut() {
            if let Some((cmd, since)) = deferred
                && (since.elapsed() >= RESUME_WAIT
                    || matches!(s.player.source_mut(), AnySource::Timeline(t) if t.is_ahead()))
            {
                deferred = None;
                tracing::info!(waited_ms = since.elapsed().as_millis() as u64, "timeline preview resumed: playing");
                transport(s, cmd, time.now_us(), &mut pending_steps);
            }
            if pending_steps != 0 && s.player.is_settled() {
                let (cmd, delta) =
                    if pending_steps > 0 { (Command::StepForward, -1) } else { (Command::StepBackward, 1) };
                s.player.command(cmd, time.now_us());
                pending_steps += delta;
            }
            let out = s.player.tick(time.now_us());
            if let Some(t) = out.audio_restart {
                s.restart_audio(t);
                meters.restart();
            }
            s.feed_audio(&mut meters);
            let position = s.audio.as_ref().and_then(|a| a.out.ring().position());
            meters.emit(&app, time.now_us(), position, s.player.transport().is_playing());
            let shown = match out.present {
                Some(AnyFrame::Media(f)) => to_gpu_frame(f),
                Some(AnyFrame::Timeline(f)) => Some((crate::timeline::to_viewer(&f), ove_gpu::Transfer::Sdr)),
                None => None,
            };
            if shown.is_some()
                && let Some(started) = resumed.take()
            {
                tracing::info!(
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "timeline preview resumed: first frame"
                );
            }
            if let Some(f) = shown {
                let _ = viewer.send(ViewerMsg::Frame(f.0, f.1));
            }
            if let Some(err) = out.error {
                let name = s.info.name.clone();
                let offline = !std::path::Path::new(&s.info.path).exists();
                let message = if offline {
                    format!(
                        "“{name}” is offline: the file was moved, deleted or its drive was disconnected. Playback stopped."
                    )
                } else {
                    format!("Playback of “{name}” stopped: {err}.")
                };
                let _ = AppErrorRaised(AppError::new(
                    if offline { ErrorCode::NotFound } else { ErrorCode::Corrupt },
                    message,
                ))
                .emit(&app);
                s.player.command(Command::Pause, time.now_us());
            }
            let d = s.player.diagnostics();
            let out = s.audio.as_ref().map(|a| a.out.status());
            let path = match s.player.source_mut() {
                AnySource::Media(w) => w.decode_path().to_string(),
                AnySource::Timeline(t) => format!(
                    "timeline compositor ({}; {} ms/frame)",
                    crate::worker::relock(&t.backend),
                    t.render_ms.load(std::sync::atomic::Ordering::Relaxed)
                ),
            };
            if !busy
                && active.elapsed() >= PARK_AFTER
                && let AnySource::Timeline(t) = s.player.source_mut()
            {
                if !t.is_parked() {
                    tracing::info!(
                        idle_s = PARK_AFTER.as_secs(),
                        "timeline preview parked: decoders and frames released"
                    );
                }
                t.park();
            }
            *relock(&shared.diag) = EngineDiag {
                decode_path: path,
                dropped_frames: d.dropped_frames,
                presented_frames: d.presented_frames,
                av_offset_ms: (d.av_offset.count > 0).then(|| d.av_offset.mean_us as f64 / 1000.0),
                seek_p95_ms: (d.seek_latency.count > 0).then(|| d.seek_latency.p95_us as f64 / 1000.0),
                audio_device: out.as_ref().and_then(|o| o.device.clone()),
                audio_device_changes: out.as_ref().map_or(0, |o| o.device_changes),
            };
        }
        let snap = snapshot(session.as_ref(), volume, muted, audio_available);
        if last_sent.as_ref().is_some_and(|l| l.playing && !snap.playing) {
            // The counts so far, for performance checks of a release build (the overlay shows them live).
            let d = relock(&shared.diag);
            tracing::info!(
                presented = d.presented_frames,
                dropped = d.dropped_frames,
                av_offset_ms = d.av_offset_ms.map(|v| format!("{v:.1}")).unwrap_or_default(),
                path = %d.decode_path,
                "playback stopped"
            );
            log_stages();
        }
        if last_sent.as_ref() != Some(&snap) {
            *relock(&shared.state) = snap.clone();
            let _ = PlaybackChanged(snap.clone()).emit(&app);
            last_sent = Some(snap);
        }
    }
}

/// Logs the stage timings since the last call and starts counting again (only with `OVE_STAGE_TIMINGS=1`).
fn log_stages() {
    use ove_render::stages;
    if !stages::enabled() {
        return;
    }
    for (stage, s) in stages::snapshot() {
        tracing::info!(
            stage = stage.name(),
            calls = s.count,
            mean_ms = format!("{:.2}", s.mean_ms()),
            median_ms = format!("{:.2}", s.median_ms),
            p95_ms = format!("{:.2}", s.p95_ms),
            "stage timing"
        );
    }
    stages::reset();
}

/// The engine's wait between playback ticks. Frames are shown at the tick after they fall due, so a frame shorter than
/// the tick can be superseded: variable-frame-rate files have frames of 8-10 ms.
const BUSY_TICK: Duration = Duration::from_millis(2);
/// The wait for a message while nothing plays.
const IDLE_WAIT: Duration = Duration::from_millis(20);

/// The next message while playing, waiting at most [`BUSY_TICK`]. A channel wait with a timeout sleeps in steps of
/// the system timer (15.6 ms on Windows: a 4 ms wait took 15.5 ms, so the player ticked at about 64 Hz and dropped 7-11
/// short frames of the VFR test files in 3 s), while `thread::sleep` uses a high-resolution timer (4.2 ms for 4 ms).
/// On macOS ordinary timers are coalesced (a 2 ms sleep took 10 ms on GitHub's macOS runner), so the tick waits with
/// [`ove_media::precise::sleep`], a critical timer there.
fn recv_busy(rx: &Receiver<EngineMsg>) -> Result<EngineMsg, RecvTimeoutError> {
    use std::sync::mpsc::TryRecvError;
    let map = |e: TryRecvError| match e {
        TryRecvError::Empty => RecvTimeoutError::Timeout,
        TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
    };
    match rx.try_recv() {
        Ok(m) => Ok(m),
        Err(TryRecvError::Empty) => {
            ove_media::precise::sleep(BUSY_TICK);
            rx.try_recv().map_err(map)
        }
        Err(e) => Err(map(e)),
    }
}

/// How long a play request waits for a resumed preview to render ahead before it plays anyway.
const RESUME_WAIT: Duration = Duration::from_secs(1);

/// True for the commands that start the clock.
fn starts_playback(cmd: TransportCommand) -> bool {
    matches!(
        cmd,
        TransportCommand::Play
            | TransportCommand::TogglePlay
            | TransportCommand::ShuttleForward
            | TransportCommand::ShuttleReverse
    )
}

/// Applies a transport command to the session (steps are queued and issued by the engine loop).
fn transport(s: &mut Session, cmd: TransportCommand, now_us: i64, pending_steps: &mut i64) {
    match cmd {
        TransportCommand::Step { frames } => {
            if s.player.transport().is_playing() {
                s.player.command(Command::Pause, now_us);
            }
            *pending_steps += i64::from(frames);
        }
        TransportCommand::SetLoop { .. } | TransportCommand::SetRate { .. } => {}
        _ => *pending_steps = 0,
    }
    for c in map_command(cmd, s) {
        s.player.command(c, now_us);
    }
}

/// Resumes a parked timeline preview before a transport command: a seek to the frame shown, so the source renders
/// again and the player waits for that frame before its clock runs. True when it was parked.
fn unpark(s: &mut Session, now_us: i64) -> bool {
    let parked = matches!(s.player.source_mut(), AnySource::Timeline(t) if t.is_parked());
    if parked {
        let at = s.player.transport().position;
        s.player.command(Command::Seek(at), now_us);
    }
    parked
}

/// Validates the path (plain-language errors for missing, folder, unsupported, empty) before decoding.
pub fn precheck(path: &std::path::Path) -> AppResult<()> {
    media::open(path).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{BUSY_TICK, EngineMsg, frame_index, recv_busy, to_gpu_frame, viewer_decoder_options};

    /// Playback ticks every few milliseconds on every platform (a channel wait with a timeout took 15.5 ms on Windows).
    #[test]
    fn a_busy_engine_ticks_every_few_milliseconds() {
        let (tx, rx) = std::sync::mpsc::channel::<EngineMsg>();
        let mut waits: Vec<f64> = (0..40)
            .map(|_| {
                let t = std::time::Instant::now();
                assert!(recv_busy(&rx).is_err());
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        waits.sort_by(f64::total_cmp);
        let median = waits[20];
        assert!(median < BUSY_TICK.as_secs_f64() * 1e3 + 4.0, "median wait {median:.2} ms");
        tx.send(EngineMsg::Close).unwrap();
        assert!(matches!(recv_busy(&rx), Ok(EngineMsg::Close)));
        drop(tx);
        assert!(matches!(recv_busy(&rx), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)));
    }
    use ove_media::VideoDecoder;

    /// harden-for-alpha 4.2: an HDR (PQ) source reaches the viewer as P010 with its transfer, and both the GPU
    /// pass and the CPU fallback tone-map it to the same SDR picture the decoder's own CPU tone-mapping gives.
    /// Uses `tests/media/files/hevc_hdr_vfr.mov` from the generated matrix; skipped with a message when it is absent.
    #[test]
    fn hdr_reaches_the_viewer_untouched_and_tone_maps_like_the_decoder() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/media/files/hevc_hdr_vfr.mov");
        if !path.is_file() {
            eprintln!("skipped: {} is missing (generate tests/media first)", path.display());
            return;
        }
        let mut opts = viewer_decoder_options();
        opts.hwaccel = ove_media::HwAccel::Off;
        let mut dec = ove_media::open_video(&path, opts).unwrap();
        let (frame, transfer) = to_gpu_frame(dec.next_frame().unwrap().unwrap()).unwrap();
        assert_eq!(frame.format, ove_gpu::PixelFormat::P010);
        assert_eq!(transfer, ove_gpu::Transfer::Pq);

        // The decoder's CPU tone-mapping (the SDR path the viewer used before) as the reference.
        let sdr = ove_media::DecoderOptions { hwaccel: ove_media::HwAccel::Off, ..Default::default() };
        let mut dec = ove_media::open_video(&path, sdr).unwrap();
        let (reference, t) = to_gpu_frame(dec.next_frame().unwrap().unwrap()).unwrap();
        assert_eq!((reference.format, t), (ove_gpu::PixelFormat::Rgba8, ove_gpu::Transfer::Sdr));
        let (w, h) = (frame.width, frame.height);
        let want = ove_gpu::cpu::compose_letterboxed(&reference, w, h, [0, 0, 0, 255]);
        let cpu = ove_gpu::cpu::compose_letterboxed_with_transfer(&frame, transfer, w, h, [0, 0, 0, 255]);
        let mean =
            |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as f64).sum::<f64>() / a.len() as f64;
        let cpu_diff = mean(&cpu, &want);
        eprintln!("CPU fallback against the decoder's tone-mapping: mean {cpu_diff:.2}/255");
        assert!(cpu_diff < 2.0, "CPU fallback mean difference {cpu_diff}");
        // The GPU pass, when an adapter exists (any, software included).
        match ove_gpu::GpuContext::new(ove_gpu::GpuOptions { allow_software: true }) {
            Ok(ctx) => {
                let adapter = ctx.summary();
                let mut r = ove_gpu::ViewerRenderer::new(ctx);
                r.upload_with_transfer(&frame, transfer).unwrap();
                let (gpu, _) = r.render_to_rgba(w, h).unwrap();
                let gpu_diff = mean(&gpu, &want);
                eprintln!("GPU ({adapter}) against the decoder's tone-mapping: mean {gpu_diff:.2}/255");
                assert!(gpu_diff < 2.0, "GPU mean difference {gpu_diff}");
            }
            Err(e) => eprintln!("GPU part skipped: no adapter ({e})"),
        }
    }

    #[test]
    fn frame_index_is_exact_at_frame_boundaries() {
        for (fps, n) in [(25.0, 72), (30.0, 100), (24.0, 1), (60.0, 3599)] {
            for k in 0..n {
                let pts = (k as f64 / fps * 1e6).round() as i64;
                assert_eq!(frame_index(pts, fps), k, "fps {fps} frame {k}");
            }
        }
        // NTSC rates: 29.97 fps pts rounded to microseconds.
        let fps = 30000.0 / 1001.0;
        for k in 0..2000u32 {
            let pts = (k as f64 * 1001.0 / 30000.0 * 1e6).round() as i64;
            assert_eq!(frame_index(pts, fps), k);
        }
    }
}
