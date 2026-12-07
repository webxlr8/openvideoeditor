//! Timeline playback: a frame source that composites the open project's timeline on a worker thread, ahead of the
//! playhead, for the same player (clock, transport, A/V sync) that plays single files.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, TrySendError, channel, sync_channel};
use std::time::Duration;

use ove_core::model::Document;
use ove_playback::{FrameSource, PresentableFrame, SourcePoll};
use ove_render::Rgba;

/// Preview height of the composited timeline on the CPU backend. The preview frame rate is the timeline's own
/// (`fps`, default 30).
pub const PREVIEW_HEIGHT: u32 = 540;
/// Preview height when the GPU backend composites (design: preview resolution).
pub const GPU_PREVIEW_HEIGHT: u32 = 1080;

/// The preview height for a backend.
pub fn preview_height(backend: &str) -> u32 {
    if backend == "gpu" { GPU_PREVIEW_HEIGHT } else { PREVIEW_HEIGHT }
}

/// Start of frame `i` on the timeline's frame grid.
pub fn frame_us(i: i64, fps: f64) -> i64 {
    ove_core::time::frame_time(i, fps)
}

/// The frame showing at `t_us`.
fn frame_at(t_us: i64, fps: f64) -> i64 {
    ((t_us as f64 * fps / 1e6) + 1e-6).floor() as i64
}

#[derive(Debug, Clone)]
pub struct TimelineFrame {
    pub generation: u64,
    pub pts_us: i64,
    pub duration_us: i64,
    pub image: Arc<Rgba>,
}

impl PresentableFrame for TimelineFrame {
    fn pts_us(&self) -> i64 {
        self.pts_us
    }
    fn duration_us(&self) -> i64 {
        self.duration_us
    }
}

enum Ctl {
    Seek(i64, u64),
    /// Render with this document from now on (a transient preview; the duration stays).
    Doc(Arc<Document>),
    /// Stop rendering ahead and close the decoders until the next seek (an idle preview, see [`TimelineSource::park`]).
    Park,
}

/// Renders frames from a position forward on its own thread.
pub struct TimelineSource {
    ctl: Sender<Ctl>,
    frames: Receiver<TimelineFrame>,
    generation: Arc<AtomicU64>,
    /// Generation + 1 of the last request rendered through to the end (0: none).
    done: Arc<AtomicU64>,
    end_us: i64,
    sent_eof: bool,
    /// Render time of the last frame, for diagnostics.
    pub render_ms: Arc<AtomicU64>,
    /// The compositing backend and why, for diagnostics ("GPU, <adapter>" or "CPU — <reason>").
    pub backend: Arc<std::sync::Mutex<String>>,
    /// Parked: nothing is rendered ahead and the decoders are closed until the next seek.
    parked: bool,
    /// The renderer has filled its queue (or reached the end) since the last seek.
    ahead: Arc<AtomicBool>,
}

impl TimelineSource {
    pub fn new(doc: Arc<Document>, bundle: PathBuf) -> TimelineSource {
        let (ctl_tx, ctl_rx) = channel::<Ctl>();
        let (tx, rx) = sync_channel::<TimelineFrame>(4);
        let generation = Arc::new(AtomicU64::new(0));
        let render_ms = Arc::new(AtomicU64::new(0));
        let done = Arc::new(AtomicU64::new(0));
        let backend = Arc::new(std::sync::Mutex::new("starting".to_string()));
        let ahead = Arc::new(AtomicBool::new(false));
        let end_us = doc.duration();
        let (g, rm, dn, be, ah) = (generation.clone(), render_ms.clone(), done.clone(), backend.clone(), ahead.clone());
        let _ = crate::worker::spawn_contained("timeline render", move || {
            render_loop(doc, bundle, ctl_rx, tx, g, Diag { render_ms: rm, backend: be, ahead: ah }, dn)
        });
        TimelineSource {
            ctl: ctl_tx,
            frames: rx,
            generation,
            done,
            end_us,
            sent_eof: false,
            render_ms,
            backend,
            parked: false,
            ahead,
        }
    }

