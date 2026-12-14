# Tasks: fix-render-and-edit-correctness

## 1. Blend modes

- [x] 1.1 Map all 16 schema blend modes plus the legacy `add` in `ove-render` (separable and non-separable
      formulas); verify `every_schema_blend_mode_is_rendered` and `blend_formulas` pass in `cargo test -p ove-render`.
- [x] 1.2 Add a golden render fixture with one layer per blend mode; verify frames by eye, then bless; verify the test
      fails if any mode falls back to Normal.
- [x] 1.3a (Windows) Make the effect golden tests compare with a tolerance (max channel difference ≤ 1) and run them on
      macOS, Windows and Linux; verify `cargo test -p ove-render` passes on all three.
      Done (Windows): implemented; passes on Windows (design.md Results). Linux is no longer a supported platform
      (owner's decision, 2026-12-01).
- [x] 1.3b (macOS) Make the effect golden tests compare with a tolerance (max channel difference ≤ 1) and run them on
      macOS, Windows and Linux; verify `cargo test -p ove-render` passes on all three.
      Open until the CI matrix shows it passing on macOS.
      Done (macOS, 2026-12-13): `cargo test -p ove-render` passes on macOS (229 tests with ove-graphics, the effect
      goldens compared within max channel difference 1). Linux is no longer a target (owner decision 2026-12-01).

## 2. Split and trim

- [x] 2.1 Add `ove-core::retime` (split, start-edge rebase, shared easing) with unit tests for speed, reverse,
      keyframes, caption segments and edge fields; verify `cargo test -p ove-core retime` passes.
- [x] 2.2 Use it in the desktop `split_item` (collision-free right id, unset end-edge fields on the left) and
      `trim_item` (rebase keyframes and captions; reverse-aware `trimmed`); verify the `edits` unit tests, including
      `reverse_trim_moves_the_other_source_edge`, pass in `cargo test -p ove-desktop`.
- [x] 2.3 Property test: for random items (speed 0.25–4, both directions, random keyframes) the split parts give the
      same source time and keyframe value as the original at 200 sampled times; verify it passes 10,000 cases.
- [x] 2.4 UI e2e: split a sped-up clip with a fade in the built app; verify the exported frames either side of the cut
      match an export of the uncut clip (SSIM ≥ 0.99). (Windows built app; the app e2e job runs on Windows and
      Linux, and macOS is covered by 6.1.)

## 3. Export encoders

Note: OpenH264 is left out of the build by owner decision (`OVE_FFMPEG_OPENH264=0`, see docs/owner-checklist.md).
H.264 export uses the operating system's encoder (Media Foundation, VideoToolbox) or a GPU vendor's; `build.sh` still
builds OpenH264 when the variable is unset. Tasks 3.1 and 3.3 were reworded so they no longer require it.

- [x] 3.1a (Windows) Enable NVENC, AMF and QSV encoders (with their MIT headers / dispatcher) in
      `tools/ffmpeg/build.sh`; extend `check-license.sh`; verify the licence check passes and `ffmpeg -encoders` lists
      them on the Windows build machine.
- [x] 3.1b (macOS) Enable the VideoToolbox encoders in `tools/ffmpeg/build.sh`; verify the licence check passes and
      `ffmpeg -encoders` lists them on the macOS build machine. Open: needs the macOS build machine.
      Done (macOS, 2026-12-13): tools/ffmpeg/build.sh enables h264, hevc and prores_videotoolbox; the build check now
      requires all three in `ffmpeg -encoders`; check-license.sh passes.
- [x] 3.2a (Windows) Record the size change in `sizes.txt` and the README; verify the installer stays within 60 MB.
- [x] 3.2b (macOS) Record the size change in `sizes.txt` and the README; verify the installer stays within 60 MB.
      Done (macOS, 2026-12-13): tools/ffmpeg/out/macos-arm64/sizes.txt records 7.7 MB of FFmpeg libraries; the README
      lists the installer sizes; the .dmg is 46.7 MB (budget 60 MB).
- [x] 3.3a (Windows, NVENC) Export with each encoder forced on the Windows test machine and with all GPU vendor
      encoders disabled; verify H.264 output, and no fallback warning from the operating system's H.264 encoder (Media
      Foundation) that export then uses.
- [ ] 3.3b (Windows, AMF and QSV) Export with `h264/hevc/av1_amf` and `h264/hevc/av1_qsv` forced; verify their codec's
      output and no fallback warning. Open: the test PC has an NVIDIA RTX 4070 only; needs a PC with an AMD and one with
      an Intel GPU (`OVE_EXPECT_ENCODERS=h264_amf,hevc_amf cargo test -p ove-render --test forced_encoders`).

## 4. Generation resume

- [x] 4.1 Store the provider's remote handle on the job; resume polling when the handle exists; timeout from first submission;
      domain checks on stored addresses; verify stand-in server tests (one submission on resume, foreign domain refused,
      expired request fails).
- [x] 4.2 Reaping: dead-worker jobs with a handle become resumable (one claim per dead worker) and are restarted by
      the app and by `ove generate status|list`; others fail as before; verify unit tests in `job.rs` and
      `tests/fal_resume.rs`.
- [x] 4.3 Kill the worker mid-job in the built app and in the CLI against a stand-in server; verify the job resumes
      with one submission and fills its placeholder.

## 5. Labels and bookkeeping

- [x] 5.1 Audio panel labels say what the buttons do (already in commit 8b5eb09); verify `Editing.test.tsx` asserts
      them (vitest: 137 passed).
- [x] 5.2 Mark add-ai-generation task 1.2 open for its MCP part, pointing to unify-agent-tool-layer; verify by reading
      the task list.

## 6. Integration

- [ ] 6.1 In the built app on macOS and Windows: render the blend-mode fixture, split and trim a reversed, sped-up,
      keyframed clip, export with the hardware encoder disabled, close the app during a generation and reopen;
      verify each behaves as the spec states and record the results in design.md.
