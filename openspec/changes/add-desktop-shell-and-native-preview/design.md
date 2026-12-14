# Design: add-desktop-shell-and-native-preview

## Context

See proposal.md (Why). The repository has no code yet. Decisions that frame this change are in
docs/03-architecture-plan.md §2–3.3. Requirements are in specs/desktop-shell and specs/media-playback.

## Goals / Non-Goals

**Goals:**
- Decide R1 by measurement: which viewer layering works on macOS and Windows 11 at the required performance.
- Leave behind production-grade foundations: workspace layout, bridge, logging, CI, FFmpeg build, decode/playback core.

**Non-Goals:**
- Compositing more than one layer, project documents, timeline UI, export (later changes).
- Visual design of the real UI (change 7); the UI here is a structural placeholder.

## Decisions

### D1. Workspace layout
```
crates/ove-core        (empty in this change; document model arrives in change 2)
crates/ove-media       probe, demux, decode (hw + sw), frame pool, audio decode/resample
crates/ove-playback    clock, scheduler, A/V sync, transport state machine, diagnostics
crates/ove-gpu         wgpu device/surface management, frame upload, viewer renderer, device-loss recovery
crates/ove-bench       headless benchmark binary (no UI)
apps/desktop           Tauri app (Rust) + ui/ (React 19, TypeScript, Vite)
tools/ffmpeg           reproducible LGPL FFmpeg builds for macOS arm64 and Windows x64
```
Rationale: media/playback/gpu stay UI-free so the benchmark and later CLI reuse them. Alternative: one crate — rejected,
it couples the headless tools to Tauri.

### D2. Viewer layering — candidates measured in this order
1. **Under + transparent web view (preferred).** macOS: an NSView with a CAMetalLayer inserted below the WKWebView in
   the window's content view; web view background transparent. Windows: wgpu surface for the Tauri host window (or a
   DirectComposition visual) with WebView2 `DefaultBackgroundColor` transparent; the viewer rectangle in the DOM is
   transparent, everything else opaque. Web popups draw over video naturally.
2. **Above (child surface) + popup layer.** Native child view/HWND above the web view, sized to the viewer rectangle.
   Web popups that intersect the viewer render in a second small transparent web view placed above it.
3. **Frame streaming fallback.** Rust renders into a shared-memory buffer; the UI paints it on a canvas
   (custom-protocol or shared buffer). Simplest layering, highest latency and CPU cost.
Pass criteria per candidate: all desktop-shell placement scenarios pass, and media-playback performance targets are met
with the UI idle and with the UI animating a panel. Choose the first candidate that passes on both OSes; macOS and
Windows may use different candidates behind one viewer interface. Alternatives rejected outright: drawing video inside
the web view with WebCodecs/<video> (no ProRes/DNxHR/MXF support in system web views; different codecs per OS).

### D3. Viewer rectangle sync
The UI measures the viewer element (ResizeObserver + window resize/scale events) and sends rect + scale factor over the
bridge; the native side applies it on the next frame. During live window resize on macOS, layer resizing is done inside
the same CATransaction as the web view's layout to avoid tearing; on Windows the swap chain is resized with
`ResizeBuffers` on the render thread. Alternative: native side computes layout itself — rejected, duplicates CSS layout.

### D4. Decode pipeline
FFmpeg 9.x via ffmpeg-the-third, LGPL configuration (`--disable-gpl --disable-nonfree`, shared libs), only the demuxers,
decoders, parsers and hwaccels we need, to keep size down. Hardware: VideoToolbox on macOS; D3D11VA on Windows
(Media Foundation is not needed for decode; D3D11VA covers NVIDIA/AMD/Intel). Decoded hardware frames are imported into
wgpu without a CPU copy where the platform allows (IOSurface → Metal texture; D3D11 texture shared to D3D12); otherwise
one upload copy. A decode thread per open file feeds a bounded frame queue (default 8 frames 4K, configurable);
seeks flush the queue, seek to the previous keyframe and decode forward to the target PTS, discarding output.
Alternatives: platform-native decoders only (AVFoundation/MF) — rejected, no MXF/DNxHR on Windows and two code paths;
GStreamer — rejected, heavier distribution on Windows.

### D5. Clock and sync
Audio clock is master while audio plays (cpal output callback position, corrected for device latency); system
monotonic clock otherwise. Video frames are presented when their PTS ≤ clock, dropped when late by more than one frame
interval. Shuttle speeds other than 1× play video only, audio muted (pitch-correct scrubbing is out of scope here).

### D6. Bridge
Tauri commands/events with types exported to TypeScript from Rust definitions (tauri-specta). Generated bindings are
committed and CI fails if regeneration produces a diff. All commands return `Result<T, AppError{code, message}>`.

### D7. Logging and crash containment
`tracing` with a rotating file appender in the platform log dir; panics in worker threads are caught at thread
boundaries and turned into `AppError`. Crash reporting service integration waits for change 16.

### D8. FFmpeg build and licence enforcement
`tools/ffmpeg` builds pinned FFmpeg sources in CI per target, records configure flags and checksums, and fails if
`--enable-gpl` or any GPL/nonfree component appears. cargo-deny enforces the allowed licence list for Rust crates; a
license-checker step enforces it for JS.

## Risks / Trade-offs

- [WebView2 transparency over a sibling GPU surface may not composite correctly, or flicker on resize] → candidates 2
  and 3 are planned and measured; detected by the placement scenarios and a resize-stress UI test with screenshots.
- [Zero-copy hardware frame import not available for some formats/drivers] → one-copy upload path; detected by the
  diagnostics overlay (reports copy count) and the performance targets.
- [HEVC 4:2:2 10-bit not hardware-decodable on many Windows GPUs] → software path; detect with the media matrix; if
  4K 4:2:2 software decode misses targets, document it and rely on proxies (change 5).
- [FFmpeg libraries push installer over budget] → minimal configure; measure installer size in CI from the first
  build.
- [System web view differences (WebKit vs Chromium) break UI layout] → UI tests run on both OSes from this change on.
- [Display sleep / GPU reset on Windows] → device-loss recovery path tested by forcing device removal (D3D12 debug
  layer `RemoveDevice`).

## Migration Plan

None (first change).

## Open Questions

- Exact reference machines for performance numbers. Local development machine is a MacBook Air M4 16 GB, which is
  faster than the minimum we want to support; the gate is measured on it with the M1 8 GB targets tightened by 30%
  unless an M1-class Mac is provided. The Windows reference laptop (and a second GPU vendor) must be provided by the
  owner before the gate is evaluated. This does not change the specs or tasks.
- Local disk has ~14 GB free; the Rust toolchain, FFmpeg builds and target directories need ~15–20 GB. Free space or
  an external build volume is needed before task group 1.

## Results (Linux dev container, partial)

Measured 2026-11-11 on the cloud development container: Linux x86-64, 4 vCPU Intel Xeon @ 2.10 GHz, 15 GB RAM, **no
GPU, no audio device**. This is neither reference machine; the numbers below show the headless pipeline works and give
a software-only baseline. They do not decide the R1 gate (tasks 6.1–6.3).

### Toolchain (task 1.1)
`tools/check-toolchain.sh` passes: rustc/cargo 1.97.0 (`rust-toolchain.toml`), Node 22.23.4 (`.node-version`),
pnpm 10.28.0 (`.pnpm-version`).

### FFmpeg build (task 1.4, Linux only)
`tools/ffmpeg/build.sh`: FFmpeg 9.0.2 (sha256 pinned), LGPL 2.1+, shared, `--disable-everything` plus the demuxers,
decoders and parsers for the formats in specs/media-playback; dav1d for AV1. Licence gate verified both ways: passes on
our configuration, fails on the distribution FFmpeg (`--enable-gpl --enable-libx264 …`) and on a nonfree sample.
Shipped libraries total **10.3 MB** (avcodec 6.8, swscale 2.1, avutil 1.0, avformat 0.7, swresample 0.1; dav1d not
counted). Build time 1 min 47 s. The same test suite passes against this build and against the system FFmpeg 6.1.
Not done: macOS arm64 (VideoToolbox) and Windows x64 (D3D11VA, MSVC) builds and the CI artefact upload.

### Media matrix (task 2.1, synthetic stand-ins only)
`tests/media/media.py` generates 20 files with sha256 in `tests/media/MANIFEST.json` (regeneration is byte-identical
with the same ffmpeg build): H.264 long-GOP (+AAC), H.264 60p, H.264 3840×2160 60p, HEVC Main10 4:2:0, HEVC 4:2:2
10-bit, HEVC Main10 HDR (BT.2020/PQ) VFR (+AAC), ProRes 422 Proxy/LT/HQ (+PCM 24) and 4444 with alpha, DNxHR HQ in
MXF (+PCM), AV1 (MKV), VP9 + Opus (WebM), H.264 VFR (+AAC), AAC/PCM/ALAC/Opus audio-only, two truncated files. The
`fetch` hook downloads and checksums owner-provided camera originals listed under `real` (none yet). Task 2.1 stays open
until real footage (Apple ProRes, iPhone HDR, camera MXF, 1-hour long-GOP file) is in the manifest.