    pub fn duration_us(&self) -> i64 {
        self.end_us
    }
    /// Renders from now on with `doc`, keeping the renderer, its decoders and caches (a viewer handle drag). The
    /// caller seeks to show the current frame with it.
    pub fn set_doc(&mut self, doc: Arc<Document>) {
        let _ = self.ctl.send(Ctl::Doc(doc));
    }

    /// Gives an idle preview's memory back: the frames rendered ahead are dropped, the renderer stops rendering ahead
    /// and closes its decoders (about 100 MB each for 4K). The next [`FrameSource::seek`] resumes; the player waits
    /// for that frame before its clock runs, so resuming costs latency, not dropped frames. Calling it again while
    /// parked only drops a frame that was already on its way.
    pub fn park(&mut self) {
        if !self.parked {
            self.parked = true;
            self.ahead.store(false, Ordering::SeqCst);
            // Frames rendered for the old generation are dropped by the renderer instead of being sent.
            self.generation.fetch_add(1, Ordering::SeqCst);
            let _ = self.ctl.send(Ctl::Park);
        }
        while self.frames.try_recv().is_ok() {}
    }

    pub fn is_parked(&self) -> bool {
        self.parked
    }

    /// The renderer has filled its queue ahead of the play head (or rendered through the end) since the last seek.
    pub fn is_ahead(&self) -> bool {
        self.ahead.load(Ordering::SeqCst)
    }
}

/// What the render loop reports: diagnostics for the overlay, and whether it is ahead of the play head.
struct Diag {
    render_ms: Arc<AtomicU64>,
    backend: Arc<std::sync::Mutex<String>>,
    ahead: Arc<AtomicBool>,
}

