//! Bridge commands. Every command returns `Result<T, AppError>`; none may panic across the bridge (see
//! [`crate::worker`]: synchronous commands are covered by the invoke handler, async ones guard their bodies).

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::AppState;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::media::{self, MediaInfo};
use crate::transport::{PlaybackState, TransportCommand};
use crate::viewer::{ViewerBackend, ViewerMsg, ViewerRect, ViewerStats};
use crate::worker::{self, relock};

/// Static facts about the running app.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub os: String,
    pub arch: String,
    pub gpu_adapter: Option<String>,
    pub decode_capabilities: String,
    /// Presentation path the viewer is using now (may change once; see ViewerBackendChanged).
    pub viewer_backend: ViewerBackend,
    pub log_dir: Option<String>,
    /// Where projects are kept.
    pub library_dir: Option<String>,
}

/// Everything the diagnostics overlay shows.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub decode_path: String,
    /// The file name, or the project name for a timeline, that the viewer plays (none when nothing is open).
    pub media_name: Option<String>,
    pub viewer: ViewerStats,
    pub dropped_frames: u32,
    /// Audio/video offset in milliseconds; None while there is no audio clock.
    pub av_offset_ms: Option<f64>,
    pub process_memory_bytes: Option<f64>,
    /// Committed private memory of this process (Windows: private bytes).
    pub process_private_bytes: Option<f64>,
    /// Bytes in live Rust allocations (debug builds count them, see `heap`); the rest of the process's memory is
    /// native code (FFmpeg, the GPU driver, WebView2's host side) or pages the allocator keeps.
    pub heap_bytes: Option<f64>,
    pub audio_available: bool,
    /// The audio output device playback uses (the system default; followed when it changes).
    pub audio_device: Option<String>,
    /// How many times playback moved to another output device.
    pub audio_device_changes: u32,
}

