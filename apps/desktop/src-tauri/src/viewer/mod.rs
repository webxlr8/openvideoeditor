//! The native viewer: a GPU surface aligned with the viewer rectangle of the UI (design D2/D3).
//!
//! Layering candidates live behind [`NativeLayer`]:
//! - candidate 1 "below": a native surface under a transparent web view (macOS: CAMetalLayer view
//!   below the WKWebView; Windows: child HWND at the bottom of the z-order under WebView2),
//! - candidate 2 "above": the same native surface placed above the web view,
//! - candidate 3 "stream": no native surface; frames are rendered offscreen and streamed to a
//!   canvas in the UI. Used on Linux (development only) and as the fallback everywhere.
//!
//! Rendering runs on one "viewer" thread that owns the GPU objects; platform view/window calls
//! run on the main thread.

use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::worker::relock;

use serde::{Deserialize, Serialize};
use specta::Type;

use ove_gpu::{GpuContext, GpuOptions, LogicalRect, PresentOutcome, VideoFrame, ViewerRenderer, ViewerSurface};

#[cfg(target_os = "macos")]
pub mod macos;
pub mod stream;
#[cfg(windows)]
pub mod windows;

/// The viewer element's rectangle as measured by the UI, in CSS pixels relative to the web view,
/// plus the device pixel ratio. `visible: false` (or a zero size) hides the surface.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ViewerRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale_factor: f64,
    pub visible: bool,
}

impl ViewerRect {
    pub fn hidden() -> Self {
        ViewerRect { x: 0.0, y: 0.0, width: 0.0, height: 0.0, scale_factor: 1.0, visible: false }
    }

    pub fn is_shown(&self) -> bool {
        self.visible && self.width >= 1.0 && self.height >= 1.0
    }

    pub fn physical(&self) -> ove_gpu::PhysicalRect {
        let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 { self.scale_factor } else { 1.0 };
        LogicalRect { x: self.x, y: self.y, width: self.width, height: self.height }.to_physical(scale)
    }
}

/// Which presentation path is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ViewerBackend {
    /// Candidate 1: native surface below a transparent web view.
    NativeBelow,
    /// Candidate 2: native surface above the web view.
    NativeAbove,
    /// Candidate 3: offscreen render streamed to a canvas.
    Stream,
}

/// Native view/window hosting the GPU surface. Methods are called on the main thread.
pub trait NativeLayer: Send {
    fn backend(&self) -> ViewerBackend;
    /// Positions and shows/hides the layer to match the viewer rectangle.
    fn apply_rect(&self, rect: &ViewerRect);
    /// The raw surface target for wgpu.
    ///
    /// # Safety
    /// The returned target is valid while `self` is alive.
    unsafe fn surface_target(&self) -> ove_gpu::wgpu::SurfaceTargetUnsafe;
}

/// Messages to the viewer thread.
pub enum ViewerMsg {
    /// A frame and its transfer (PQ / HLG frames are tone-mapped to SDR when presented).
    Frame(VideoFrame, ove_gpu::Transfer),
    Rect(ViewerRect),
    /// Use a native layer's surface (the layer itself stays with the main thread).
    Attach {
        target: SendTarget,
        backend: ViewerBackend,
    },
    /// Diagnostics/test hook: destroy the GPU device as a driver reset would.
    LoseDevice,
    /// Forces a panic inside the viewer thread (crash-containment test hook).
    Panic,
    /// The frame on screen and its transfer (`None` before the first frame), for the feedback screenshot: on macOS the
    /// video is a native layer under the web view, so the web view's snapshot does not hold it.
    Grab(std::sync::mpsc::Sender<Option<(VideoFrame, ove_gpu::Transfer)>>),
    Quit,
}

/// A raw surface target moved to the viewer thread.
pub struct SendTarget(pub ove_gpu::wgpu::SurfaceTargetUnsafe);

// SAFETY: the target is only used to create the surface on the viewer thread; the native layer it
// points to is owned by the app state and outlives the viewer thread.
unsafe impl Send for SendTarget {}

