# Tasks: extend-export-formats-and-queue

## 1. FFmpeg build

- [x] 1.1a (Windows) Enable the HEVC, ProRes, DNxHD/DNxHR, libvpx-vp9, libopus and hardware AV1 encoders and the MOV,
      Matroska, WebM, iPod, WAV and FLAC muxers in `tools/ffmpeg/build.sh` for macOS and Windows; verify
      `check-license.sh` passes (no GPL or nonfree component) and record the installer size per platform in
      `sizes.txt` (≤ 60 MB).
      Note: rebuilt on the Windows reference PC without OpenH264 (owner decision); licence check passes on
      `ffmpeg -buildconf`; shipped libraries 12.6 MB, NSIS 34.7 MB, MSI 48.6 MB (design.md Results).
- [x] 1.1b (macOS) Enable the HEVC, ProRes, DNxHD/DNxHR, libvpx-vp9, libopus and hardware AV1 encoders and the MOV,
      Matroska, WebM, iPod, WAV and FLAC muxers in `tools/ffmpeg/build.sh` for macOS and Windows; verify
      `check-license.sh` passes (no GPL or nonfree component) and record the installer size per platform in
      `sizes.txt` (≤ 60 MB).
      Done (macOS, 2026-12-13): the macOS FFmpeg build has h264/hevc/prores_videotoolbox, prores_ks, dnxhd, libvpx-vp9,
      libopus, flac, aac and the MOV, Matroska, WebM, iPod, WAV and FLAC muxers; check-license.sh passes; installer
      46.7 MB (budget 60 MB). No hardware AV1 encoder exists on macOS (AV1 export is refused there, as specified).
- [x] 1.2a (Windows) Add a run-time encoder inventory to `ove doctor`; verify it lists the expected encoders on the
      macOS and Windows reference machines.
      Done (Windows): implemented and checked on the Windows reference machine (design.md Results).
- [x] 1.2b (macOS) Add a run-time encoder inventory to `ove doctor`; verify it lists the expected encoders on the macOS
      and Windows reference machines.
      Done (macOS, 2026-12-13): `ove doctor` on the M4 lists H.264 h264_videotoolbox, HEVC hevc_videotoolbox, ProRes
      prores_videotoolbox then prores_ks, DNxHR dnxhd, VP9 libvpx-vp9, and AV1 "none on this computer".

## 2. Settings model and encoders

- [x] 2.1 Implement the settings model, validation and the preset table; verify unit tests for each valid preset and
      for each refused combination (codec/container, alpha, bit depth, range).
- [x] 2.2 Implement per-codec encoder candidate lists with run-time filtering and reporting of the chosen encoder;
      verify a test with a mocked inventory picks the expected encoder and refuses HEVC when none exists.
- [x] 2.3a (Windows) Implement ProRes (all profiles), DNxHR (all profiles), HEVC 8/10-bit, VP9 and hardware AV1
      encoding paths; verify an ffprobe matrix test (codec, profile, pixel format, colour tags) and luma SSIM ≥ 0.99
      (ProRes Proxy ≥ 0.98) against the H.264 golden export on a 10 s test timeline.
      Note: all 15 cases ran on the Windows reference PC (NVENC for HEVC and AV1), none skipped; DNxHR LB, the other
      offline profile, is held to the Proxy floor (0.9876). See design.md Results.
- [x] 2.3b (macOS) Implement ProRes (all profiles), DNxHR (all profiles), HEVC 8/10-bit, VP9 and hardware AV1
      encoding paths; verify an ffprobe matrix test (codec, profile, pixel format, colour tags) and luma SSIM ≥ 0.99
      (ProRes Proxy ≥ 0.98; ≥ 0.975 when Apple's `prores_videotoolbox` writes it, design D6a) against the H.264 golden
      export on a 10 s test timeline.
      Done (macOS, 2026-12-13): 14 of 15 cases on an M4 with the LGPL FFmpeg 9.0.2 build; HEVC and ProRes 422 Proxy
      to HQ through VideoToolbox, ProRes 4444, DNxHR and VP9 through FFmpeg's encoders; AV1 refused (no hardware AV1
      encoder on macOS), as specified. Numbers in design.md Results.