/// The system as people name it: "macOS 26.6.2" (os_info says "Mac OS"), "Windows 11 (26100)".
fn os_name(os: &os_info::Info) -> String {
    match os.os_type() {
        os_info::Type::Macos => format!("macOS {}", os.version()),
        t => format!("{t} {}", os.version()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn app_info(app: AppHandle) -> AppResult<AppInfo> {
    worker::blocking("app_info", move || {
        let state = app.state::<AppState>();
        // Reads the OS release files and resolves (maybe creates) the library folder: not on the main thread.
        let os = os_info::get();
        let viewer_backend = relock(&state.viewer_stats).backend.unwrap_or(ViewerBackend::Stream);
        Ok(AppInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            os: os_name(&os),
            arch: std::env::consts::ARCH.into(),
            gpu_adapter: relock(&state.gpu_summary).clone(),
            decode_capabilities: crate::DECODE_CAPABILITIES.into(),
            viewer_backend,
            log_dir: state.log_dir.as_ref().map(|d| d.display().to_string()),
            library_dir: ove_store::library::resolve_library(None).ok().map(|d| d.display().to_string()),
        })
    })
    .await
}

/// Paths the app was launched with (or that arrived before the UI was ready). Marks the UI ready:
/// later paths arrive as `OpenPathsRequested` events. The first call also starts the hardware encoder probe, off the
/// startup path, so that the export dialog offers only the presets this computer can write.
#[tauri::command]
#[specta::specta]
pub fn take_pending_open_paths(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    let mut pending = relock(&state.pending_paths);
    if !state.ui_ready.swap(true, Ordering::SeqCst) {
        tracing::info!("ui ready");
        ove_render::export::Inventory::probe_in_background();
    }
    Ok(std::mem::take(&mut *pending))
}

/// Opens a media file in the viewer. On failure nothing changes (the current file keeps playing).
#[tauri::command]
#[specta::specta]
pub async fn open_media(app: AppHandle, path: String) -> AppResult<MediaInfo> {
    worker::blocking("open_media", move || {
        let p = PathBuf::from(&path);
        crate::engine::precheck(&p)
            .inspect_err(|e| tracing::warn!(path, code = ?e.code, "open refused: {}", e.message))?;
        let info = app.state::<AppState>().engine.request(
            |reply| crate::engine::EngineMsg::Open(p, reply),
            Duration::from_secs(30),
            "opening the file",
        )?;
        tracing::info!(path, codec = info.video_codec, "media opened");
        Ok(info)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn open_media_dialog(app: AppHandle) -> AppResult<Option<MediaInfo>> {
    let mut exts: Vec<&str> = media::VIDEO_EXTENSIONS.to_vec();
    exts.extend_from_slice(media::AUDIO_EXTENSIONS);
    let a = app.clone();
    let picked = worker::blocking("open_media_dialog", move || {
        if let Some(paths) = crate::scripted_dialogs::open() {
            return Ok(paths.into_iter().next().map(tauri_plugin_dialog::FilePath::from));
        }
        Ok(a.dialog().file().add_filter("Media", &exts).blocking_pick_file())
    })
    .await?;
    let Some(file) = picked else { return Ok(None) };
    let path = file
        .into_path()
        .map_err(|e| AppError::new(ErrorCode::InvalidArgument, format!("Unsupported file location: {e}")))?;
    open_media(app, path.display().to_string()).await.map(Some)
}

#[tauri::command]
#[specta::specta]
pub fn close_media(state: State<'_, AppState>) -> AppResult<PlaybackState> {
    let _ = state.engine.send(crate::engine::EngineMsg::Close);
    let mut snap = relock(&state.engine.shared.state).clone();
    snap.has_media = false;
    snap.playing = false;
    Ok(snap)
}

#[tauri::command]
#[specta::specta]
pub fn set_viewer_rect(app: AppHandle, state: State<'_, AppState>, rect: ViewerRect) -> AppResult<()> {
    let valid = [rect.x, rect.y, rect.width, rect.height, rect.scale_factor].iter().all(|v| v.is_finite());
    if !valid || rect.width < 0.0 || rect.height < 0.0 || rect.scale_factor <= 0.0 {
        return Err(AppError::new(ErrorCode::InvalidArgument, "The viewer rectangle is invalid."));
    }
    let layer = state.layer.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(layer) = relock(&layer).as_ref() {
            layer.apply_rect(&rect);
        }
    });
    let shown = rect.is_shown();
    state.send_viewer(ViewerMsg::Rect(rect));
    crate::engine::set_viewer_shown(&state.engine, shown);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn transport(state: State<'_, AppState>, command: TransportCommand) -> AppResult<PlaybackState> {
    if let TransportCommand::SetRate { rate } = command {
        ove_playback::supported_rate(rate)
            .map_err(|e| crate::error::AppError::new(crate::error::ErrorCode::InvalidArgument, e))?;
    }
    if matches!(
        command,
        TransportCommand::SeekFrame { .. }
            | TransportCommand::Step { .. }
            | TransportCommand::GoToStart
            | TransportCommand::GoToEnd
    ) {
        *relock(&state.seek_started) = Some(Instant::now());
    }
    state.engine.send(crate::engine::EngineMsg::Transport(command))?;
    // The engine applies the command on its next turn and emits `playbackChanged`; this is the state before it.
    Ok(relock(&state.engine.shared.state).clone())
}

#[tauri::command]
#[specta::specta]
pub fn set_volume(state: State<'_, AppState>, volume: f64, muted: bool) -> AppResult<PlaybackState> {
    let volume = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 1.0 };
    let _ = state.engine.send(crate::engine::EngineMsg::Volume(volume, muted));
    let mut snap = relock(&state.engine.shared.state).clone();
    snap.volume = volume;
    snap.muted = muted;
    Ok(snap)
}

#[tauri::command]
#[specta::specta]
pub fn playback_state(state: State<'_, AppState>) -> AppResult<PlaybackState> {
    Ok(relock(&state.engine.shared.state).clone())
}

#[tauri::command]
#[specta::specta]
pub fn diagnostics(state: State<'_, AppState>) -> AppResult<Diagnostics> {
    let viewer = relock(&state.viewer_stats).clone();
    let media_name = relock(&state.engine.shared.media).as_ref().map(|m| m.name.clone());
    let has_media = media_name.is_some();
    let audio_available = relock(&state.engine.shared.state).audio_available;
    let d = relock(&state.engine.shared.diag).clone();
    Ok(Diagnostics {
        decode_path: if has_media { d.decode_path } else { "none".into() },
        media_name,
        viewer,
        dropped_frames: d.dropped_frames.min(u32::MAX as u64) as u32,
        av_offset_ms: d.av_offset_ms,
        process_memory_bytes: memory_stats::memory_stats().map(|m| m.physical_mem as f64),
        process_private_bytes: memory_stats::memory_stats().map(|m| m.virtual_mem as f64),
        heap_bytes: crate::heap::live_bytes().map(|b| b as f64),
        audio_available,
        audio_device: d.audio_device,
        audio_device_changes: d.audio_device_changes,
    })
}

/// Diagnostics hook: this process's committed memory by kind of region ([`crate::memory_map::breakdown`]), as JSON;
/// with `collect`, after mimalloc returned its free pages ([`crate::heap::collect`]).
#[tauri::command]
#[specta::specta]
pub fn debug_memory_regions(collect: bool) -> AppResult<String> {
    if collect {
        crate::heap::collect();
    }
    Ok(crate::memory_map::breakdown().to_string())
}

/// Diagnostics hook: destroys the GPU device; the viewer must recover on its own.
#[tauri::command]
#[specta::specta]
pub fn simulate_device_loss(state: State<'_, AppState>) -> AppResult<()> {
    state.send_viewer(ViewerMsg::LoseDevice);
    Ok(())
}

/// Diagnostics hook: panics inside a background worker and returns the contained error.
#[tauri::command]
#[specta::specta]
#[allow(clippy::panic, reason = "deliberate: exercises panic containment in background workers")]
pub fn debug_panic_worker() -> AppResult<()> {
    let handle =
        crate::worker::spawn_contained("a test worker", || -> () { panic!("forced worker panic (diagnostics)") })
            .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
    match handle.join() {
        Ok(result) => result,
        Err(_) => Err(AppError::new(ErrorCode::WorkerPanic, "A background task failed.")),
    }
}

/// Diagnostics hook: panics inside the viewer thread; the error arrives as `AppErrorRaised`.
#[tauri::command]
#[specta::specta]
pub fn debug_panic_viewer(state: State<'_, AppState>) -> AppResult<()> {
    state.send_viewer(ViewerMsg::Panic);
    Ok(())
}

#[cfg(test)]
mod os_name_tests {
    #[test]
    fn macos_is_named_as_apple_writes_it() {
        assert!(super::os_name(&os_info::Info::with_type(os_info::Type::Macos)).starts_with("macOS "));
        assert!(super::os_name(&os_info::Info::with_type(os_info::Type::Windows)).starts_with("Windows "));
    }
}