/// Counters shown by the diagnostics overlay.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ViewerStats {
    pub backend: Option<ViewerBackend>,
    pub gpu_adapter: Option<String>,
    pub presented_frames: u32,
    /// Frames the engine sent that a newer frame replaced before the viewer could present them (a viewer slower than
    /// playback).
    pub superseded_frames: u32,
    /// Presentation time (seconds) of the frame on screen: the frame last presented (and streamed, see `stream_seq`).
    pub frame_time: Option<f64>,
    /// Number of the newest picture published to the page (stream presenter); the page marks the canvas with the
    /// number it painted (`data-seq`).
    pub stream_seq: f64,
    pub frame_width: u32,
    pub frame_height: u32,
    pub pixel_format: Option<String>,
    pub copies_last_frame: u32,
    pub last_present_ms: f64,
    pub device_recoveries: u32,
    pub physical_width: u32,
    pub physical_height: u32,
    pub image_x: i32,
    pub image_y: i32,
    pub image_width: u32,
    pub image_height: u32,
    /// Time from the last seek/step request to the frame being presented.
    pub last_seek_ms: Option<f64>,
}

/// Callbacks from the viewer thread to the app.
pub struct ViewerHooks {
    /// A streamed frame is ready (candidate 3).
    pub on_stream_frame: Box<dyn Fn(u64, u32, u32) + Send>,
    /// A contained failure to report to the UI.
    pub on_error: Box<dyn Fn(crate::error::AppError) + Send>,
    /// The presentation path changed.
    pub on_backend: Box<dyn Fn(ViewerBackend) + Send>,
}

struct ViewerThread {
    renderer: Option<ViewerRenderer>,
    /// The device has been opened (or failed to open); see [`ViewerThread::ensure_renderer`].
    gpu_tried: bool,
    seek_started: Arc<Mutex<Option<Instant>>>,
    surface: Option<ViewerSurface>,
    rect: ViewerRect,
    stream: Arc<stream::StreamSink>,
    stats: Arc<Mutex<ViewerStats>>,
    hooks: ViewerHooks,
    /// CPU fallback keeps the last frame when there is no GPU.
    last_frame: Option<VideoFrame>,
    /// The transfer of `last_frame` (the CPU fallback tone-maps HDR with it).
    last_transfer: ove_gpu::Transfer,
}

/// Starts the viewer thread. GPU initialisation happens on that thread so app start is not
/// delayed by adapter enumeration.
pub fn spawn(
    rx: Receiver<ViewerMsg>,
    stream: Arc<stream::StreamSink>,
    stats: Arc<Mutex<ViewerStats>>,
    seek_started: Arc<Mutex<Option<Instant>>>,
    hooks: ViewerHooks,
    gpu_ready: Sender<String>,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name("viewer".into()).spawn(move || {
        // Only the adapter here, for the startup log and diagnostics; the device opens with the first frame
        // (`ensure_renderer`), so screens without video do not hold it.
        let gpu_tried = match GpuContext::probe(GpuOptions { allow_software: true }) {
            Ok(summary) => {
                let summary = summary.to_string();
                let _ = gpu_ready.send(summary.clone());
                relock(&stats).gpu_adapter = Some(summary);
                false
            }
            Err(e) => {
                tracing::error!("GPU unavailable, viewer uses the CPU fallback: {e}");
                let _ = gpu_ready.send(format!("none ({e})"));
                true
            }
        };
        {
            let mut s = relock(&stats);
            s.backend = Some(ViewerBackend::Stream);
        }
        let mut t = ViewerThread {
            renderer: None,
            gpu_tried,
            seek_started,
            surface: None,
            rect: ViewerRect::hidden(),
            stream,
            stats,
            hooks,
            last_frame: None,
            last_transfer: ove_gpu::Transfer::Sdr,
        };
        while let Ok(msg) = rx.recv() {
            // Everything waiting is handled at once, and of its frames only the newest is presented. A viewer slower
            // than the engine (a software GPU) otherwise queued every frame of playback: the editor grew by the
            // frames' size (8 MB each at 1080p) every second, and after a seek the viewer still showed the old
            // position's frames for seconds.
            let batch = latest_frame_only(std::iter::once(msg).chain(rx.try_iter()).collect());
            if batch.superseded > 0 {
                relock(&t.stats).superseded_frames += batch.superseded;
            }
            for msg in batch.msgs {
                if matches!(msg, ViewerMsg::Quit) {
                    return;
                }
                // A panic while handling one message is contained: logged (with backtrace by the
                // panic hook), reported to the UI, and the thread keeps serving.
                if let Err(e) = crate::worker::contain("the viewer", || t.handle(msg)) {
                    (t.hooks.on_error)(e);
                }
            }
        }
    })
}