fn render_loop(
    mut doc: Arc<Document>,
    bundle: PathBuf,
    ctl: Receiver<Ctl>,
    out: SyncSender<TimelineFrame>,
    generation: Arc<AtomicU64>,
    diag: Diag,
    done: Arc<AtomicU64>,
) {
    let (backend, status) = crate::compositing::backend();
    let mut renderer = ove_render::Renderer::with_backend(Some(&bundle), preview_height(&status.backend), backend);
    *crate::worker::relock(&diag.backend) = crate::compositing::label(&status);
    let mut fell_back = false;
    // Playback reads proxies when the project says so; export and agent frames never do.
    renderer.set_use_proxies(ove_render::proxy::enabled(&doc));
    // Frames are read in order: every layer decodes ahead on its own thread while this one composites.
    renderer.set_read_ahead(ove_render::sources::READ_AHEAD_FRAMES);
    let end = doc.duration();
    let fps = doc.fps();
    let mut gen_now = 0u64;
    let mut next: Option<i64> = Some(0);
    loop {
        // Newest control message wins.
        loop {
            match ctl.try_recv() {
                Ok(Ctl::Seek(t, g)) => {
                    gen_now = g;
                    next = Some(frame_at(t, fps));
                }
                Ok(Ctl::Doc(d)) => {
                    // A changed project setting (proxies) applies to the new document too.
                    renderer.set_use_proxies(ove_render::proxy::enabled(&d));
                    doc = d;
                }
                Ok(Ctl::Park) => {
                    next = None;
                    renderer.release_media();
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        let Some(i) = next else {
            match ctl.recv_timeout(Duration::from_millis(50)) {
                Ok(Ctl::Seek(t, g)) => {
                    gen_now = g;
                    next = Some(frame_at(t, fps));
                }
                Ok(Ctl::Doc(d)) => {
                    // A changed project setting (proxies) applies to the new document too.
                    renderer.set_use_proxies(ove_render::proxy::enabled(&d));
                    doc = d;
                }
                Ok(Ctl::Park) => renderer.release_media(),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
            continue;
        };
        let pts = frame_us(i, fps);
        if pts >= end.max(1) {
            done.store(gen_now + 1, Ordering::SeqCst);
            if generation.load(Ordering::SeqCst) == gen_now {
                diag.ahead.store(true, Ordering::SeqCst);
            }
            next = None;
            continue;
        }
        let started = std::time::Instant::now();
        let image = Arc::new(renderer.render(&doc, pts));
        diag.render_ms.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
        if !fell_back && let Some(why) = renderer.fallback() {
            // A GPU device loss: the renderer carries on with the CPU backend; say so in the overlay.
            fell_back = true;
            crate::compositing::fell_back(why);
            *crate::worker::relock(&diag.backend) = format!("CPU — {why}");
        }
        let mut frame =
            TimelineFrame { generation: gen_now, pts_us: pts, duration_us: frame_us(i + 1, fps) - pts, image };
        // Hand it over, but give way to a seek while the queue is full.
        loop {
            match out.try_send(frame) {
                Ok(()) => break,
                Err(TrySendError::Full(f)) => {
                    if generation.load(Ordering::Relaxed) != gen_now {
                        break;
                    }
                    diag.ahead.store(true, Ordering::SeqCst);
                    frame = f;
                    std::thread::sleep(Duration::from_millis(3));
                }
                Err(TrySendError::Disconnected(_)) => return,
            }
        }
        next = Some(i + 1);
    }
}

impl FrameSource for TimelineSource {
    type Frame = TimelineFrame;

    fn seek(&mut self, t_us: i64) {
        self.parked = false;
        self.ahead.store(false, Ordering::SeqCst);
        let g = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        while self.frames.try_recv().is_ok() {}
        self.sent_eof = false;
        let _ = self.ctl.send(Ctl::Seek(t_us.clamp(0, self.end_us.max(1)), g));
    }

    fn poll(&mut self) -> SourcePoll<TimelineFrame> {
        let g = self.generation.load(Ordering::SeqCst);
        loop {
            match self.frames.try_recv() {
                Ok(f) if f.generation == g => return SourcePoll::Frame(f),
                Ok(_) => continue,
                Err(TryRecvError::Empty) => {
                    if !self.sent_eof && self.done.load(Ordering::SeqCst) == g + 1 {
                        self.sent_eof = true;
                        return SourcePoll::Eof;
                    }
                    return SourcePoll::Pending;
                }
                Err(TryRecvError::Disconnected) => return SourcePoll::Error("the timeline renderer stopped".into()),
            }
        }
    }
}

/// Media fields that never change a frame: the speaker map (add-speakers-and-caption-tools) and the display name.
const NON_VISUAL_MEDIA_FIELDS: &[&str] = &["speakerMap", "name"];
/// Project fields that never change a frame: the speaker list.
const NON_VISUAL_PROJECT_FIELDS: &[&str] = &["speakers"];

fn visual(fields: &ove_core::model::Fields, skip: &[&str]) -> Vec<(String, serde_json::Value)> {
    fields.iter().filter(|(k, _)| !skip.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// True when every media item has the same drawn fields in both documents (speaker maps and names aside).
pub fn same_media(old: &Document, new: &Document) -> bool {
    old.project.media.len() == new.project.media.len()
        && old.project.media.iter().all(|(id, m)| {
            new.project.media.get(id).is_some_and(|n| {
                visual(&m.fields, NON_VISUAL_MEDIA_FIELDS) == visual(&n.fields, NON_VISUAL_MEDIA_FIELDS)
            })
        })
}

/// True when `new` draws the same frame as `old` at `t_us` on the main timeline, so a revision need not render the
/// preview again (a speaker rename, a marker, an edit elsewhere on the timeline). Conservative: anything it cannot
/// prove unchanged (frame size or rate, duration, tracks, project settings, a nested timeline, the media drawn) counts
/// as a change.
pub fn same_frame(old: &Document, new: &Document, t_us: i64) -> bool {
    use ove_render::eval::{LayerKind, layers_at};
    if old.project.aspect_ratio != new.project.aspect_ratio
        || old.fps() != new.fps()
        || old.duration() != new.duration()
        || old.extra != new.extra
        || old.project.tracks != new.project.tracks
        || old.project.timelines != new.project.timelines
        || visual(&old.project.extra, NON_VISUAL_PROJECT_FIELDS)
            != visual(&new.project.extra, NON_VISUAL_PROJECT_FIELDS)
    {
        return false;
    }
    let layers = layers_at(old, t_us);
    if layers != layers_at(new, t_us) {
        return false;
    }
    layers.iter().all(|l| {
        let media = match &l.kind {
            LayerKind::Video { media_id, .. } | LayerKind::Image { media_id } | LayerKind::Lottie { media_id } => {
                media_id
            }
            // A nested timeline draws other items: unchanged only when no item changed at all.
            LayerKind::Nest { .. } => return old.project.items == new.project.items,
            _ => return true,
        };
        let fields = |d: &Document| d.project.media.get(media).map(|m| visual(&m.fields, NON_VISUAL_MEDIA_FIELDS));
        fields(old) == fields(new) && old.registry.get(media) == new.registry.get(media)
    })
}

/// Converts a composited frame for the viewer (the frame being presented).
pub fn to_viewer(f: &TimelineFrame) -> ove_gpu::VideoFrame {
    // The colour panel's scopes show the frame the viewer shows.
    crate::scopes::offer(&f.image, f.pts_us);
    crate::scopes::remember(&f.image, f.pts_us, f.duration_us);
    // One copy into the viewer's shared buffer (cloning the image first made two).
    let mut frame = ove_gpu::VideoFrame::rgba(f.image.w, f.image.h, Vec::new(), f.pts_us);
    frame.planes = vec![std::sync::Arc::from(&f.image.data[..])];
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_doc() -> Arc<Document> {
        use ove_core::ops::{Op, apply_batch};
        use serde_json::json;
        let ops = vec![
            Op::AddTrack { track: json!({"id": "t", "name": "T", "order": 0, "type": "video"}) },
            Op::AddItem {
                item: json!({"id": "x", "trackId": "t", "type": "text", "startTime": 0, "endTime": 4, "textContent": "HI", "fontSize": 100, "color": "#ffffff"}),
            },
        ];
        Arc::new(apply_batch(&Document::new("p", "P", 1), &ops).unwrap().doc)
    }

    fn wait_frame(src: &mut TimelineSource) -> TimelineFrame {
        let started = std::time::Instant::now();
        loop {
            match src.poll() {
                SourcePoll::Frame(f) => return f,
                SourcePoll::Pending if started.elapsed() < Duration::from_secs(20) => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                other => panic!("no frame: {}", matches!(other, SourcePoll::Pending)),
            }
        }
    }

    #[test]
    fn a_parked_preview_drops_its_frames_renders_nothing_and_resumes_on_seek() {
        let bundle = tempfile::tempdir().unwrap();
        let mut src = TimelineSource::new(text_doc(), bundle.path().to_path_buf());
        assert_eq!(wait_frame(&mut src).pts_us, 0);
        // The renderer fills its queue ahead of the play head.
        std::thread::sleep(Duration::from_millis(500));
        assert!(src.is_ahead(), "the queue is full");
        src.park();
        assert!(src.is_parked());
        assert!(!src.is_ahead());
        // A frame already on its way when the renderer got the request is dropped by the next park call.
        std::thread::sleep(Duration::from_millis(300));
        src.park();
        std::thread::sleep(Duration::from_millis(500));
        assert!(src.frames.try_recv().is_err(), "nothing is rendered ahead while parked");
        assert!(matches!(src.poll(), SourcePoll::Pending));
        // A seek resumes at the frame asked for.
        src.seek(1_000_000);
        assert!(!src.is_parked());
        assert_eq!(wait_frame(&mut src).pts_us, frame_us(30, 30.0));
        assert_eq!(wait_frame(&mut src).pts_us, frame_us(31, 30.0), "and renders ahead again");
        let started = std::time::Instant::now();
        while !src.is_ahead() && started.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(src.is_ahead(), "ahead again once its queue is full: a deferred play may start");
    }

    /// `doc` with `ops` applied.
    fn edited(doc: &Document, ops: serde_json::Value) -> Document {
        let ops: Vec<ove_core::ops::Op> = serde_json::from_value(ops).unwrap();
        ove_core::ops::apply_batch(doc, &ops).unwrap().doc
    }

    /// A clip of media `m` from 0 to 4 s, a title from 0 to 2 s and another from 2 to 4 s.
    fn clip_doc() -> Document {
        use serde_json::json;
        edited(
            &text_doc(),
            json!([
                {"op": "addMedia", "media": {"id": "m", "data": {"type": "video", "fileName": "a.mp4", "duration": 4}},
                 "entry": {"mediaId": "m", "nativePath": "a.mp4", "ownedByBundle": false}},
                {"op": "addTrack", "track": {"id": "v", "name": "V", "order": 1, "type": "video"}},
                {"op": "addItem", "item": {"id": "c", "trackId": "v", "type": "video", "startTime": 0, "endTime": 4, "mediaItemId": "m"}},
                {"op": "addItem", "item": {"id": "y", "trackId": "t", "type": "text", "startTime": 4, "endTime": 6, "textContent": "LATER"}}
            ]),
        )
    }

    /// add-model-runtime R10: a revision renders the preview again only when the frame at the play head changes.
    #[test]
    fn the_frame_counts_as_unchanged_only_for_edits_that_cannot_change_it() {
        use serde_json::json;
        let old = clip_doc();
        let at = 1_000_000;
        assert!(same_frame(&old, &old, at));
        // Speakers, a marker, a project speaker list, a media display name: never drawn.
        let speakers = edited(
            &old,
            json!([{"op": "updateMedia", "id": "m", "set": {"speakerMap": {"c0": "S1"}, "name": "Talk"}}]),
        );
        assert!(same_frame(&old, &speakers, at));
        let marker = edited(&old, json!([{"op": "addMarker", "marker": {"id": "k", "at": 1}}]));
        assert!(same_frame(&old, &marker, at));
        let list = edited(&old, json!([{"op": "updateProject", "set": {"speakers": [{"id": "S1", "name": "Host"}]}}]));
        assert!(same_frame(&old, &list, at));
        // An item that is not on screen at the play head (the title from 4 s), keeping the duration.
        let later = edited(&old, json!([{"op": "updateItem", "id": "y", "set": {"textContent": "CHANGED"}}]));
        assert!(same_frame(&old, &later, at));
        assert!(!same_frame(&old, &later, 5_000_000), "but it is at 5 s");
        // Anything drawn at the play head, the media it reads, the frame size, rate or duration: changed.
        let title = edited(&old, json!([{"op": "updateItem", "id": "x", "set": {"textContent": "NEW"}}]));
        assert!(!same_frame(&old, &title, at));
        let added = edited(
            &old,
            json!([{"op": "addItem", "item": {"id": "z", "trackId": "t", "type": "text", "startTime": 0, "endTime": 2, "textContent": "Z"}}]),
        );
        assert!(!same_frame(&old, &added, at));
        let relinked = edited(&old, json!([{"op": "updateMedia", "id": "m", "entrySet": {"nativePath": "b.mp4"}}]));
        assert!(!same_frame(&old, &relinked, at));
        let colour = edited(&old, json!([{"op": "updateMedia", "id": "m", "set": {"colorSpace": "rec2020"}}]));
        assert!(!same_frame(&old, &colour, at));
        let aspect = edited(&old, json!([{"op": "setAspectRatio", "aspectRatio": "9:16"}]));
        assert!(!same_frame(&old, &aspect, at));
        let longer = edited(&old, json!([{"op": "updateItem", "id": "y", "set": {"endTime": 8}}]));
        assert!(!same_frame(&old, &longer, at), "the duration changed");
        let proxies = edited(&old, json!([{"op": "updateProject", "set": {"useProxies": true}}]));
        assert!(!same_frame(&old, &proxies, at), "a project setting");
    }

    #[test]
    fn the_gpu_previews_at_1080_lines() {
        assert_eq!(preview_height("gpu"), 1080);
        assert_eq!(preview_height("cpu"), 540);
    }
}
