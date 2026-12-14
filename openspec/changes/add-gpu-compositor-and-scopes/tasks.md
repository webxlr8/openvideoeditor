# Tasks: add-gpu-compositor-and-scopes

## 1. Numeric colour readout (CPU, ships first)

- [x] 1.1 Implement `ove-analyze::color_stats` with the full metric set, zones, CIELAB balance and skin-line deviation;
      verify unit tests on synthetic frames with known values (grey ramp, colour bars, warm and cool casts).
- [x] 1.2 Add `ove color inspect` with `--at`, `--item`, `--isolate`, `--reference`, `--json`, measuring through the
      compositor at the exact frame; verify byte-identical repeat output and the exit-code-1 cases in CLI tests.
- [x] 1.3 Add reference gap and `suggestedOps` built from `fit_match` with a strength cap; register MCP
      `inspect_color`; document both in `docs/cli/`; verify the docs examples run in the integration tests.
- [x] 1.4 Mock-agent loop test; verify a warm-shifted shot reaches mean CIEDE2000 < 2 against the reference within
      3 iterations.

## 2. Backend trait and parity harness

- [x] 2.1 Introduce the backend trait in `ove-render` and wrap the current CPU code as the CPU backend; verify all
      existing renderer tests and the export golden test pass unchanged.
- [x] 2.2 Build the tolerance parity harness (charts plus 3 reference frames, max, mean and CIEDE2000 p99) and replace
      the old effect comparison; verify the harness runs on macOS and Windows CI (Linux is not a platform).
      Both: CI run 47060640443, step "GPU parity (software adapter)": `windows-2025` on WARP and `macos-15` on its
      Metal device, 116 cases each, worst max 1/255 (design.md Results, "2.2 and 2.3 closed").
- [x] 2.3 Add a WARP GPU job to Windows CI (macOS runners use their Metal device) and design a nightly real-GPU job
      that records timings (it runs once the owner names runners with a hardware GPU; no self-hosted runner is added
      here); verify a deliberately wrong shader fails the parity job and names the case, on CI and locally with WARP.

## 3. GPU compositor core

- [x] 3.1 Layer draw (affine, crop, corner radius, opacity), all 16 blend modes, grade lattice as a 3D texture with
      tetrahedral lookup, and LUT stages; verify parity for every blend mode and for the 9 LUT presets.
- [x] 3.2 CPU fallback per layer for effects without a GPU version (readback, CPU effect, upload); verify a project
      using every effect renders on the GPU backend with parity.
- [x] 3.3 Startup self-test, backend selection, Settings toggle, `ove render --backend`, diagnostics overlay reason,
      device-loss fallback; verify by tests that force self-test failure and simulate device loss.

## 4. Effects, transitions and alpha

- [x] 4.1 Change the per-pixel effect contract to RGBA; verify every existing effect keeps input alpha (test on a
      semi-transparent layer).
- [x] 4.2 Keyframable effect parameters using the shared keyframe evaluator, with an apply diagnostic for unknown
      parameters; verify the animated blur scenario and the refusal scenario.
- [x] 4.3 Port separable blurs, then the 24 transitions, then the remaining per-pixel effects, then distortion effects
      to WGSL with the shared integer noise hash; verify parity for each one as it lands.
      Done: all 42 effects (the 41 of the catalogue and the chroma key) and the four transition masks are native;
      every transition (motion, mask, post effect) runs on the GPU with no CPU fallback. Parity per effect, at its
      defaults and with moved parameters, on the RTX 4070 and on WARP: design.md Results, Group 4.
- [ ] 4.4a (Windows) Raise timeline preview to 1080p when the GPU backend is active; verify 0 dropped frames over 60 s
      for the four-layer project on the reference machines and record numbers in Results.
      Status (open): needs the Windows reference laptop (Intel Iris Xe). On the worker PC (RTX 4070, a proxy) the gate
      now passes: 0 of 1,811 frames dropped over 61 s in the built app (e2e), 0 of 1,804 in each of two 60 s runs of
      the release build, whole frame 11.2-11.4 ms median and 20.7-20.9 ms p95 (design.md Results, "Preview and export
      performance").
- [ ] 4.4b (macOS) Raise timeline preview to 1080p when the GPU backend is active; verify 0 dropped frames over 60 s
      for the four-layer project on the reference machines and record numbers in Results.

## 5. Chroma key

- [x] 5.1 Implement `chroma-key` (CbCr distance scaled by luma, spill suppression, choke, matte levels, edge blur,
      matte view) on CPU and GPU; verify against green and blue test plates with ground-truth mattes (SAD target,
      edge spill < 0.02, interior CIEDE2000 < 1). No CC0 or public-domain plate set with ground-truth mattes was
      found, so synthetic plates with exact mattes stand in (recorded in design.md Results, Group 5).
- [x] 5.2 Viewer sampler for point and rectangle sampling before grading, one revision per sample, outside-layer
      feedback; add `look --view matte`; verify UI tests and the agent matte-view scenario.
- [x] 5.3 Document the effect and its parameters in `docs/spec/presets.md` and `ove docs`; verify the docs list matches
      the effect registry in a test.

## 6. Visual scopes

- [x] 6.1 Implement waveform, parade and vectorscope binning on CPU and as a GPU compute pass, reading the playback
      frame; verify the colour-bars scenario and cost ≤ 2 ms GPU or ≤ 6 ms CPU per 540p frame.
- [x] 6.2 Stream binned u8 arrays to the UI at up to 15 Hz and draw them in the colour panel; verify the paused-update
      scenario in a UI test.
- [x] 6.3 Add `ove look --scope`; verify the vectorscope image and unknown-scope scenarios in CLI tests.

## 7. Integration checks

- [x] 7.1a (Windows) Built app on macOS and Windows: play a 4-layer 1080p project with grade and effects, key a
      green-screen clip with the sampler, read scopes; verify no dropped frames and record numbers in design.md Results.
      Done (batch B-PERF): app e2e flow "gpu compositor" in the built app on Windows: the key colour sampled as one
      revision, 61.1 s played with 1,811 frames presented and 0 dropped, the waveform and vectorscope updating (design.md
      Results, "Preview and export performance").
- [ ] 7.1b (macOS) Built app on macOS and Windows: play a 4-layer 1080p project with grade and effects, key a
      green-screen clip with the sampler, read scopes; verify no dropped frames and record numbers in design.md Results.
- [ ] 7.2a (Windows) Export 4K on both reference machines with each backend; verify GPU export ≥ 1.5× realtime and the
      CPU and GPU files match within the parity tolerance.
      Status (open): needs the reference machines. On the worker PC (a proxy) the release `ove export` takes 5.81-6.26 s
      for 10 s at 2160 lines on the GPU (1.60-1.72× realtime) and 124 s on the CPU, SSIM 0.99595 between the files
      (design.md Results, "Preview and export performance").
- [ ] 7.2b (macOS) Export 4K on both reference machines with each backend; verify GPU export ≥ 1.5× realtime and the
      CPU and GPU files match within the parity tolerance.
      Open (macOS, 2026-12-13): on the M4, `cargo test --release -p ove-gpu --test perf_budget -- --ignored` exports
      the four-layer 10 s timeline at 2160 lines in 12.33 s on the GPU (0.81x real time; budget 6.7 s) and 164.32 s on
      the CPU, both through h264_videotoolbox; GPU preview at 1080p median 25.3 ms (budget 16), p95 32.6 ms. A one-clip
      4K timeline exports at 1.8x real time on the GPU, the CPU and GPU files at SSIM 0.998. The GPU path is too slow
      on this integrated GPU for the four-layer budget.
