# Tasks: add-desktop-shell-and-native-preview

## 1. Toolchain, workspace and CI

- [x] 1.1 Install Rust stable via rustup (record exact version in `rust-toolchain.toml`), Node LTS for the UI build, and
      pnpm; verify `cargo --version` and `node --version` match the pinned versions.
- [x] 1.2 Create the Cargo workspace (`crates/ove-media`, `ove-playback`, `ove-gpu`, `ove-bench`, `ove-core` stub) with
      edition 2024, shared lints (`clippy -D warnings`), and `deny.toml` with the allowed licence list; verify
      `cargo build --workspace` and `cargo deny check` pass.
      Verified on Windows (2026-12-03): the workspace builds and its tests pass (final check of batch B8a), and
      `cargo deny check` passes.
- [x] 1.3a (Windows) Add GitHub Actions CI on `macos-15` (arm64) and `windows-2025` (x64): fmt, clippy, tests, cargo-deny, UI
      typecheck/lint/tests, debug app build; verify a PR shows all jobs green on both OSes.
      Verified: CI run 47060640443 (push of 3472308 to `claude/integrate-dev`, 2026-12-03): "core (windows)",
      "workspace + desktop (windows)", "app e2e (windows-2025)" and "deny" are green. A push run, not a pull request.
- [x] 1.3b (macOS) Add GitHub Actions CI on `macos-15` (arm64) and `windows-2025` (x64): fmt, clippy, tests, cargo-deny, UI
      typecheck/lint/tests, debug app build; verify a PR shows all jobs green on both OSes.
      Done (2026-12-14): PR #8 (head f6d4896), run 49123345327: every job green on both OSes, "workspace + desktop
      (macos)" included (the hosted VM's video decode fixed in PR #7: software decode under a hypervisor).
- [x] 1.4a (Windows) Add `tools/ffmpeg` reproducible LGPL build (pinned FFmpeg 9.x source + checksum, minimal configure for the
      formats in specs/media-playback, VideoToolbox / D3D11VA enabled) producing shared libraries for both targets; CI
      fails if configure output contains `--enable-gpl` or a nonfree component; verify `ffmpeg -buildconf` output is
      stored as a CI artefact and the libraries' total size is recorded.
      Verified: CI run 47060640443 stores `tools/ffmpeg/out/windows-x64/buildconf.txt` and `sizes.txt` as the
      `bench-and-ffmpeg-windows` artefact (FFmpeg 9.0.2, `--disable-gpl --disable-nonfree`; 13.1 MB with dav1d and opus).
- [x] 1.4b (macOS) Add `tools/ffmpeg` reproducible LGPL build (pinned FFmpeg 9.x source + checksum, minimal configure for the
      formats in specs/media-playback, VideoToolbox / D3D11VA enabled) producing shared libraries for both targets; CI
      fails if configure output contains `--enable-gpl` or a nonfree component; verify `ffmpeg -buildconf` output is
      stored as a CI artefact and the libraries' total size is recorded.
      Done (macOS, 2026-12-13): tools/ffmpeg/build.sh builds FFmpeg 9.0.2 LGPL for macos-arm64 with VideoToolbox, now
      for macOS 14 (MACOSX_DEPLOYMENT_TARGET) with dav1d, libvpx and opus from pinned sources; check-license.sh passes;
      FFmpeg libraries 7.7 MB (sizes.txt); the release dry run on macos-15 (run 49093615987) built and checked it.

## 2. Media decode core (headless)

- [ ] 2.1 Build the real-media test matrix: list of files (ProRes 422 Proxy/LT/HQ/4444, DNxHR HQ in MXF, H.264 4K60,
      HEVC 10-bit 4:2:0 and 4:2:2, iPhone HEVC HDR VFR, AV1, VP9, audio-only AAC/PCM, a truncated file) with sha256 in
      `tests/media/MANIFEST.json`; files stored outside git (download script); verify the script fetches and checksums
      all files.
      Open (2026-12-04, batch B9c): the synthetic part is made on Windows: the 22-file matrix, and a performance
      tier (`media.py perf`: 60 s 4K60 H.264 and HEVC 10-bit, 4K30 ProRes 422 HQ, 1080p60 DNxHR HQ, and a 1-hour
      long-GOP H.264 file) with sha256 under "performance" in MANIFEST.json (design.md Results, "Media matrix").
      Still missing: real camera footage (Apple ProRes, iPhone HDR VFR, camera MXF) from the owner.
- [x] 2.2 Implement probe (container, streams, duration, frame rate incl. VFR detection, codec/profile, audio layout) in
      `ove-media`; verify with snapshot tests against `ffprobe` output for every matrix file.