/// Messages to handle in order, and how many frames were left out.
struct Batch {
    msgs: Vec<ViewerMsg>,
    superseded: u32,
}

/// `msgs` in order without the frames a later frame in `msgs` supersedes.
fn latest_frame_only(msgs: Vec<ViewerMsg>) -> Batch {
    let last = msgs.iter().rposition(|m| matches!(m, ViewerMsg::Frame(..)));
    let total = msgs.len();
    let msgs: Vec<ViewerMsg> = msgs
        .into_iter()
        .enumerate()
        .filter(|(i, m)| !matches!(m, ViewerMsg::Frame(..)) || Some(*i) == last)
        .map(|(_, m)| m)
        .collect();
    let superseded = (total - msgs.len()) as u32;
    Batch { msgs, superseded }
}

impl ViewerThread {
    fn handle(&mut self, msg: ViewerMsg) {
        match msg {
            ViewerMsg::Frame(frame, transfer) => {
                let started = Instant::now();
                self.ensure_renderer();
                if let Some(r) = self.renderer.as_mut() {
                    let mut uploaded = r.recover_if_lost(None).and_then(|_| r.upload_with_transfer(&frame, transfer));
                    // Lost during the upload (see `present`): recover and upload again.
                    if uploaded.is_err() && r.context().is_lost() {
                        uploaded = r.recover_if_lost(None).and_then(|_| r.upload_with_transfer(&frame, transfer));
                    }
                    if let Err(e) = uploaded {
                        tracing::warn!("frame upload failed: {e}");
                        (self.hooks.on_error)(e.into());
                        return;
                    }
                }
                {
                    let mut s = relock(&self.stats);
                    s.frame_width = frame.width;
                    s.frame_height = frame.height;
                    // An HDR frame names its transfer too ("P010 Pq"): the diagnostics overlay shows the GPU HDR path.
                    s.pixel_format = Some(match transfer {
                        ove_gpu::Transfer::Sdr => format!("{:?}", frame.format),
                        t => format!("{:?} {t:?}", frame.format),
                    });
                    s.copies_last_frame = 1;
                }
                self.last_frame = Some(frame);
                self.last_transfer = transfer;
                self.present();
                // Stage timings (`OVE_STAGE_TIMINGS=1`): the frame's upload to the viewer and its present.
                ove_render::stages::record(ove_render::stages::Stage::Present, started.elapsed().as_secs_f64() * 1e3);
            }
            ViewerMsg::Rect(rect) => {
                self.rect = rect;
                self.resize_surface();
                self.present();
            }
            ViewerMsg::Attach { target, backend } => self.attach(target, backend),
            ViewerMsg::LoseDevice => {
                if let Some(r) = &self.renderer {
                    r.context().simulate_device_loss();
                }
                self.present();
            }
            #[allow(clippy::panic, reason = "deliberate: diagnostics hook that exercises viewer panic recovery")]
            ViewerMsg::Panic => panic!("forced viewer panic (diagnostics)"),
            ViewerMsg::Grab(reply) => {
                let _ = reply.send(self.last_frame.clone().map(|f| (f, self.last_transfer)));
            }
            ViewerMsg::Quit => {}
        }
    }