Synthetic part on Windows (2026-12-04, batch B9c). `media.py generate` with the fixture FFmpeg (9.1, gyan.dev full
build) made all 22 matrix files; their checksums differ from MANIFEST.json, which was made with Ubuntu's FFmpeg 6.1.1
(encoders are not bit-reproducible across builds), so each was accepted after the integrity check and recorded in
`files/.generated.json`, as the script intends. New performance tier, `media.py perf [--record]`, into
`tests/media/files-perf` (outside `files/`, which tests list), with sha256, duration and size under "performance" in
MANIFEST.json (made with FFmpeg 9.1 on this machine):

| File | Video | Size |
| --- | --- | --- |
| perf_h264_4k60_60s.mp4 | H.264 High 3840×2160 60 fps, 60 s, AAC | 447 MB |
| perf_hevc10_4k60_60s.mp4 | HEVC Main 10 3840×2160 60 fps, 60 s, AAC | 304 MB |
| perf_prores_hq_4k30_60s.mov | ProRes 422 HQ 3840×2160 30 fps, 60 s, PCM 24-bit | 2,046 MB |
| perf_dnxhr_hq_1080p60_60s.mxf | DNxHR HQ 1920×1080 60 fps in MXF, 60 s, PCM | 3,314 MB |
| perf_h264_1h_longgop.mp4 | H.264 Main 1920×1080 30 fps, 1 hour, GOP 250, 3 B-frames, AAC | 4,912 MB |

These are the formats and lengths of the playback performance requirement (60 s at 4K60 H.264 and HEVC 10-bit, 4K30
ProRes 422 HQ, 1080p60 DNxHR HQ) and of the seek-latency scenario (a 1-hour long-GOP H.264 file), for 6.1a. Making
all five took 5 min 16 s; a second run kept all five by checksum (8 s), and `media.py verify` checked them. Still
missing for 2.1: real camera footage (Apple ProRes, an iPhone HDR VFR recording, camera MXF), which only the owner can
provide; the `real` list stays empty, so 2.1 stays open.

### Probe, decode, seek, audio (tasks 2.2, 2.3, 2.5)
- Probe matches `ffprobe` (container, duration ±1 ms, codec, profile, size, pixel format, avg/base frame rate, frame
  count, audio codec/rate/channels/layout/sample format) for all 19 openable files; VFR flagged for exactly the two VFR
  files. Probe time: 0.2–19.5 ms (largest: 20 MB MXF).