- [x] 2.3 Implement software decode with a bounded frame queue and exact seek (keyframe + decode-forward); verify frame
      checksums for 200 random seek targets per matrix file match an `ffmpeg -vf framemd5` reference.
- [x] 2.4a (Windows) Implement hardware decode (VideoToolbox, D3D11VA) with automatic fallback, including mid-stream fallback on
      decoder error (fault-injected in tests); verify the same checksum suite passes on the hardware path where
      supported, and the fallback test resumes at the same frame.
      Verified (2026-12-03): `crates/ove-media/tests/hardware.rs` passes on the RTX 4070 (D3D11VA) in 34 s.
- [x] 2.4b (macOS) Implement hardware decode (VideoToolbox, D3D11VA) with automatic fallback, including mid-stream fallback on
      decoder error (fault-injected in tests); verify the same checksum suite passes on the hardware path where
      supported, and the fallback test resumes at the same frame.
      Done (macOS, 2026-12-13): `OVE_REQUIRE_HW=1 cargo test -p ove-media --test hardware`: 12 matrix files decode
      through VideoToolbox, bit-exact with software except ProRes 422 (decoder rounding, at most 4 ten-bit steps);
      seeks and the mid-stream fallback pass. ProRes 4444 is kept in software (VideoToolbox chroma is wrong for it).
      See design.md Results.
- [x] 2.5 Implement audio decode + resample to the device format; verify sample-accurate output against an ffmpeg
      reference (PCM diff ≤ 1 LSB after resampling) for each audio codec in the matrix.

## 3. Playback engine and benchmark (headless)

- [x] 3.1 Implement the clock (audio-master / system fallback), scheduler, frame dropping and transport state machine
      (play, pause, step, shuttle −2×…2×, loop, seek) in `ove-playback`; verify with unit tests on a simulated clock
      covering every transport transition and late-frame dropping.
- [x] 3.2a (Windows) Implement audio output with device-change handling (cpal); verify on both OSes by switching output devices
      during playback (manual test recorded in Results) and with a test for the no-device fallback.
      Done (2026-12-03): the default output device switched during playback by a script (app e2e flow "audio
      device"); playback moved to the new device in 802–814 ms and kept playing; no-device tests pass (design.md
      Results, "Batch B8b checks").
- [ ] 3.2b (macOS) Implement audio output with device-change handling (cpal); verify on both OSes by switching output devices
      during playback (manual test recorded in Results) and with a test for the no-device fallback.
- [x] 3.3a (Windows) Implement `ove-bench` (headless playback + 100 random seeks, JSON metrics: decode path, presented/dropped
      frames, A/V offset stats, seek p50/p95, peak memory); verify it runs on every matrix file on both CI OSes and
      writes valid JSON against a checked-in schema.
      Verified (2026-12-03): `every_matrix_file_reports_or_is_refused` runs `ove-bench` on all 22 matrix files:
      17 reports are valid against `schema.json`, 5 files are refused (audio only, no `moov`). The CI step wrote empty
      files (`cargo run -p ove-bench` could not choose a binary); `default-run` fixes it from the next CI run.
- [x] 3.3b (macOS) Implement `ove-bench` (headless playback + 100 random seeks, JSON metrics: decode path, presented/dropped
      frames, A/V offset stats, seek p50/p95, peak memory); verify it runs on every matrix file on both CI OSes and
      writes valid JSON against a checked-in schema.
      Done (macOS, 2026-12-13): `cargo test -p ove-bench --test bench` passes on macOS (every matrix file reports or is
      refused, valid JSON).

## 4. Desktop shell and bridge