    /// Opens the GPU device on first use. With a discrete GPU on Windows a device holds about 100 MB of working set,
    /// so Home and the other screens without video do without it, and the viewer shares the device with the timeline
    /// compositor ([`GpuContext::shared`]). Tried once: after a failure the viewer stays on the CPU fallback.
    fn ensure_renderer(&mut self) {
        if self.gpu_tried {
            return;
        }
        self.gpu_tried = true;
        let started = Instant::now();
        match GpuContext::shared() {
            Ok(ctx) => {
                self.renderer = Some(ViewerRenderer::new(ctx));
                tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "viewer GPU device opened");
            }
            Err(e) => {
                tracing::error!("GPU unavailable, viewer uses the CPU fallback: {e}");
                // The adapter was found at start but the device did not open: diagnostics must not show a GPU.
                relock(&self.stats).gpu_adapter = None;
            }
        }
    }

    fn attach(&mut self, target: SendTarget, backend: ViewerBackend) {
        self.ensure_renderer();
        let Some(renderer) = &self.renderer else {
            tracing::warn!("no GPU: native layer not used, staying on the stream presenter");
            (self.hooks.on_backend)(ViewerBackend::Stream);
            return;
        };
        // SAFETY: the native layer behind `target` is owned by the app state for the app's life.
        match unsafe { ViewerSurface::from_raw(renderer, target.0) } {
            Ok(surface) => {
                tracing::info!(?backend, "native viewer surface attached");
                {
                    let mut s = relock(&self.stats);
                    s.backend = Some(backend);
                }
                self.surface = Some(surface);
                (self.hooks.on_backend)(backend);
                self.resize_surface();
                self.present();
            }
            Err(e) => {
                tracing::error!("native viewer surface failed, using the stream presenter: {e}");
                (self.hooks.on_backend)(ViewerBackend::Stream);
            }
        }
    }

    fn resize_surface(&mut self) {
        let phys = self.rect.physical();
        let (w, h) = if self.rect.is_shown() { (phys.width, phys.height) } else { (0, 0) };
        {
            let mut s = relock(&self.stats);
            s.physical_width = w;
            s.physical_height = h;
        }
        if let (Some(surface), Some(renderer)) = (self.surface.as_mut(), self.renderer.as_ref()) {
            surface.resize(renderer, w, h);
        }
    }

    fn present(&mut self) {
        let started = Instant::now();
        let shown = self.rect.is_shown();
        let mut info = None;
        let mut recovered = false;
        let mut published = None;
        if let (Some(surface), Some(renderer)) = (self.surface.as_mut(), self.renderer.as_mut()) {
            for _ in 0..3 {
                match surface.present(renderer) {
                    Ok(PresentOutcome::Presented(i)) => {
                        info = Some(i);
                        break;
                    }
                    Ok(PresentOutcome::Skipped) => break,
                    Ok(PresentOutcome::Reconfigured) => continue,
                    Ok(PresentOutcome::Recovered) => {
                        recovered = true;
                        continue;
                    }
                    Err(e) => {
                        tracing::warn!("present failed: {e}");
                        break;
                    }
                }
            }
        } else if shown {
            let phys = self.rect.physical();
            // Cap the streamed size; the canvas scales the rest (dev path only).
            let (w, h) = stream::cap_size(phys.width, phys.height);
            if let Some(renderer) = self.renderer.as_mut() {
                match renderer.recover_if_lost(None) {
                    Ok(true) => recovered = true,
                    Ok(false) => {}
                    Err(e) => tracing::warn!("GPU recovery failed: {e}"),
                }
                let mut rendered = renderer.render_to_rgba(w, h);
                // The device was lost during the render (another user of the shared device, or the driver): recover
                // and render the frame again, or it would stay unshown until the next frame or resize (a paused
                // viewer kept the old picture; a test that destroyed the shared device left another waiting).
                if rendered.is_err() && renderer.context().is_lost() {
                    match renderer.recover_if_lost(None) {
                        Ok(r) => {
                            tracing::info!("the GPU device was lost during the viewer's render; rendering again");
                            recovered |= r;
                            rendered = renderer.render_to_rgba(w, h);
                        }
                        Err(e) => tracing::warn!("GPU recovery failed: {e}"),
                    }
                }
                match rendered {
                    Ok((rgba, i)) => {
                        info = Some(i);
                        // The same picture again (an edit away from the playhead) is not sent to the page.
                        published = self.stream.publish_if_changed(w, h, rgba).map(|seq| (seq, w, h));
                    }
                    Err(e) => tracing::warn!("stream render failed: {e}"),
                }
            } else {
                // No GPU device yet (it opens with the first frame) or none at all: the CPU letterbox, or black at the
                // viewer's size until there is a frame, as the GPU path presents it.
                let rgba = match &self.last_frame {
                    Some(frame) => {
                        ove_gpu::cpu::compose_letterboxed_with_transfer(frame, self.last_transfer, w, h, [0, 0, 0, 255])
                    }
                    None => [0u8, 0, 0, 255].repeat(w as usize * h as usize),
                };
                published = self.stream.publish_if_changed(w, h, rgba).map(|seq| (seq, w, h));
            }
        }
        {
            let mut s = relock(&self.stats);
            if let Some(i) = info {
                s.presented_frames += 1;
                s.image_x = i.image.x;
                s.image_y = i.image.y;
                s.image_width = i.image.width;
                s.image_height = i.image.height;
            }
            if recovered {
                s.device_recoveries += 1;
            }
            if let Some((seq, _, _)) = published {
                s.stream_seq = seq as f64;
            }
            // Set with the picture's number, once the frame is presented: a check that sees this time also sees the
            // number of the picture that shows it.
            if (info.is_some() || published.is_some())
                && let Some(f) = &self.last_frame
            {
                s.frame_time = Some(f.pts as f64 / 1e6);
            }
            if info.is_some()
                && let Some(t) = relock(&self.seek_started).take()
            {
                s.last_seek_ms = Some(t.elapsed().as_secs_f64() * 1000.0);
            }
            s.last_present_ms = started.elapsed().as_secs_f64() * 1000.0;
        }
        // Notify after the stats are updated so listeners see consistent diagnostics.
        if let Some((seq, w, h)) = published {
            (self.hooks.on_stream_frame)(seq, w, h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_visibility() {
        let r = ViewerRect { x: 0.0, y: 0.0, width: 100.0, height: 50.0, scale_factor: 2.0, visible: true };
        assert!(r.is_shown());
        assert_eq!(r.physical().width, 200);
        assert!(!ViewerRect { visible: false, ..r }.is_shown());
        assert!(!ViewerRect { width: 0.0, ..r }.is_shown());
        assert!(!ViewerRect::hidden().is_shown());
        // A bogus scale factor never yields a zero or negative surface.
        assert_eq!(ViewerRect { scale_factor: f64::NAN, ..r }.physical().width, 100);
    }

    fn frame(pts_frame: u32) -> ViewerMsg {
        ViewerMsg::Frame(crate::media::test_pattern_frame(pts_frame, 100, 30.0), ove_gpu::Transfer::Sdr)
    }

    fn pts(m: &ViewerMsg) -> Option<i64> {
        match m {
            ViewerMsg::Frame(f, _) => Some(f.pts),
            _ => None,
        }
    }

    /// B9e: of the frames waiting for a slow viewer only the newest is presented; other messages keep their order.
    #[test]
    fn only_the_newest_waiting_frame_is_presented() {
        let rect = ViewerRect { x: 0.0, y: 0.0, width: 64.0, height: 36.0, scale_factor: 1.0, visible: true };
        let b = latest_frame_only(vec![frame(1), ViewerMsg::Rect(rect), frame(2), frame(3), ViewerMsg::LoseDevice]);
        assert_eq!(b.superseded, 2);
        assert_eq!(b.msgs.len(), 3);
        assert!(matches!(b.msgs[0], ViewerMsg::Rect(_)));
        assert_eq!(pts(&b.msgs[1]), pts(&frame(3)));
        assert!(matches!(b.msgs[2], ViewerMsg::LoseDevice));
        let b = latest_frame_only(vec![ViewerMsg::Rect(rect)]);
        assert_eq!((b.msgs.len(), b.superseded), (1, 0));
    }

    /// B9e: 300 frames sent faster than the viewer presents them (the playback memory flow on a software GPU grew the
    /// editor 1.6 GB in 55 s) leave nothing queued: the viewer presents far fewer frames than it was sent, ends on the
    /// last one, and counts the rest as superseded.
    #[test]
    fn a_slow_viewer_does_not_queue_playback_frames() {
        let _turn = relock(&GPU_TURN);
        let (tx, sink, stats, _frames, errors) = start();
        let rect = ViewerRect { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0, scale_factor: 1.0, visible: true };
        tx.send(ViewerMsg::Rect(rect)).unwrap();
        let sent = 300u32;
        for i in 0..sent {
            tx.send(ViewerMsg::Frame(crate::media::test_pattern_frame(i, 1080, 30.0), ove_gpu::Transfer::Sdr)).unwrap();
        }
        let last = f64::from(sent - 1) / 30.0;
        let started = std::time::Instant::now();
        let end = started + std::time::Duration::from_secs(60);
        loop {
            let s = relock(&stats).clone();
            if s.frame_time.is_some_and(|t| (t - last).abs() < 1e-3) {
                eprintln!(
                    "RESULT last frame shown after {:?}: presented {}, superseded {}",
                    started.elapsed(),
                    s.presented_frames,
                    s.superseded_frames
                );
                assert!(s.superseded_frames > 0 && s.superseded_frames < sent, "{s:?}");
                assert!(s.presented_frames < sent / 2, "{s:?}");
                // The time of the frame on screen comes with the number of the picture streamed for it.
                assert_eq!(sink.latest().map(|f| f.seq as f64), Some(s.stream_seq), "{s:?}");
                break;
            }
            if std::time::Instant::now() >= end {
                let errors: Vec<String> = errors.try_iter().map(|e| e.message).collect();
                panic!("frames still waiting: {s:?}; viewer errors: {errors:?}");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        tx.send(ViewerMsg::Quit).unwrap();
    }

    type Harness = (
        Sender<ViewerMsg>,
        Arc<stream::StreamSink>,
        Arc<Mutex<ViewerStats>>,
        Receiver<(u64, u32, u32)>,
        Receiver<crate::error::AppError>,
    );

    /// The viewer tests that render on the shared GPU device take turns: one of them destroys that device, and doing
    /// so under another viewer's render made that viewer drop its frame or wait 60 s for its readback (B9h,
    /// `a_slow_viewer_does_not_queue_playback_frames`). A second device of its own instead crashed the process on WARP
    /// in 10 of 300 runs.
    static GPU_TURN: Mutex<()> = Mutex::new(());

    /// A viewer on the shared device, as in the app.
    fn start() -> Harness {
        let (tx, rx) = std::sync::mpsc::channel();
        let sink = Arc::new(stream::StreamSink::default());
        let stats = Arc::new(Mutex::new(ViewerStats::default()));
        let (ftx, frx) = std::sync::mpsc::channel();
        let (etx, erx) = std::sync::mpsc::channel();
        let ftx = Mutex::new(ftx);
        let etx = Mutex::new(etx);
        let (gtx, grx) = std::sync::mpsc::channel();
        spawn(
            rx,
            sink.clone(),
            stats.clone(),
            Arc::new(Mutex::new(None)),
            ViewerHooks {
                on_stream_frame: Box::new(move |a, b, c| {
                    let _ = relock(&ftx).send((a, b, c));
                }),
                on_error: Box::new(move |e| {
                    let _ = relock(&etx).send(e);
                }),
                on_backend: Box::new(|_| {}),
            },
            gtx,
        )
        .unwrap();
        let _ = grx.recv();
        (tx, sink, stats, frx, erx)
    }

    #[test]
    fn stream_presenter_follows_rect_and_survives_panics() {
        // It destroys the shared device below.
        let _turn = relock(&GPU_TURN);
        let (tx, sink, stats, frames, errors) = start();
        let rect = ViewerRect { x: 10.0, y: 20.0, width: 320.0, height: 180.0, scale_factor: 2.0, visible: true };
        tx.send(ViewerMsg::Rect(rect)).unwrap();
        tx.send(ViewerMsg::Frame(crate::media::test_pattern_frame(5, 100, 30.0), ove_gpu::Transfer::Sdr)).unwrap();
        let wait = std::time::Duration::from_secs(20);
        let (_, w, h) = frames.recv_timeout(wait).unwrap();
        assert_eq!((w, h), (640, 360), "physical size of the viewer rect");
        let (_, w, h) = frames.recv_timeout(wait).unwrap();
        assert_eq!((w, h), (640, 360));
        let latest = sink.latest().unwrap();
        assert_eq!(latest.rgba.len(), 640 * 360 * 4);

        tx.send(ViewerMsg::Panic).unwrap();
        let err = errors.recv_timeout(wait).unwrap();
        assert_eq!(err.code, crate::error::ErrorCode::WorkerPanic);

        // Still serving after the panic; device loss recovers and keeps the frame. The picture after the recovery is
        // the same, so the page is not sent it again; the render shows in the presented count.
        let presented = relock(&stats).presented_frames;
        tx.send(ViewerMsg::LoseDevice).unwrap();
        let end = std::time::Instant::now() + wait;
        while relock(&stats).presented_frames == presented && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(relock(&stats).presented_frames > presented, "rendered again after the device loss");
        assert!(frames.try_recv().is_err(), "the same picture is not sent to the page again");
        let s = relock(&stats).clone();
        if s.gpu_adapter.is_some() {
            assert_eq!(s.device_recoveries, 1);
        }
        assert_eq!((s.image_width, s.image_height), (640, 360));

        // Hidden viewer: nothing is streamed.
        tx.send(ViewerMsg::Rect(ViewerRect { visible: false, ..rect })).unwrap();
        tx.send(ViewerMsg::Quit).unwrap();
        assert!(frames.recv_timeout(std::time::Duration::from_millis(500)).is_err());
    }
}