- Linear decode: per-frame md5 equals `ffmpeg -f framemd5` for all 14 video files.
- **200 random seek targets per file** (half on a frame's pts, half inside its interval): all frame-exact, including
  the frame after the target. Worst seek-to-frame (release, FFmpeg 9.0.2): ProRes 5–8 ms, DNxHR 720p 94 ms, H.264
  180p 33–53 ms, H.264 4K60 246 ms, HEVC HDR 720p 163 ms.
- Audio decode + resample (48 and 44.1 kHz, S16 and F32): **0 LSB** difference from the same-version ffmpeg CLI for all
  8 audio-bearing files; sample-accurate seek (first chunk within one sample of the target).
- Mid-stream hardware failure (fault-injected fake hardware decoder failing at frame 37): playback continues in software
  with every frame present exactly once and md5-identical (H.264, HEVC 10-bit, VFR); failure during seek also falls
  back. Deleted file → `media.offline` within 32 packet reads; truncated file ends cleanly; missing moov → `media.corrupt`.

### Playback engine (task 3.1)
36 unit/scenario tests on simulated time: every transport transition (play/pause/toggle, J/K/L −2×…2×, step ±1 incl.
"10 steps = 10 frames", start/end, seek while playing, loop, play-at-end restart, reverse to start), late-frame dropping,
VFR presentation at each frame's own timestamp, audio-master clock with 25 ms device latency (A/V offset ≤ 2 frames),
audio underrun holds video, no-device system clock, error stops playback with a message.

### Benchmark (task 3.3, Linux only)
`ove-bench` (release, FFmpeg 9.0.2 LGPL build, software decode, 8-frame queue, 1 kHz scheduler tick, 100 seeks).
Every report validates against `crates/ove-bench/schema.json`.

| file | codec / pix_fmt | size | fps | played s | presented | dropped | A/V offset mean/p95/max (µs) | seek p50/p95/max (ms) | exact | peak RSS MB |
|---|---|---|---|---|---|---|---|---|---|---|
| av1.mkv | av1 yuv420p | 320×180 | 30 | 3.00 | 90 | 0 | 273 / 571 / 627 | 10.2 / 25.1 / 31.4 | yes | 12 |
| dnxhr_hq.mxf | dnxhd yuv422p | 1280×720 | 25 | 2.00 | 50 | 0 | 330 / 582 / 597 | 18.7 / 40.8 / 49.3 | yes | 65 |
| h264_4k60.mp4 | h264 yuv420p | 3840×2160 | 60 | 1.00 | 60 | 0 | 289 / 549 / 592 | 98.4 / 154.2 / 243.8 | yes | 276 |
| h264_60fps.mov | h264 yuv420p | 320×180 | 60 | 2.00 | 120 | 0 | 292 / 565 / 1272 | 7.1 / 13.5 / 19.3 | yes | 13 |
| h264_longgop.mp4 | h264 yuv420p | 320×180 | 30 | 4.00 | 120 | 0 | 446 / 638 / 9804 | 5.6 / 10.3 / 23.3 | yes | 18 |
| hevc_hdr_vfr.mov | hevc yuv420p10le | 1280×720 | 29.3 VFR | 1.99 | 59 | 0 | 277 / 540 / 579 | 51.0 / 87.7 / 136.2 | yes | 76 |
| hevc_main10_420.mp4 | hevc yuv420p10le | 320×180 | 30 | 3.00 | 90 | 0 | 303 / 609 / 648 | 13.3 / 20.8 / 22.5 | yes | 12 |
| hevc_main422_10.mov | hevc yuv422p10le | 320×180 | 30 | 3.00 | 90 | 0 | 317 / 599 / 685 | 15.7 / 25.5 / 37.4 | yes | 13 |
| prores_4444.mov | prores yuva444p12le | 320×180 | 30 | 3.00 | 90 | 0 | 291 / 556 / 619 | 3.2 / 5.1 / 6.5 | yes | 13 |
| prores_hq.mov | prores yuv422p10le | 320×180 | 30 | 3.00 | 90 | 0 | 310 / 569 / 625 | 1.7 / 2.8 / 5.9 | yes | 17 |
| prores_lt.mov | prores yuv422p10le | 320×180 | 30 | 3.00 | 90 | 0 | 308 / 578 / 676 | 1.3 / 2.9 / 4.1 | yes | 10 |
| prores_proxy.mov | prores yuv422p10le | 320×180 | 30 | 3.00 | 90 | 0 | 325 / 587 / 660 | 0.7 / 1.5 / 3.9 | yes | 10 |
| vfr_phone.mp4 | h264 yuv420p | 320×180 | 29.9 VFR | 3.98 | 119 | 0 | 315 / 581 / 690 | 9.2 / 16.3 / 21.2 | yes | 20 |
| vp9_opus.webm | vp9 yuv420p | 320×180 | 30 | 3.00 | 90 | 0 | 296 / 583 / 1083 | 11.8 / 25.6 / 28.7 | yes | 14 |
| h264 4K30, 10 s, GOP 60 (not in matrix) | h264 yuv420p | 3840×2160 | 30 | 10.00 | 300 | 0 | 310 / 562 / 654 | 230.6 / 490.3 / 671.3 | yes | 390 |
| ProRes 422 HQ 4K30, 5 s (not in matrix) | prores yuv422p10le | 3840×2160 | 30 | 5.00 | 150 | 0 | 370 / 966 / 3653 | 136.1 / 169.1 / 198.7 | yes | 466 |

Observations:
- 4K30 H.264, 4K60 H.264 (1 s) and 4K30 ProRes 422 HQ play at 1× with **0 dropped frames in software** on 4 vCPU.
  This needed the YUV repack path (`ove-media` convert.rs): the first version converted 4:2:2/4:4:4 to RGBA with
  swscale and dropped 89 of 91 frames at 4K; repacking planar YUV straight to NV12/P010 (4:2:2/4:4:4 chroma subsampled
  for preview only) removed the bottleneck.
- Seek p95 for long-GOP 4K H.264 in software (490 ms, 2 s GOP) is above the 300 ms target; ProRes 4K (169 ms) is above
  150 ms. Both targets are defined for the reference machines with hardware decode; re-measure there (6.1).
- Peak memory at 4K is 390–466 MB with the 8-frame queue (8 × 24 MB P010 frames + decoder pools). This exceeds the
  250 MB idle budget only during playback; the queue depth is configurable and should be re-tuned with zero-copy
  hardware frames on the reference machines.

### Not verified here (and why)
- 1.4: macOS/Windows FFmpeg builds, CI artefacts — need the macOS/Windows runners.
- 2.1: real camera footage — owner provides it (docs/03 §6).
- 2.4: hardware decode on VideoToolbox / D3D11VA and the checksum suite on the hardware path — this container has no
  GPU; only the fallback logic (fault injection) and "no hardware available → software" are tested.
- 3.2: output-device switching (manual, both OSes); the no-device path is verified for real here (ALSA reports no
  device → `AudioUnavailable`, player on the system clock) and the rebuild decision is unit-tested.
- 3.3: running `ove-bench` on the CI OSes; done on Linux for every matrix file.

### Integration: decode + playback in the desktop app (Linux dev container)

The shell's interim test-pattern transport was replaced by `apps/desktop/src-tauri/src/engine.rs`: a playback thread
that opens files with `ove_media::open_video` (hardware first, software fallback) behind a `DecodeWorker`, drives them
with `ove_playback::Player` (audio-master clock when an output device exists, system clock otherwise), feeds the audio
ring from `AudioDecoder`, and sends decoded NV12/P010/RGBA frames to the GPU viewer. The bridge contract
(`TransportCommand`, `PlaybackState`, `MediaInfo`) is unchanged except that `open_media` is now async.

Verified in the real app under Xvfb (software GPU, no audio device) with a 1280×720 25 fps H.264 + AAC file whose
frames carry a burned-in frame counter:
- The file opens through the decoder (`h264 (High)`), its first frame shows, and playback advances; with no audio
  device the log says so and video runs on the system clock.
- **Frame step:** Home, then 10 rapid step-forward key presses → the viewer shows frame 10 (burned-in counter) and
  the UI timecode reads `00:00:00:10`.
- Two bugs found and fixed by this run: (1) the transport command returned the state from *before* the engine
  applied it and the UI could apply that reply over a newer `playbackChanged` event (timecode one frame behind the
  picture) — events are now authoritative and replies only carry errors; (2) a step pressed while the previous step's
  frame was still decoding was merged into it — the engine now queues steps and issues each one when the player has
  settled (`Player::is_settled`). Plus a frame-index rounding fix (2.88 s × 25 fps is frame 72, not 71), unit-tested
  at 24/25/30/60 and 29.97 fps.

Still needed on macOS/Windows (tasks 5.x, 6.x): native layering in place of the Linux frame-stream fallback,
hardware decode, audio device switching, and the performance gate.

### UI reference check

The Home and Editor placeholders were compared side by side with the reference screenshots (01-home, 20-editor-default,
29b timeline hidden, 27a context menu). Layout matches: left navigation with search and bottom items; centred prompt
card with chips and a templates/projects tray; editor icon rail with seven panels, collapsible side panel, viewer,
transport bar, four-track timeline (Text, Captions, Overlay, Main), assistant panel with composer, and the
hidden-timeline mode with a scrub bar and timecodes. All copy, icons and branding are our own. Differences are later
scope: the properties panel and per-item context menus, timeline zoom and snapshot controls (change 7).

## Results (Windows 11, owner's machine)

Measured 2026-11-26: Windows 11 Enterprise 26H1 (10.0.22635), AMD Ryzen 9 5950X (16 cores), 128 GB RAM, NVIDIA
GeForce RTX 4070, NVMe SSD. Rust 1.97.0 (MSVC 14.44), FFmpeg 9.0.2 built by `tools/ffmpeg/build.sh` (MSVC toolchain,
MSYS2 shell). Whether this machine is the Windows reference machine for the R1 gate is the owner's decision (6.3).

### FFmpeg build (task 1.4, Windows x64 MSVC)
LGPL 2.1+ (licence gate passes), shared, D3D11VA hardware decoders for H.264, HEVC, VP9 and AV1, Media Foundation
encoders `h264_mf`/`hevc_mf`. Shipped libraries **11.0 MB** (avcodec 5.8, dav1d 1.8, swscale 1.2, avutil 1.1,
avformat 1.0, swresample 0.2). dav1d 1.5.5 from vcpkg. Not done: the CI artefact upload (CI does not run yet).

### Workspace
`cargo clippy --workspace --all-targets --all-features -D warnings` clean; `cargo test --workspace --all-features`
all pass (with the tests' `python3` and the full fixture `ffmpeg` CLI on PATH, as CI provides them); `cargo deny
check` passes after updating `url` and `cookie` (two advisories published since the last run). UI: typecheck, lint,
137 tests and the licence check pass.

### Hardware decode (task 2.4, D3D11VA)
New test `crates/ove-media/tests/hardware.rs`: on the hardware path, every frame's pts and pixels equal software
decode, 20 random seeks per file are frame-exact, and a hardware failure injected at one third of the file continues
in software with every frame present once and identical. Passes for the 8 files the RTX 4070 decodes in hardware:
H.264 (long GOP, 60p, 3840×2160 60p, VFR), HEVC Main10 4:2:0, HEVC Main10 HDR VFR, VP9 and AV1. AV1 needed FFmpeg's
native `av1` decoder (libdav1d has no hardware path): the build now includes it and the hardware path opens it, while
software decode keeps libdav1d. Decoded in software on this machine: ProRes, DNxHR (no hardware decoder exists) and
HEVC 4:2:2 10-bit (the device opens but declines the stream on the first frame).

### Decoder threads
FFmpeg's default thread count (0) starts one frame thread per logical CPU, 32 on this machine. Each thread holds frames
of its own, and every seek has to refill the pipeline. Sweep with `ove-bench` on the 4K H.264 file (peak memory, seek
p50): software 0 threads 550 MB / 77 ms, 8 threads 357 MB / 57 ms; hardware 0 threads 614 MB / 132 ms, 2 threads
383 MB / 91 ms. The decoder now uses up to 8 threads in software (fewer CPUs keep their own count) and 2 on the
hardware path, where the second thread overlaps the copy back to memory (14.9 → 11.1 ms per 4K frame against one).

### Benchmark (task 3.3, Windows)
`ove-bench` (release, 8-frame queue, 100 seeks), with the decoder thread counts above:

| file | decode path | size | fps | played s | presented | dropped | A/V offset mean/p95/max (µs) | seek p50/p95/max (ms) | exact | peak RSS MB |
|---|---|---|---|---|---|---|---|---|---|---|
| av1.mkv | D3D11VA | 320×180 | 30.0 | 3.00 | 90 | 0 | 366 / 898 / 929 | 4.8 / 8.8 / 11.0 | yes | 76 |
| dnxhr_hq.mxf | software | 1280×720 | 25.0 | 2.00 | 50 | 0 | 425 / 973 / 1042 | 7.5 / 13.3 / 14.4 | yes | 80 |
| h264_4k60.mp4 | D3D11VA | 3840×2160 | 60.0 | 1.00 | 60 | 0 | 445 / 903 / 1006 | 87.1 / 135.5 / 142.8 | yes | 340 |
| h264_60fps.mov | D3D11VA | 320×180 | 60.0 | 2.00 | 120 | 0 | 432 / 954 / 996 | 15.8 / 38.4 / 45.1 | yes | 104 |
| h264_longgop.mp4 | D3D11VA | 320×180 | 30.0 | 4.00 | 120 | 0 | 344 / 891 / 1007 | 9.6 / 22.4 / 27.9 | yes | 108 |
| hevc_hdr_vfr.mov | D3D11VA | 1280×720 | 29.3 VFR | 1.99 | 59 | 0 | 444 / 943 / 1195 | 13.9 / 27.1 / 29.9 | yes | 130 |
| hevc_hlg_patches.mov | D3D11VA | 1280×720 | 30.0 | 1.00 | 30 | 0 | 321 / 901 / 996 | 9.3 / 13.1 / 13.9 | yes | 126 |
| hevc_main10_420.mp4 | D3D11VA | 320×180 | 30.0 | 3.00 | 90 | 0 | 378 / 951 / 1035 | 8.0 / 12.8 / 14.3 | yes | 65 |
| hevc_main422_10.mov | software | 320×180 | 30.0 | 3.00 | 90 | 0 | 343 / 869 / 972 | 10.6 / 16.9 / 18.4 | yes | 42 |
| hevc_pq_patches.mov | D3D11VA | 1280×720 | 30.0 | 1.00 | 30 | 0 | 371 / 925 / 929 | 10.4 / 14.3 / 15.1 | yes | 130 |
| prores_4444.mov | software | 320×180 | 30.0 | 3.00 | 90 | 0 | 344 / 876 / 956 | 2.5 / 2.7 / 2.7 | yes | 17 |
| prores_hq.mov | software | 320×180 | 30.0 | 3.00 | 90 | 0 | 399 / 932 / 982 | 1.0 / 1.1 / 1.2 | yes | 28 |
| prores_lt.mov | software | 320×180 | 30.0 | 3.00 | 90 | 0 | 355 / 933 / 1021 | 1.1 / 1.1 / 1.2 | yes | 15 |
| prores_proxy.mov | software | 320×180 | 30.0 | 3.00 | 90 | 0 | 405 / 892 / 1105 | 0.5 / 0.6 / 0.6 | yes | 14 |
| truncated_faststart.mp4 | software | 320×180 | 30.0 | 1.83 | 55 | 0 | 384 / 884 / 1030 | 3.7 / 4.3 / 4.4 | yes | 68 |
| vfr_phone.mp4 | D3D11VA | 320×180 | 29.9 VFR | 3.98 | 119 | 0 | 336 / 868 / 953 | 11.5 / 22.6 / 33.5 | yes | 111 |
| vp9_opus.webm | D3D11VA | 320×180 | 30.0 | 3.00 | 90 | 0 | 397 / 903 / 945 | 5.7 / 12.1 / 13.4 | yes | 101 |

Observations:
- 4K H.264 on the hardware path: seek p50 126 → 87 ms and peak memory 535 → 340 MB against the first sweep (default
  thread count). Software decode on this 16-core CPU is still a little faster to seek (p50 57 ms); both are inside the
  300 ms target, and the hardware path leaves the CPU free.
- In the very first sweep after boot, the two HEVC Main10 HDR files dropped frames on the hardware path
  (`hevc_hdr_vfr.mov` 21 of 44, `hevc_hlg_patches.mov` 10 of 26). No run since has dropped a frame, including direct
  repeats; it did not come back without a reboot, so it could not be traced. Likely the driver's first HEVC Main10
  session; check first play after a reboot on the R1 run (6.1).
- The D3D11 device costs about 70–100 MB of resident memory per decoder even for small files.
- `audio_*` files and `truncated_nomoov.mp4` are refused by `ove-bench` as expected (no video stream / damaged file).

### App, installer, start-up and memory (tasks 4.3, 4.5, 6.2; Windows)
- App e2e suite (`pnpm e2e:app`, debug build, tauri-driver + msedgedriver 159): **19/19 flows pass, three runs in a
  row**, including first run, import by button and window drop, timeline edits, captions, effects, export, assistant
  (mock API), close/reopen, kill/relaunch, the new forced-panic flow (worker and viewer panic: error shown, app usable,
  backtrace in the log) and the clean-log check.
- The timeline flow failed in 3 of 4 full runs after the decoder change. Cause: the timeline's vertical scrollbar
  comes and goes (the ruler and five tracks are 241 px in a 236 px panel), Fit zoom rescales with the width, and the
  clips moved by 4–6 px between the test measuring the trim handle and pressing it; the press then landed on the lane
  (a seek that deselects) or on the clip body (a move the test accepted as a trim). Fixed in the app with
  `scrollbar-gutter: stable` on the timeline scroller; the test now also checks that a trim leaves the start in place.
- Single instance (4.3), checked by hand: a second launch with a media file leaves one process, logs
  "second launch forwarded to the running instance", routes the path and creates a project from it.
- Installers (`tools/package.sh`, release): NSIS **25.5 MB**, MSI **35.2 MB** (budget 60 MB). Two bugs in the script
  showed up only on native Windows and are fixed: it assigned the FFmpeg folder to `LIB`, the MSVC linker's library
  path, so every link failed (`cannot open input file 'kernel32.lib'`); and it handed Tauri MSYS paths (`/h/…`) for
  the DLLs. Release builds so far were cross-built from Linux, which has neither problem.
- Cold start (4.5), release binary, process start to the app's `ui ready` log line, 6 runs: **409–509 ms**, one run
  846 ms (budget 1.5 s). Warm file cache; a first start after reboot is not measured.
- Idle memory 15 s after launch (6.2), release binary, `ove-desktop` working set (private): **55 MB (53 MB)** on Home,
  **329 MB (539 MB)** with a 720p HEVC file open, **492 MB (690 MB)** with a 3840×2160 H.264 file open; the six WebView2
  processes add 340–370 MB. Before this round: 257, 362 and 660 MB. Two changes: the viewer opens the GPU device with
  the first frame instead of at start (`GpuContext::probe` reads the adapter for the startup log; the device alone
  holds about 100 MB working set and 250 MB private on this driver), and the decoder thread counts above. With a file
  open the 250 MB note is still exceeded: the GPU device, the decoder and the 8-frame queue (about 12 MB per 4K frame).
  The first frame waits for the device to open (about 300 ms on this machine).
- Again on `dev` (waves 0–3 and the phase2 port), 2026-11-28. These measurements use the release build from
  `tools/package.sh` and a throwaway library holding one project with one clip:
  - Installers: NSIS **32.0 MB**, MSI **44.9 MB**.
  - Cold start: **485–761 ms** over 5 runs.
  - Idle memory 15 s after the project opened through `ove app open`, with the background-task queue empty
    (`ove tasks wait` returned at once): **69–84 MB (81 MB)** on Home.
  - With a 320×180 H.264 clip: **496–507 MB (849 MB)**.
  - With a 3840×2160 60 fps H.264 clip: **699–703 MB (1061–1064 MB)**.
  - Even the 320×180 clip costs about 500 MB, so most of it is spent per open project (GPU device, compositor,
    engine), not per pixel. The 250 MB budget is still missed; the alpha.2 release notes say so, and it is a gate for
    alpha.3 (`docs/releases/plan-0.1.0-alpha.2.md`).
  - Candidates: the playback frame queue (8 frames, filled even while paused) and the compositor's spare textures
    (up to 4 per size).

### Idle memory budget (task 6.2a, Windows; 2026-12-03)

Reference PC as above (Ryzen 9 5950X, 128 GB, RTX 4070, driver 32.0.16.1088), release build of `dev` at dcfc156 and
of this change. Method: fresh library with one project holding one clip, the app started,
the project opened through `ove app open`, background tasks waited for, 15 s idle, then the address space of
`ove-desktop.exe` walked (`VirtualQueryEx` + `QueryWorkingSetEx`). WS = working set; private WS = resident pages
not shared with other processes; private bytes = commit. Other workers were building on the machine during the
measurements, so it was not quiet; idle memory does not depend on that, timings do.

Where the memory went before (320×180 H.264 clip, `ove-desktop.exe`, WS 494–520 MB, private WS 496–498 MB): almost
all private allocations. Resident blocks of exactly 128, 64 and 64 MB, and two of 30.6 MB: wgpu's D3D12 suballocator
(gpu-allocator) with its default `MemoryHints::Performance` reserves 64–128 MB host-visible blocks (upload and
readback heaps), which are resident process memory on Windows, and every device has its own. The viewer and the
timeline compositor each opened a device. Rust heap (one mimalloc arena): 70 MB resident. DLL code: 89 MB WS, 5 MB
of it private. Forcing the CPU compositor (`OVE_BACKEND=cpu`) alone gave 294 MB WS, which pointed at the second
device.

Each change, measured on its own where possible (MB):

| Build | 320×180 clip: WS / private WS / private bytes | 3840×2160 60p clip: WS / private WS / private bytes |
|---|---|---|
| Before (dcfc156) | 494–520 / 496–498 / 843–845 | 698 / 700 / 1050 |
| wgpu `MemoryHints::MemoryUsage` only (two devices) | 245 / 246 / 457 | – |
| One shared device only (default hints) | 342 / 312 / 536 | – |
| Both | 216–224 / 186–194 / 404–406 | 435 / 406 / 626 |
| Both + at most 4 software decoder threads above 1080p (final) | 220–247 / 190–193 / 404–405 | 337–341 / 308–311 / 523–525 |
| Not adopted: timeline prefetch queue 4 → 2 frames | 206 / 176 / 389 | 413 / 383 / 600 |
| Not adopted: mimalloc `MIMALLOC_PURGE_DELAY=0` (on the old build) | 487 / 488 / 847 | – |

Final build, other cases: 1280×720 HEVC Main10 clip 266 / 235 / 447; Home (no project) 71 / 33 / 72, unchanged
(72 / 33 / 73 before). Left in the final 320×180 case (private WS about 190 MB): Rust heap about 76 MB (mostly 1080p
RGBA frames: the 4-frame prefetch queue of the timeline renderer and the frame shown), one D3D12 device's driver
allocations and gpu-allocator blocks about 100 MB, DLLs about 5 MB private.

WebView2 is not in the numbers above. Its six processes (browser, GPU, renderer, network, storage, crashpad) hold
private WS 81 MB on Home and 106–115 MB with a project open (WS 331–384 MB, mostly shared DLL pages; private bytes
255–328 MB), the same before and after this change: a floor that the app's own code does not move.

The check in CI (`tools/idle-memory.py`, release workflow, real-Windows job) reads Windows' own private working set
(`PROCESS_MEMORY_COUNTERS_EX2.PrivateWorkingSetSize`, Task Manager's "Memory" column), which counts somewhat lower
than the page walk. With it, 320×180 clip, three runs: `ove-desktop.exe` **153–156 MB** (budget 250 MB, met); with
WebView2 264–268 MB (ratchet 300 MB; over the 250 MB budget if the budget includes WebView2). The build before the
change fails the check (418 MB; 531 MB with WebView2). A 3840×2160 clip: 267 MB for `ove-desktop.exe`, 376 MB with
WebView2: still over the budget.

Not degraded:
- Playback, `ove-bench` software decode, 100 seeks, 8 → 4 threads: 4K60 H.264 0 dropped either way, seek p50 58–61
  → 60–62 ms, p95 75 → 83–85 ms, peak 358 → 261 MB; 320×180 H.264 and 720p HEVC keep 8 threads.
- In-app timeline playback (release, new log line "playback stopped" with presented and dropped counts), five 4K60
  clips in a row, 4.5 s from the start, ten interleaved runs per setting on the loaded machine: 4 threads dropped 29
  frames in total (4 of 10 runs, at most 12), 8 threads 146 (4 of 10 runs, up to 61); 320×180 + 720p HEVC: 0 dropped
  in 2 runs. Memory after that 4K playback (five decoders open): 851–872 MB with 4 threads, 1332–1348 MB with 8.
- Cold start, process start to `ui ready`, ten runs each: before 364–455 ms, after 355–417 ms (budget 1.5 s).
- Installers (`tools/package.sh`, release): NSIS **34.1 MB**, MSI **47.9 MB** (budget 60 MB).

Options for the rest (not done here): release the timeline renderer's decoders and prefetched frames after some idle
time (about 100 MB at 4K, at the price of a slower first frame when playback resumes); hardware decode for timeline
preview (frames stay on the GPU; needs the zero-copy import of 5.1); for WebView2, the
`MemoryUsageTargetLevel` low setting while the window is hidden or minimised (does not help an open, visible project)
or running the network service in the browser process (Chromium flag, about 7 MB). With WebView2 counted, 250 MB
needs about 140 MB or less for `ove-desktop.exe` with a clip open, which takes a design change (for example a
second, smaller preview resolution, or decoding to the GPU), not more trimming.

### Idle memory budget: definition (2026-12-03, approved by the CTO and CEO reviewers)

- **Budget:** idle RAM <= 250 MB with one project open (openspec/config.yaml) is measured on `ove-desktop.exe` alone, as
  its private working set (Windows' `PrivateWorkingSetSize`, Task Manager's "Memory" column), by
  `tools/idle-memory.py`: a fresh library, one project holding one clip, the project opened through `ove app open`,
  background tasks done, 15 s idle. Reference clip: `tests/media/files/h264_longgop.mp4` (H.264 long-GOP, 320×180,
  30 fps, 4 s, made by `tests/media/media.py`); any clip up to 1920×1080 must stay inside it too.
- **Ratchet:** `ove-desktop.exe` plus its WebView2 processes <= 300 MB (measured 264–268 MB). Not the product budget;
  WebView2 alone holds about 110 MB with a project open.
- **4K:** a 3840×2160 clip took 267 MB for `ove-desktop.exe` (308–311 MB by the page walk), 376 MB with WebView2.
  With the idle release below it is 111–113 MB after the 10 s park timeout; before the timeout it is still 291 MB.
- **CI:** the release workflow runs the check in its real-Windows job with `continue-on-error: true` until it has
  run once on a hosted runner. Those runners have no GPU: the viewer uses WARP (software D3D12) and the compositor the
  CPU, whose idle memory was never measured. Make the step a gate (remove `continue-on-error`) after that first run,
  with the budget unchanged or a recorded reason.

### Decoder threads: export and proxy throughput (2026-12-03)

The 8 → 4 software decoder threads above 1080p (`ove-media` `decoder_threads`) also apply to export and proxies.
Measured with a 10 s 3840×2160 30 fps H.264 clip (libx264 `fast`, CRF 23, GOP 60, 26 Mbit/s), release builds,
alternating runs (fps = source frames / wall time):

| Job | 8 threads | 4 threads |
|---|---|---|
| `ove export --size match` (4K H.264 out), 5 runs each | 21.2, 22.2, 29.7, 30.4, 26.8 | 20.5, 29.0, 29.2, 28.7, 29.8 |
| `ove export --height 1080`, 2 runs each | 21.7, 24.4 | 21.2, 29.6 |
| Proxy (`ove_render::proxy::make`), hardware decode (D3D11VA, 2 threads either way) | 21.3, 28.0 | 22.1, 28.1 |
| Proxy, software decode forced, 5 runs each | 30.4, 48.9, 49.0, 49.6, 49.6 | 34.4, 49.1, 49.6, 49.8, 48.4 |

The first rounds ran while other builds loaded the machine (the low numbers on both sides). Four threads are not
slower: export is bound by compositing and encoding (about 30 fps), proxies by the encoder. So export and proxies keep
the same rule as playback, and `DecoderOptions` has no thread hint.

### Decoder LRU trim and idle release (2026-12-03)

Reference PC, release builds, private working set of `ove-desktop.exe` (Windows' figure, as `tools/idle-memory.py`
reads it). Other workers were building on the machine, so dropped-frame counts vary from run to run; runs were
interleaved to compare builds under the same load.

- **LRU trim.** The renderer closes a decoder not used for `KEEP_DECODER_FRAMES` (30) rendered frames. Before, it
  closed only decoders unused for 240 requests, checked every 120 frames, so playing a timeline through kept one
  decoder per clip. Closing runs on a thread of its own: closing a 4K decoder joins FFmpeg's frame threads and frees
  about 100 MB, which must not hold up a frame (with closing on the render thread one run dropped 6 frames where the
  old build dropped none).
- **Idle release.** A timeline preview left paused for 10 s with nothing waiting is parked: the frames rendered ahead
  are dropped and the decoders closed (`TimelineSource::park`). The next transport command seeks to the frame shown,
  so the player waits for that frame before its clock runs; a play request is also held until the renderer has filled
  its 4-frame queue again (at most 1 s), so playback starts with the usual lead. Log lines: "timeline preview parked",
  "resumed: first frame", "resumed: playing".

| Case | Before (dcfc156 + earlier changes) | After |
|---|---|---|
| 3840×2160 clip open, 5 s idle | 289 MB | 291 MB (not parked yet) |
| 3840×2160 clip open, 15–20 s idle | 267–270 MB | **111–113 MB** (with WebView2 220–224 MB) |
| 320×180 clip open, 15–20 s idle | 153–156 MB | **104–112 MB** (with WebView2 216–225 MB) |
| Five 4K60 clips played 4.5 s, 3 s after stop | 779–818 MB | 446–470 MB |
| Same, 20 s after stop | 751–764 MB | 127–134 MB |

Playback, five 4K60 clips in a row, 4.5 s, dropped frames per run:
- Without a park (play 2 s after opening), interleaved: old build 60, 53, 61, 0, 0; new build (LRU) 19, 2, 0, 0, 0.
  All such runs of the new build: 4 of 18 dropped frames (2, 8, 19, 60). The LRU trim does not cost frames.
- First frame after a resume: 56–76 ms at 4K (decoder open and seek), 36–42 ms for 320×180 + 720p clips; playing
  starts 218–320 ms after the request (queue filled).
- Play after 20 s idle (the new build parks, the old one does not), interleaved: old build 0, 0, 0, 36, 93; new build
  0, 34, 5, 82, 87 (the last two rounds under load for both). All resume runs of the new build: 10 of 19 dropped
  frames (5 to 92; 82, 87 and 92 during load spikes), against 4 of 18 runs without a park. A wait of at least 1.5 s
  before playing: 2, 0, 0, 0, 0, against 7, 0, 0 without it, too few runs on a loaded machine to tell, and too long a
  delay to adopt. **Open:** on this machine a resumed 4K preview is more likely to drop frames in its first seconds
  than a warm one. The 4K compositing is close to real time here (26–45 ms per frame at 30 fps, logged), so any extra
  work early in playback shows; a 320×180 + 720p timeline dropped none after a resume (2 runs). To be measured on a
  quiet machine before alpha.3; if it holds, options are a longer park timeout, keeping the decoder of the clip under
  the play head (about 100 MB at 4K), or a longer queue for the first second after a resume.
- `idle-memory.py` measures after 15 s, past the park timeout, so it reads the parked state (with `--idle 5`, the
  state before: 167 MB for 320×180, 291 MB for 4K).

### Batch B8a checks (Windows 11, same machine, 2026-12-03)

Windows 11 Enterprise 10.0.26320, two displays: `\\.\DISPLAY1` 2560×1440 at 125 % (primary, work area 2560×1380)
and `\\.\DISPLAY2` 1080×2560 portrait to its right. Debug build unless stated.

Window placement (4.1a), by hand: the app was started with a prepared `window-state.json` and its window
rectangle read with `GetWindowRect`; the person's own saved state was put back afterwards.

| Scenario | Result |
|---|---|
| First launch (no saved state) | 1800×1125 px (1440×900 at 125 %) centred on the primary work area at (380, 127); saved on close |
| Saved on the connected portrait display, 1300 px wide at x = 2600 | clamped inside that display: (2560, −600), 1080×900 |
| Saved on a display that is not connected (`\\.\DISPLAY7` at x = 6000, 1800×1000 at 100 %) | moved to the primary display keeping its logical size: (155, 65), 2250×1250 |

The 1024×640 minimum applies when the person drags the window edge; a programmatic `SetWindowPos` to 500×300 is not
limited by Windows (the minimum is a tracking size), so it was not used as the check. The unit tests cover the
minimum on restore.

Single instance, "Open with" and routing (4.3a), by hand on a throwaway library: the app started with a media path on
its command line made a project from it (`h264_longgop.ove`); a second launch with another file exited 0, logged
"second launch forwarded to the running instance" and "open request routed", and the file was added to the open
project. One `ove-desktop` process the whole time. The window drop is checked by the app e2e flow "media: Import
button and window drop" (passed 2026-12-03).

Forced panics (4.4): `ove-desktop` unit tests `a_panicking_command_answers_with_an_error_and_the_app_keeps_working`,
`panic_becomes_error_and_thread_joins` and the app e2e flow "resilience: a forced panic in a worker and in the viewer"
passed. (Started from a sandboxed shell that cannot create a WebView2, the app panicked in its setup hook with
"failed to create webview … The requested resource is in use" and wrote a crash report; a normal start is not
affected.)

GPU (5.1): `nv12_bars_golden`, `p010_bars_golden`, `rgba_bars_golden`, `recovers_from_device_loss` and
`device_loss_while_rendering_continues_on_the_cpu` pass on the RTX 4070 (D3D12). Hardware decode (2.4a):
`hardware_frames_seeks_and_fallback_match_software` passes in 34 s.

Benchmark on the matrix (3.3a): `every_matrix_file_reports_or_is_refused` ran `ove-bench` on all 22 files: 17
reports valid against `schema.json`, 5 refused as expected. The CI step "benchmark on the matrix" had stored empty
JSON files in every run (`cargo run -p ove-bench` could not choose between `ove-bench` and `stale-apply`); the
crate now sets `default-run`.

Release build (`pnpm tauri build --no-bundle`, this branch):

- Cold start (4.5a), process start to the `ui ready` log line, 5 runs: **416, 422, 435, 479, 555 ms** (budget 1.5 s).
- In-app playback of a 3840×2160 30 fps H.264 clip (10 s, GOP 60) on the timeline: 8 s after `ove app play` the
  playhead was at 8.1 s (frame 243), so the preview kept real time. The dropped-frame count of that run was not read.

### Batch B8b checks (Windows 11, same machine, 2026-12-03)

Debug build, app e2e flows (`apps/desktop/e2e-app`).

**Output device change (3.2a).** This PC has three active outputs (two monitors' HDMI audio and a Realtek digital
output). Flow "audio device": during timeline playback (volume 5 %) the system default output was switched from
"SA322QU A" to "LG ULTRAWIDE" with the system's default-endpoint interface (`e2e-app/lib/default-audio.ps1`, the
interface Windows' sound settings use), then switched back. The diagnostics, which now report the output device and
the number of device changes, showed playback on the new device 802 and 814 ms after the switch in two runs (this
includes the 250 ms device poll and the 50 ms diagnostics poll); playback kept playing and frames kept coming
(frame 7 to 16 within the next second). The no-device fallback is covered by the `ove-playback` tests
`open_default_succeeds_or_reports_unavailable` and `no_audio_device_uses_system_clock` (both pass). Whether the sound is heard on the new
device was not checked by ear (a shared PC).

**Transport (5.4a).** Flow "transport" on a source file (`h264_longgop.mp4`, 120 frames at 30 fps): Home goes to
frame 0, ten presses of → give frame 10, ← gives 9, End gives frame 119; L plays at 1× then 2×, K pauses, J plays at
−1× then −2×; the play button and Space toggle playback; the typed timecode 00:00:01:05 seeks to frame 35; loop on
wraps playback from near the end to the start; a drag along the ruler moves the playhead. Not checked in the built app:
the frame-accurate seek by frame checksum (checked headless by `ove-bench` and the `ove-media` seek tests) and
playback of a variable-frame-rate file in the viewer (6.1a).
- Found and fixed: playback never reached the end of a file whose sound ends before its picture. The audio ring
  re-stamped its position at every callback even when it had nothing left to play, so the audio clock stopped at the
  end of the sound: the playhead stayed on the last frame, "playing" stayed on, and looping never wrapped. The
  producer now marks the end of the sound (`AudioRing::set_ended`); after that an empty queue keeps the last
  position, so the clock goes on in wall time. Before the end, an empty queue is still a stall that holds the
  picture (`audio_stall_holds_video`). Unit test `after_the_sound_ends_the_clock_keeps_going`.

**Layering (5.2a, 5.3a).** Per the gate record below, Windows uses candidate 3 (frame streaming). With it the app e2e
flows "viewer" (overlay against the frame 0.00 px, full screen, guides) and "layout" (1280×800 and 1920×1080)
pass on this machine (2026-12-03). Candidates 1 and 2 were not re-measured.

### In-app playback of the matrix (6.1a, Windows, release build, 2026-12-03)

App e2e flow "matrix playback" (release build `tauri build --no-bundle`, candidate 3 streaming): each of the 17
video files of the matrix opened in the viewer (`open_media`) and played 3 s from the start, first with the UI idle,
then with a panel-sized element animated every display frame (rotation, shadow, text). Load: the machine was shared;
just before the run the CPU was at 22–27 % (other workers), falling to 7–10 %; during the run the mean was 39 %
(max 91 %), the app included.

| file | size, fps, decode | idle: reached/due, presented, dropped | animating: reached/due, presented, dropped |
|---|---|---|---|
| av1.mkv | 320×180 30, D3D11VA | 89/90, 91, 0 | 89/90, 89, 0 |
| dnxhr_hq.mxf | 1280×720 25, software | 49/50, 49, 0 | 49/50, 49, 0 |
| h264_4k60.mp4 | 3840×2160 60, D3D11VA | 59/60, 60, 0 | 59/60, 60, 1 |
| h264_60fps.mov | 320×180 60, D3D11VA | 119/120, 119, 0 | 119/120, 119, 0 |
| h264_longgop.mp4 | 320×180 30, D3D11VA | 89/91, 89, 0 | 89/91, 90, 0 |
| hevc_hdr_vfr.mov | 1280×720 29.3 VFR, D3D11VA | 56/59, 50, **8** | 56/59, 51, **7** |
| hevc_hlg_patches.mov | 1280×720 30, D3D11VA | 29/30, 29, 0 | 29/30, 30, 0 |
| hevc_main10_420.mp4 | 320×180 30, D3D11VA | 89/90, 90, 0 | 89/90, 89, 0 |
| hevc_main422_10.mov | 320×180 30, software | 89/90, 90, 0 | 89/90, 89, 0 |
| hevc_pq_patches.mov | 1280×720 30, D3D11VA | 29/30, 29, 0 | 29/30, 29, 0 |
| prores_4444.mov | 320×180 30, software | 89/90, 90, 0 | 89/90, 90, 0 |
| prores_hq.mov | 320×180 30, software | 89/90, 89, 0 | 89/90, 89, 0 |
| prores_lt.mov | 320×180 30, software | 89/90, 90, 0 | 89/90, 89, 0 |
| prores_proxy.mov | 320×180 30, software | 89/90, 89, 0 | 89/90, 90, 0 |
| truncated_faststart.mp4 | 320×180 30, software | 54/91 (file ends at 1.8 s), 55, 0 | 54/91, 54, 0 |
| vfr_phone.mp4 | 320×180 29.9 VFR, D3D11VA | 88/90, 78, **10** | 88/90, 78, **11** |
| vp9_opus.webm | 320×180 30, D3D11VA | 89/90, 89, 0 | 89/90, 90, 0 |

("Due" is 3 s of frames at the file's rate; "reached" the playhead frame after 3 s; "presented" frames drawn in the
page.) Against the media-playback requirement: the matrix files are 1–4 s synthetic stand-ins, so the 60 s runs of
3840×2160 H.264/HEVC 10-bit/ProRes and 1080p DNxHR at 60 fps the requirement names cannot be made from them (real
footage, 2.1, is still missing); 4K60 H.264 dropped 0 frames idle and 1 with the animating panel. Finding: the two
variable-frame-rate files drop 7–11 frames in 3 s in the app (headless `ove-bench` drops none on the same files),
with or without the animation; not investigated in this batch. 6.1a stays open.

**VFR drops: cause and fix (2026-12-04, batch B-PERF follow-up).** Both VFR files have a frame of 8-10 ms in every
three (`vfr_phone.mp4`: 45, 45, 10 ms ...). The engine waited between playback ticks with a 4 ms channel timeout, but
a channel wait sleeps in steps of the system timer: on this PC `recv_timeout(4 ms)` took 15.5 ms (median of 50) and
`thread::sleep(4 ms)` 4.2 ms. So the player ticked at about 64 Hz, a short frame often fell due in the same tick as
the next one and was superseded, and superseded frames count as dropped; `ove-bench` sleeps with `thread::sleep`
(0.5 ms) and dropped none. While playing, the engine now polls its channel and sleeps 2 ms with `thread::sleep`
(`recv_busy`, unit test `a_busy_engine_ticks_every_few_milliseconds`); the decode worker's wait on a full queue had
the same 2 ms channel timeout and now sleeps the same way. Same flow, release builds, back to back (no rustc running):

| file | before (387f3f2): idle | animating | after (7423bfc): idle | animating |
|---|---|---|---|---|
| hevc_hdr_vfr.mov (1280×720 29.3 VFR, D3D11VA) | 56/59, 51, **7** | 56/59, 49, **10** | 56/59, 58, **0** | 56/59, 58, **0** |
| vfr_phone.mp4 (320×180 29.9 VFR, D3D11VA) | 88/90, 73, **15** | 89/92, 78, **14** | 88/90, 88, **0** | 88/90, 88, **0** |
| h264_4k60.mp4 (3840×2160 60, D3D11VA) | 59/60, 58, **2** | 59/60, 58, **2** | 0 dropped | 0 dropped |

(reached/due, presented, dropped.) Every other matrix file dropped 0 before and after. 6.1a stays open: it needs the
reference machines and the 60 s files of the required formats (2.1).

**The playback tick on macOS (2026-12-04).** The engine's tick test (`a_busy_engine_ticks_every_few_milliseconds`,
median under 6 ms for a 2 ms tick) failed on GitHub's macOS runner with a median of 18 ms, also in the serial test
step. The runner was not too slow to measure: macOS coalesces timers. A diagnostic on the hosted `macos-15` runner (a
3-core VM; 200 waits each, median / p90) measured, for a 2 ms wait: `thread::sleep` 10.0 / 10.1 ms, a channel
timeout 10.0 / 10.5, `mach_wait_until` 10.0 / 10.0, the same at QoS user-interactive and utility and with every core
busy; a kqueue timer marked critical (`NOTE_CRITICAL` with no leeway) 2.05 / 2.1 ms; and every kind of wait 2.0 ms
on a thread with the time-constraint (real-time) policy. Timer coalescing is a power feature of macOS in general, not
only of the VM, so the engine's tick waits with `ove_media::precise::sleep`: a one-shot critical kqueue timer on
macOS (`thread::sleep` elsewhere). The decode worker's wait on a full queue uses it too. A real-time thread was not
chosen: the engine does unbounded work between ticks (opening files, seeks), which a time-constraint policy does not
allow. Windows (hosted `windows-2025`): `thread::sleep(2 ms)` 2.5 ms, a channel timeout 15.5 ms.

### Gate decision (task 6.3a, Windows)

- **Layering on Windows: candidate 3 (frame streaming into the web view).** It is the default on Windows, and the app
  e2e viewer and layout flows pass with it. Candidate 1 (a child window under a transparent WebView2) did not show
  the picture when it was measured on Windows Server 2025: WebView2's transparent background does not reveal a
  sibling window below it. The DirectComposition variant of candidate 1 is not built. Candidate 2 (above) has no
  popup layer, so menus over the viewer would be hidden. Neither was re-measured on this machine (5.2a, 5.3a open).
- **4K playback:** in-app, 4K30 H.264 keeps real time in the release build (above). Headless `ove-bench`: 4K60 H.264
  on D3D11VA presents 60 of 60 frames, seek p50/p95 87/136 ms, peak 340 MB (Benchmark, task 3.3, Windows).
- **Targets met on Windows:** cold start (416–555 ms ≤ 1.5 s), installer size (NSIS 34.1 MB ≤ 60 MB),
  seek p95 ≤ 300 ms for long-GOP 4K on the hardware path.
- **Targets not met or not measured on Windows:** idle RAM with a 3840×2160 clip open (267 MB for `ove-desktop.exe`
  before the park timeout; a 320×180 clip is 153–156 MB, met: "Idle memory budget" above); in-app playback of the full matrix and with a panel animating (6.1a); the frame-accurate seek by checksum and a
  variable-frame-rate file in the built app (5.4a); real camera footage (2.1). Output-device switching (3.2a) was
  met in batch B8b (above).
- **Follow-ups:** the streaming path copies RGBA frames through the web view, and the preview renders at 1080 lines; a
  native layer on Windows needs the DirectComposition variant. Owner sign-off on this record is still needed; the
  macOS half is 6.3b.

### Layering candidates on Windows 11 and the remaining transport checks (tasks 5.2a, 5.3a, 5.4a), 2026-12-04 (batch B9c)

Machine: Windows 11 Enterprise 26320, Ryzen 9 5950X, RTX 4070, one display at 100 %. Release build of this batch.

**Layering, measured on the screen.** App e2e flow "viewer layering" (flows-verify.mjs), run once per candidate with
`OVE_VIEWER_LAYERING=below|above|stream`. The window is restored, maximised and made topmost
(`lib/front-window.ps1`); `lib/screen-rect.ps1` then copies the viewer rectangle from the screen (physical pixels,
from the window's client area) and counts its colours (4 bits per channel). A clip of colour bars (`h264_longgop.mp4`)
is paused at frame 45. Then the viewer's context menu is opened over the picture, and the menu's rectangle is captured
open and again after it closed: the menu is visible when the two captures differ.

| Candidate | Backend reported | Viewer rectangle on screen | Menu over the viewer |
| --- | --- | --- | --- |
| 1, under a transparent WebView2 (`below`) | nativeBelow | **No picture.** The rectangle shows the windows behind the app (84 colours of other applications' text): the transparent web view makes the window see-through there, and the native child surface under it is not shown. | Visible (drawn by the page), mean difference 15.3 |
| 2, above the web view (`above`) | nativeAbove | Picture (181 colours, the bars and the timecode) | **Hidden.** The capture with the menu open equals the one with it closed (difference 0.0): the video covers the menu |
| 3, frames streamed into the page (`stream`, the Windows default) | stream | Picture (181 colours) | Visible, mean difference 94.6 |

Candidate 1 therefore fails on Windows 11 as it did on Windows Server 2025 (the earlier record, "Gate decision"):
WebView2's transparent background does not show a native window under it. The screen captures stay in the test
output only (they show other applications' windows).

Candidate 3 with the placement scenarios:
- Resize and layout changes: e2e "layout: at 1280x800 and 1920x1080 nothing sticks out of its panel or overlaps"
  passed; "workspace: layouts, a splitter drag while playing, maximise" passed (83 frames presented, 2 dropped during
  the drag).
- Full screen and alignment: e2e "viewer: overlay lines up with the frame …, full screen, rates" passed; overlay
  against the frame 0.00 px.
- Menu over the viewer: visible (table above).
- Scale change: in "viewer layering", the page's pixel ratio set to 1.25 and back to 1 through the DevTools protocol
  (`Emulation.setDeviceMetricsOverride`): the streamed frame followed at the new physical size (1150×646 CSS pixels
  → a 1437×808 frame at 1.25, 1150×646 at 1) and filled the viewer rectangle exactly. This emulates the page side of a
  move to a 125 % display; a real second display was not available.

**Transport.** App e2e flow "transport frames" (flows-verify.mjs), debug and release builds, with two clips made by the
fixture FFmpeg whose frames show their own number as a 12-bit code (so the frame on screen is identified exactly at
any viewer size): a long-GOP H.264 file (GOP 60, 3 B-frames, 30 fps, 600 frames) and a variable-frame-rate file
(600 timescale, frames 0, 12 or 24 ms late in turn, 599 frames). The reference decode (FFmpeg) reads every frame's code
as its index. For each file, 20 seeks (keyframes, the frames around them, B-frames, the last frames) through the
transport's `seekFrame`, which asks for the middle of frame N's interval:
- Long-GOP: 20 of 20 show frame N.
- VFR: 20 of 20 show the frame whose presentation interval holds the time asked for (for example 59 → 58, 179 → 178,
  where the late frame 58 still covers the time).
- Ten steps from frame 100: frame 110 on both files.
- 3 s of playback: 93–94 frames presented, 0 dropped, mean audio/video offset 1.1–1.4 ms (max 1.9 ms) on both files.

The e2e flow "transport" (step, Home/End, J/K/L at ±1× and ±2×, play button, Space, timecode entry, loop, scrub)
passed again in the same run. The diagnostics overlay is used by the e2e flows "resilience" (its panic buttons)
and "audio device" (its device line).

### Playback memory and stale frames after a seek on a slow viewer, 2026-12-07 (batch B9e)

Cause. The engine sent every presented frame to the viewer thread over an unbounded channel. A viewer slower than
playback (the software GPU of a CI runner) queued frames: 8 MB each for the 1080-line GPU preview, so the editor grew
by hundreds of MB a minute, and after a seek the viewer kept presenting old frames of playback for seconds. The viewer
now handles all waiting messages at once and presents only the newest frame among them; the frames it leaves out are
counted in the diagnostics (`supersededFrames`). The diagnostics also give the time of the frame on screen
(`viewer.frameTime`), the number of the newest picture streamed to the page (`viewer.streamSeq`, the canvas carries
the painted number as `data-seq`) and the name of the open media (`mediaName`); the "transport frames" flow waits for
the frame to be on screen with them, not only for the transport position, which a seek sets at once.

App e2e flow "playback memory" (debug build, 55 s of timeline playback of a 1080p clip with 6-channel PCM sound),
editor private working set growth from 5 s to 60 s:

| Configuration | Before | After |
| --- | --- | --- |
| Software GPU (`OVE_GPU_SOFTWARE=1`), GPU compositor | +1605.2 MB, +1800.6 MB | +6.8 MB |
| Hardware GPU (RTX 4070) | not measured | +9.4 MB |
| Software GPU, CPU compositor (`OVE_BACKEND=cpu`) | not measured | +5.8 MB |

App e2e flow "transport frames" with the software GPU, the app limited to 2 or 4 CPU cores (`start /affinity`) to be
as slow as a CI runner. Before: the first vfr seeks showed frames of the cfr clip played before (0 → 86, 1 → 102,
59 → 121 on 2 cores; 0 → 53, 1 → 55, 97 → 87 on 4 cores), as on the runner. After: 20 of 20 seeks right on both
files and ten steps 100 → 110, in 3 runs on 2 cores and 2 runs on 4 cores. One run on 4 cores before the flow waited
for the media by name read the frame rate of the clip open before (30.000 for the vfr file), which is fixed in the
flow. Headless test `ove-playback/tests/media_seek.rs` (player and decode worker, no app window): the flow's seeks,
ten steps and a seek to 0 after playing, 20 rounds on each clip: 920 of 920 right.

CI run 47812108513 (b9113de) passed "playback memory" on the runner (+-20.4 MB over 55 s; 671.6 MB in run
47783247178 before) but showed every seek one frame late in "transport frames": the viewer recorded the frame's time
before presenting it, so a check could see the new time with the old picture's number while the software GPU was still
rendering. The time is now recorded with the number once the frame is presented, and the flow also waits for a
present after each command (the state read just after a command can still be the one before it; a 2-core run read
frame 0 for the seek to 1 that way). After both: 4 of 4 local runs right (hardware GPU; software GPU on 2 cores twice
and on 4 cores).

### Committed memory by region after the 200-files flow (batch B9a part 3, 2026-12-07)

Why: the app e2e flow "background 200 files" read the editor's private working set at 189.7, 251.5 and 327.8 MB on
the CI runner (limit 250 MB) and 150 to 185 MB on the development PC. Decision (CTO and CEO, 2026-12-07): no
working-set trimming; the flow asserts the live Rust heap (at most 32 MB) and the committed private bytes (the highest
CI value plus 15 percent, 900 MB) as a regression check, not the product budget, and logs the working set only.

Why the working set is not a usable check: on the runner the same app read 7.6 MB after idle in one flow (the system
had trimmed it) and over 300 MB in another. On this PC, after the flow, asking Windows to release the working set took
the editor from 184 MB to 1.8 MB, and it touched only 10.8 MB again in the next 20 s: most of what the working set
shows is committed memory the idle editor does not use.

Tools (branch w9-vad): debug builds count the live Rust heap (`ove_desktop_lib::heap`, a counting wrapper around
mimalloc); `diagnostics` reports it and the committed private bytes; `debug_memory_regions` walks the address space
with VirtualQuery and sums committed memory by kind (writable image pages per module, mapped sections, the native heaps
from HeapWalk, mimalloc by `mi_is_in_heap_region`, thread stacks by their guard pages, and other private memory with
its largest allocations); `OVE_GPU_SOFTWARE=1` opens only the software adapter (WARP), as on a runner without a GPU.

Committed private memory in MB, idle with an empty queue after the reopen (debug build):

| Region | CI runner, WARP, run 47801199942 | CI runner, WARP, run 47848916182 | This PC, WARP | This PC, hardware GPU (RTX 4070) |
| --- | --- | --- | --- | --- |
| Rust heap, live (counted) | 14.9 | 13.4 | 12.6 to 14.2 | 26.6 |
| mimalloc arena (the Rust heap plus free pages it keeps) | 395.7 | 463.9 | 116.8 to 133.8 | about 155 (counted as other before the classification fix) |
| Native heaps (C runtime, so FFmpeg; WebView2's host side) | 186.6 | 194.8 | 20.2 to 21.8 | 30.5 |
| Other private (GPU driver or WARP, direct page allocations) | 94.8 | 95.6 | 91.9 to 93.1 | 348.8 (with the mimalloc arena) |
| Mapped sections | 8.5 | 8.5 | 0.7 | 257.3 (driver shared memory) |
| Writable image pages | 5.6 | 5.7 | 9.4 | 36.3 (24.6 in the NVIDIA user-mode driver) |
| Thread stacks (allocations) | 13.2 (259) | 17.2 (344) | 6.0 to 7.2 (103 to 137) | 9.2 (114) |
| Total committed / private bytes | 704.3 / 700.5 | 785.8 / 782.6 | 246.8 to 303 | 682.2 / 429.5 |
| Private working set (logged only) | 374.8 | 388.8 | 145 to 184 | 136.3 |

Findings:
- The live Rust heap is small everywhere (12 to 27 MB). The largest item on the runner is mimalloc keeping freed
  pages committed: 464 MB committed for 13 MB live. A forced `mi_collect` returned 24 MB on this PC; eager commit off
  changed nothing; immediate purge changed nothing. What stays is free space in pages that still hold live blocks, and
  blocks freed by other threads that wait until their owning thread runs again. The runner has many more threads (344
  stacks against about 116 here): a thread that allocated and then sleeps or exits keeps its pages. Not a small fix.
- The second item on the runner is the native heap (187 to 195 MB against about 21 MB here): C runtime allocations,
  so FFmpeg's decoders and WebView2's host side; compacting the heaps (HeapCompact) returned nothing. Not attributed
  further in the time box.
- WARP holds about 61 MB in one allocation plus about 30 MB in smaller ones; on the hardware GPU the driver holds about
  350 MB private and 257 MB mapped. That is the driver's, and it is the same before and after the flow.
- Small wins made: a thread returns mimalloc's free pages every 30 s (`heap::start_collector`, 24 MB here); media
  thumbnails reach the web view as `ove-thumb` URLs instead of base64 in every project view (each view of 200 media
  was about 7 MB of text, built, copied and sent on every edit; here 17 MB less committed memory, on the runner no
  measurable drop). The packet leak fixes of part 2 (audio and video decoders) are in too.
- Follow-ups (open tasks 6.4 and 6.5 in tasks.md): the mimalloc retention on many-thread machines, and the native heap
  on the runner.

### macOS verification (Apple M4, macOS 26.6.2, 2026-12-13)

- Hardware decode (task 2.4b), `OVE_REQUIRE_HW=1 cargo test -p ove-media --test hardware`: VideoToolbox decodes
  h264_longgop, h264_60fps, h264_4k60, hevc_hdr_vfr, hevc_main10_420, hevc_main422_10, prores_proxy, prores_lt,
  prores_hq, av1, vp9_opus and vfr_phone. All are bit-exact with FFmpeg's software decoders except ProRes 422, whose
  standard leaves inverse-transform rounding to the decoder: largest difference 4 ten-bit steps, mean 0.013-0.016.
  ProRes 4444 decodes in software: against the source picture VideoToolbox's chroma is off by a mean of 25-42 and up to
  1,324 of 4,095 at colour edges (FFmpeg's by 0.5-0.6; luma exact in both), so `video.rs` keeps 4:4:4 ProRes off the
  hardware path. dnxhr_hq has no VideoToolbox decoder. On the hosted macos-15 runner (a virtual machine) VideoToolbox's
  H.264 frame 0 differs from software; the test now prints how, to settle whether that is the VM's decoder.
- Cold start (4.5b), release app from the .dmg, `tools/cold-start.py --runs 7`: 590, 470, 460, 905, 695, 498, 624 ms
  (warm-up 756 ms), median 590 ms (budget 1.5 s).
- Installer (6.2b): `tools/package.sh` → OpenVideoEditor_0.1.0_aarch64.dmg 46.7 MB (budget 60 MB), .app 112.8 MiB;
  LSMinimumSystemVersion 14.0 and every shipped library built for macOS 14.0 (`tools/macos/bundle-libs.py` checks).
- Idle memory (6.2b), `tools/idle-memory.py` (footprint, Activity Monitor's "Memory"; WebKit's three processes
  counted): 320x180 clip, 15 s idle: app 142 MB, WebKit 108 MB, together 250 MB. 4K clip: 370 MB app at 5 s, 364 MB at
  15 s, 260 MB at 40 s (WebKit 112-120 MB). On Apple silicon the GPU's memory counts in the footprint (unified memory),
  so these are not comparable one to one with the Windows private working set. The 250 MB budget is met with a small
  clip, not with a 4K clip: the memory work stays open (STATUS.md).
- The app on macOS, by hand (computer use, 2026-12-13): the native viewer (NativeBelow, Metal) shows the picture under
  the web view with the selection handles and captions on top; playback through `ove app play` advances 3.000 s in
  3.017 s of wall time; the first cold play presented 180 frames with 12 dropped, later plays 0 dropped, A/V offset
  about 1 ms. Startup needs the person to allow access when the library is on an external volume (macOS prompt).