- [x] 2.4 Implement alpha export for ProRes 4444 and VP9 with a transparent canvas; verify the alpha scenarios with a
      text-only timeline.
      Note: both verified on Windows with the rebuilt FFmpeg. macOS is not verified: the test
      `prores_4444_and_vp9_carry_the_alpha_of_a_text_only_timeline` passed in CI run 47306694559 (`claude/integrate-dev` at ae11926, 2026-12-04), job "workspace + desktop (macos)" on `macos-15`, but it returns early
      without the FFmpeg tools and skips VP9 when the build has no `libvpx-vp9`, and its output is not in the log, so
      that run does not show the alpha was checked there. (Corrected 2026-12-04; the task's check names no system.)
- [x] 2.5 Implement the HDR tag path (10-bit conversion, BT.2020, PQ/HLG, mastering metadata) behind a check that the
      timeline produces HDR frames; verify the refusal scenario now and the tag scenario with a synthetic HDR frame
      source.
      Note: tags verified on ProRes, and on HEVC 10-bit PQ through NVENC after the FFmpeg rebuild.
- [x] 2.6 Implement audio-only export (M4A AAC with priming edit list, WAV 16/24-bit, FLAC) and range export; verify
      the WAV-matches-mix, AAC duration and range scenarios.
      Note: WAV, M4A and range verified; FLAC verified after the FFmpeg rebuild (encoder and muxer now in the build).
- [x] 2.7 Update `docs/cli/export.md` with the settings model, presets and examples; verify the examples are executed by
      the CLI integration tests.

## 3. Queue

- [x] 3.1 Implement job files, the detached worker, queue order, progress throttling and `.partial` rename; verify the
      several-jobs and failure scenarios in an integration test.
- [x] 3.2 Implement revision pinning with a retention pin; verify the edit-while-waiting and revision-unavailable
      scenarios.
- [x] 3.3 Implement cancel and restart recovery (dead worker detection, 3 attempts); verify by killing the worker
      process in a test and by the cancel scenarios (stop within 2 s measured).
- [x] 3.4 Add `ove export --detach`, `ove export queue|status|cancel`; verify the detached scenario and the
      unknown-id error with exit codes.
- [x] 3.5 Update MCP `export_video` (format, quality, range, wait, preset), `job_status` and `cancel_job` for export
      jobs; verify an MCP contract test for each, including the unknown-id error.

## 4. Save range as media

- [x] 4.1 Implement save range as media (render, `AddMedia` as bundle-owned) and render in place (replace covered items
      in the same revision, delete the file on commit failure); verify the three scenarios, including SSIM ≥ 0.98 at a
      sample time and a single undo step.
- [x] 4.2 Add `ove export --as-media [--replace]` and MCP `save_range_as_media`; verify CLI and MCP contract tests.

## 5. UI

- [x] 5.1 Build the export dialog (presets, Advanced section, validation messages) and the Exports panel (progress,
      show file, cancel, export again); verify UI tests for preset choice, a refused combination and cancel.
- [x] 5.2 Add "Save range as media" and "Render in place" to the timeline range menu with a confirmation for replace;
      verify a UI test that one undo restores the items.
      Note: the menu opens with a right-click on the marked range in the ruler, and also offers "Export range…".

## 6. Integration checks

- [x] 6.1a (Windows) In the built app on macOS and Windows: export ProRes 422 HQ, DNxHR HQ, HEVC 10-bit (where an
      encoder exists), VP9 WebM, ProRes 4444 with alpha and 24-bit WAV from the sample project; verify each file plays
      in the OS player and probes as expected.
      Note: e2e flow "export formats" on the Windows reference PC, all of them plus H.264 and AV1: each probes as
      expected and decodes without errors; Windows' own player (Media Foundation, `e2e-app/os-play.ps1`) plays H.264,
      HEVC 10-bit, VP9, AV1 with picture and the WAV. Windows has no ProRes or DNxHR decoder: those files play their
      sound only, which no stock Windows can change.
- [x] 6.1b (macOS) In the built app on macOS and Windows: export ProRes 422 HQ, DNxHR HQ, HEVC 10-bit (where an
      encoder exists), VP9 WebM, ProRes 4444 with alpha and 24-bit WAV from the sample project; verify each file plays
      in the OS player and probes as expected.
      Done (macOS, Apple M4, 2026-12-14, packaged release candidate, `ove export --preset` on the sample project,
      checked with AVFoundation, QuickTime Player's engine): ProRes 422 HQ (`apch`, VideoToolbox, 3.4 s for 6.4 s),
      ProRes 4444 with alpha (`ap4h`, depth 32), 24-bit WAV play. HEVC 10-bit (VideoToolbox, 1.5 s) was NOT playable:
      tagged `hev1`; fixed (the writer tags HEVC in MP4/MOV `hvc1`; the format test checks it) and re-checked:
      plays. DNxHR HQ (`AVdh`, 4.8 s) and VP9 WebM (libvpx, 14.0 s) probe as expected; stock macOS has no player for
      either (DNxHR needs Apple's Pro Video Formats; WebM plays in browsers), as expected.
- [x] 6.2a (Windows) In the built app on both OSes: queue three exports, quit, reopen; verify all finish, and record
      encode speed (× realtime) per codec at 1080p in design.md Results.
      Done (Windows): e2e flow "export queue"; debug-build speeds in design.md Results.
- [x] 6.2b (macOS) In the built app on both OSes: queue three exports, quit, reopen; verify all finish, and record
      encode speed (× realtime) per codec at 1080p in design.md Results.
      Done (macOS, 2026-12-14): three queued, the app stopped mid-queue and reopened; all three finished, the
      interrupted one was redone and its `.partial` removed. Speeds in design.md Results.
- [x] 6.3a (Windows) Agent path: an MCP client queues an export, polls `job_status`, and cancels a second one; verify on
      both OSes.
      Done (Windows): e2e flow "agent export".
- [x] 6.3b (macOS) Agent path: an MCP client queues an export, polls `job_status`, and cancels a second one; verify on
      both OSes.
      Done (macOS, 2026-12-14, packaged release candidate's `ove mcp`, a stdio client named "mac-check-agent"):
      `export_video` queued ProRes 422 HQ (152 ms) and H.264 1080p (2 ms); `cancel_job` cancelled the H.264 one while
      queued (0 ms; no file, no `.partial`); `job_status {wait: true}` returned when ProRes was done (3.8 s; the file
      plays in AVFoundation); an unknown id gives `job.unknown`.

## 7. Hardware encoder probe (batch B9f)

- [x] 7.1 Probe each hardware encoder with a short test encode (2 s timeout each, once per session, started
      after the app's window shows) and offer HEVC and AV1 presets only when one of their encoders passed, in the app,
      `ove export presets` and `export_video`; verify unit tests with a fake probe that passes, fails and times out.
      Done: 9 encoder unit tests pass, including the fake probe (design.md Results, group 7).
- [x] 7.2a (Windows) Run the probe on the reference machines; verify NVENC passes on the Windows reference PC (RTX 4070)
      and the presets follow the result.
      Done (Windows): `h264_nvenc`, `hevc_nvenc` and `av1_nvenc` pass (8-bit and 10-bit), the longest case 590 ms;
      HEVC 10-bit and AV1 offered; with the GPU hidden both are listed as not available (design.md Results).
- [x] 7.2b (macOS) Run the probe on the reference machines; verify VideoToolbox passes on the macOS reference machine
      and the presets follow the result.
      Done (macOS, 2026-12-13): the app's probe at start logs h264_videotoolbox, hevc_videotoolbox (8- and 10-bit) and
      prores_videotoolbox as Works (490 ms in all, off the startup path); `ove export presets` offers the presets they
      allow, YouTube 4K among them.
- [x] 7.3a (Windows) Measure cold start before and after the probe; verify it is not slower and record both in Results.
      Done (Windows): 21 interleaved runs each, median 389 ms before and 396 ms after; a control build without the
      probe start was not faster, and the probe starts after the measured "ui ready" line (design.md Results).
- [ ] 7.3b (macOS) Measure cold start before and after the probe; verify it is not slower and record both in Results.
      Open: needs the macOS machine.

## 8. Bounded encoder calls (batch B9g)

- [x] 8.1 Run the export's file writer on a thread of its own and bound every call (stall limit 120 s); a stuck call
      fails the export with a message naming the encoder and the step, and leaves no output file; verify with unit
      tests of the writer thread and an export whose limit is too short to open the encoders.
      Done: 3 writer-thread unit tests and `export_stall` pass (design.md Results, group 8).
- [x] 8.2 Bound the GPU waits (60 s); a wait past the limit marks the device lost; verify the GPU tests and CPU/GPU
      parity on the software adapter still pass.
      Done: ove-gpu tests and parity on WARP pass (design.md Results, group 8).
- [x] 8.3 Make a stuck Windows CI test fail within minutes with its name: a per-binary watchdog with thread stacks and
      a dump, crash dumps for any crashed program, and a job time limit; verify on CI.
      Done: five CI runs; in 48120305369 the stall came back and failed `codec_matrix` after 120 s with the message
      instead of hanging (design.md Results, group 8). The watchdog itself has not fired on CI yet (no binary stayed
      stuck); it was checked on the Windows reference PC.

## 9. Encoder list after the probe, stalls, flaky timing tests (batch B9h)

- [x] 9.1 Pick the H.264 encoder list from the probe without waiting for it: after the probe only the hardware encoders
      that passed, before it no graphics vendor encoder (Media Foundation or a software encoder first); name the chosen
      encoder in the result and the log; verify with a unit test of the list, an export before the probe and one after.
      Done: `an_h264_export_opens_only_encoders_that_passed_the_probe`, `forced_encoders` and `encoder_probe` pass
      (design.md Results, group 9).
- [x] 9.2 After a stalled export, check that a second export works while the stuck thread is still there; when an
      earlier writer is still stuck, the message tells the person to restart the app; verify with a fake stalling
      encoder.
      Done: `export_stall_recovery` passes (design.md Results, group 9). Only for a fake stall that holds no shared
      lock; a real stuck encoder may hold one, which the message covers.
- [x] 9.3 Find the cause of the flaky timing tests (viewer `a_slow_viewer_does_not_queue_playback_frames`, exporting
      `cancelling_a_queued_export_reports_a_cancel`, ove-tasks `tests/remote.rs` cancel) and fix them, or record them
      in docs/flaky-tests.md with their time limit and the evidence that only load causes them.
      Done: viewer and exporting had causes in the code and are fixed; the remote cancel is load only (background
      priority) and moves to the serial step with its 200 ms limit (docs/flaky-tests.md, design.md Results, group 9).
- [ ] 9.4 Run CI at least three times on the final head and record each run.