- [x] 4.1a (Windows) Scaffold the Tauri 2 app with React 19 + TypeScript + Vite UI; dark window, macOS hidden-inset title bar,
      window state persistence with off-screen clamping, 1024×640 minimum; verify the first-launch and
      disconnected-display scenarios manually on both OSes (record in Results).
      Verified by hand (2026-12-03); results in design.md, Results (Windows 11, owner's machine).
- [ ] 4.1b (macOS) Scaffold the Tauri 2 app with React 19 + TypeScript + Vite UI; dark window, macOS hidden-inset title bar,
      window state persistence with off-screen clamping, 1024×640 minimum; verify the first-launch and
      disconnected-display scenarios manually on both OSes (record in Results).
- [x] 4.2 Add the typed bridge (types generated from Rust, committed bindings, CI diff check) with `AppError{code,
      message}`; verify a test command's error reaches the UI as a structured error and the contract-drift check fails
      a deliberately stale binding.
- [x] 4.3a (Windows) Add single instance, "Open with", drag-and-drop onto window and Dock/taskbar routing; verify each scenario in
      specs/desktop-shell on both OSes.
      Verified (2026-12-03): single instance, "Open with" (a path on the command line) and a second launch
      routed to the running app, by hand; window drop by the app e2e "media" flow. Results in design.md, Results (Windows 11, owner's machine).
- [ ] 4.3b (macOS) Add single instance, "Open with", drag-and-drop onto window and Dock/taskbar routing; verify each scenario in
      specs/desktop-shell on both OSes.
- [x] 4.4 Add rotating logs (startup line with OS, GPU adapter, decode capabilities) and panic containment at worker
      boundaries; verify a forced worker panic shows an error and the window stays usable, and the log contains the
      backtrace.
      Verified on Windows (2026-12-03): the `ove-desktop` worker panic tests and the app e2e flow "resilience: a
      forced panic" (error shown, app usable, backtrace in the log).
- [x] 4.5a (Windows) Measure cold start to interactive UI; verify ≤ 1.5 s on both reference machines (record in Results).
      Verified: cold start in design.md, Results (Windows 11, owner's machine) (2026-11-28 and batch B8a).
- [x] 4.5b (macOS) Measure cold start to interactive UI; verify ≤ 1.5 s on both reference machines (record in Results).
      Done (macOS, 2026-12-13): release app, process start to `ui ready`, `tools/cold-start.py`, 7 runs after a
      warm-up: median 590 ms (460-905 ms) on an Apple M4. The macOS reference machine is this M4 (no older Mac was
      available).

## 5. Native viewer (R1 gate)

- [x] 5.1 Implement `ove-gpu`: device creation, surface management, NV12/P010/RGBA frame upload (zero-copy import where
      available), letterboxed viewer render, device-loss recovery; verify with a golden-image test of a rendered
      frame and a forced device-removal test on Windows.
      Verified on Windows (2026-12-03): `ove-gpu` golden frames (NV12, P010, RGBA), `recovers_from_device_loss` and
      `device_loss_while_rendering_continues_on_the_cpu` on the RTX 4070 (D3D12).
- [x] 5.2a (Windows) Implement viewer layering candidate 1 (under + transparent web view) on macOS and Windows with rect/scale sync
      from the UI; verify all placement scenarios (resize, display/scale change, fullscreen, menu over viewer) with
      screenshot-based UI tests on both OSes.
      Open: candidate 1 starts on Windows (`OVE_VIEWER_LAYERING=below` logs "native viewer surface attached"),
      but its picture was not checked on this machine (a screen capture shows whatever window is in front, and this
      PC is shared). Recorded earlier on Windows Server 2025: WebView2's transparent background does not reveal the
      child window below it. See the gate record (6.3a).
      Done (2026-12-04, Windows 11, batch B9c): screen-capture check (e2e "viewer layering" with
      `OVE_VIEWER_LAYERING=below`): candidate 1 fails. The viewer rectangle shows the windows behind the app, not the
      picture; WebView2's transparent background makes the window see-through there. The other placement scenarios
      are moot for it; candidate 3 is the Windows layering (5.3a). design.md Results, "Layering candidates on
      Windows 11".
- [ ] 5.2b (macOS) Implement viewer layering candidate 1 (under + transparent web view) on macOS and Windows with rect/scale sync
      from the UI; verify all placement scenarios (resize, display/scale change, fullscreen, menu over viewer) with
      screenshot-based UI tests on both OSes.
- [x] 5.3a (Windows) If candidate 1 fails any placement or performance scenario on an OS, implement candidate 2, then candidate
      3, for that OS behind the same viewer interface; verify the same tests. Record each candidate's results.
      Open: Windows uses candidate 3 (frame streaming) by default, and the app e2e viewer and layout flows pass
      with it (again 2026-12-03, batch B8b). Candidate 2 starts (`above`) but has no popup layer, so menus over the
      viewer would be hidden; its placement scenarios, and candidate 1's, were not measured on this machine, so
      "record each candidate's results" is not met.
      Done (2026-12-04, Windows 11, batch B9c): each candidate's results recorded with screen captures (design.md
      Results, "Layering candidates on Windows 11"): candidate 1 shows no picture; candidate 2 shows the picture
      but covers a menu opened over the viewer; candidate 3 (streaming, the Windows default) shows the picture and
      the menu, passes the layout, workspace and viewer e2e flows (resize, maximise, splitter, full screen, overlay
      0.00 px), and follows a scale change to 1.25 and back. The scale change is emulated in the page (one display
      here), not a move to a second display.
- [ ] 5.3b (macOS) If candidate 1 fails any placement or performance scenario on an OS, implement candidate 2, then candidate
      3, for that OS behind the same viewer interface; verify the same tests. Record each candidate's results.
- [x] 5.4a (Windows) Wire playback into the viewer with transport UI (buttons, J/K/L, arrow-key step, Home/End, scrub bar,
      timecode entry, loop) and the diagnostics overlay; verify every media-playback transport scenario in the built app
      on both OSes.
      Open: the app e2e flow "transport" (2026-12-03) checks step, Home/End, J/K/L, play/pause, timecode entry,
      loop and scrub (a looping bug was fixed); the frame-accurate seek by checksum and a variable-frame-rate file are
      not checked in the built app (design.md Results, "Batch B8b checks").
      Done (2026-12-04, batch B9c): e2e "transport frames" (debug and release): 20 of 20 seeks on a long-GOP file
      and 20 of 20 on a variable-frame-rate file show the frame whose interval holds the time, identified by a code
      in each frame and checked against FFmpeg's reference decode; ten steps land ten frames on; 3 s of VFR
      playback drops 0 with a mean A/V offset of 1.1–1.4 ms. The "transport" flow passed again (design.md
      Results, "Layering candidates on Windows 11 and the remaining transport checks").
- [ ] 5.4b (macOS) Wire playback into the viewer with transport UI (buttons, J/K/L, arrow-key step, Home/End, scrub bar,
      timecode entry, loop) and the diagnostics overlay; verify every media-playback transport scenario in the built app
      on both OSes.

## 6. Gate evaluation (integration)

- [ ] 6.1a (Windows) Run `ove-bench` and in-app playback for the full matrix on the macOS and Windows reference machines, with the
      UI idle and with a panel animating; record all numbers in design.md Results and compare to the
      media-playback performance requirement.
      Open: the `ove-bench` numbers for the full matrix and in-app 4K playback are in design.md, Results (Windows 11, owner's machine);
      in-app playback of the full matrix, idle and with a panel animating, was measured on the release build
      (2026-12-03, design.md "In-app playback of the matrix"): no 60 s files of the required formats exist (2.1).
      The two variable-frame-rate files dropped 7–15 frames in 3 s from a coarse engine tick; fixed 2026-12-04, every
      matrix file now drops 0 in the release app (design.md "VFR drops: cause and fix").
- [ ] 6.1b (macOS) Run `ove-bench` and in-app playback for the full matrix on the macOS and Windows reference machines, with the
      UI idle and with a panel animating; record all numbers in design.md Results and compare to the
      media-playback performance requirement.
- [x] 6.2a (Windows) Measure the release build installer size and idle RAM with one file open on both OSes; record in
      Results. Windows half: measured on the reference PC 2026-12-03 (design.md Results, "Idle memory budget");
      checked in CI by `tools/idle-memory.py` (release workflow, real-Windows job).
- [x] 6.2b (macOS) Measure the release build installer size and idle RAM with one file open on both OSes; record in
      Results.
      Done (macOS, 2026-12-13): installer OpenVideoEditor_0.1.0_aarch64.dmg 46.7 MB (budget 60 MB); idle footprint with
      one project open, measured with `tools/idle-memory.py`: 142 MB app + 108 MB WebKit with a 320x180 clip, 364 MB
      app + 112 MB WebKit with a 4K clip after 15 s (260 MB after 40 s). Numbers in design.md Results.
- [ ] 6.3a (Windows) Write the gate decision in design.md (chosen layering per OS, unmet targets, follow-ups) and present it to the
      owner for sign-off before changes 5–7 start.
      Awaiting owner sign-off (2026-12-03): the gate decision record for Windows is written in design.md ("Gate
      decision (task 6.3a)") and was presented in the batch B8a report; the owner has not signed it off yet, so the
      task stays open until they do.
- [ ] 6.3b (macOS) Write the gate decision in design.md (chosen layering per OS, unmet targets, follow-ups) and present it to the
      owner for sign-off before changes 5–7 start.
- [ ] 6.4 Memory follow-up (2026-12-07, from the region breakdown in design.md "Committed memory by region after the
      200-files flow"): on the CI runner mimalloc keeps 464 MB committed for 13 MB of live Rust heap after the
      200-files flow (117 MB here). Find which threads leave freed pages behind (344 thread stacks on the runner) and
      reduce it (for example fewer short-lived threads in the derived-data and protocol paths, or mimalloc v3's
      purging); verify with `debug_memory_regions` on the runner.
- [ ] 6.5 Memory follow-up (2026-12-07): on the CI runner the native heaps hold 187 to 195 MB after the 200-files flow
      (about 21 MB here). Attribute them (FFmpeg decoders of the derived-data tasks, WebView2's host side) and reduce
      what is retained; verify with `debug_memory_regions` on the runner.

