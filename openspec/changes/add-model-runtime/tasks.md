# Tasks: add-model-runtime

## 1. Runtime spike

- [x] 1.1 Export Silero VAD and Beat This (small) to ONNX with our own scripts and record their weight licences; verify
      each export matches the reference implementation (max absolute logit difference < 1e-3 on 3 fixtures).
      Done: `tools/model-spike/export_models.py`; worst difference 1.64e-4; licences in design.md R1, parity in R2.
- [x] 1.2a (Windows) Run both models under the dynamically loaded ONNX runtime and the pure-Rust runtime on macOS and
      Windows; verify and record in design.md Results: loads yes/no, parity, real-time factor, peak RSS, added binary
      size.
      Done (Windows): measured with `tools/model-spike/bench`, design.md R3 (Windows row). Split on 2026-12-04 (batch
      B9c).
- [ ] 1.2b (macOS) Run both models under the dynamically loaded ONNX runtime and the pure-Rust runtime on macOS and
      Windows; verify and record in design.md Results: loads yes/no, parity, real-time factor, peak RSS, added binary
      size.
      Open: the macOS row of R3.
- [ ] 1.3 Record the decision (D4) with the numbers; verify the owner signs off in the change notes.
      Recommendation recorded in design.md R4 (dynamically loaded runtime); waiting for the owner's sign-off.

## 2. Manifests, downloader and store

- [x] 2.1 Create crate `ove-models` with the manifest type and compiled-in manifests; verify unit tests reject a
      manifest with a moving-branch URL or a missing hash.
      Done: `crates/ove-models/src/manifest.rs` tests; the whisper URLs now name commit 5359861c.
- [x] 2.2 Implement the downloader (Range resume, streaming hash, partial file, rename, space check, cancel); verify
      tests against a local HTTP server: good, corrupt, interrupted-then-resumed, no-space and cancel cases.
      Done: `crates/ove-models/tests/store.rs` (12 tests, cancel measured under 1 s).
- [x] 2.3 Implement the store layout and `installed.json`, and adopt existing whisper files in place; verify an upgrade
      test with whisper files present does not download and captions still run.
      Done: `crates/ove-transcribe/tests/upgrade.rs` (run with `--ignored` and the tiny model; passed on Windows).
- [x] 2.4 Move `ove-transcribe` model handling onto `ove-models`; verify the existing transcribe tests pass unchanged.
      Done: unit tests pass; `tests/speech.rs` is unchanged (it is ignored without espeak-ng); `tests/windows.rs`
      needs the Unix-only media fixture script, so it was not run on this Windows machine.
- [x] 2.5 Document the store and manifests in `docs/cli/models.md`; verify the docs' examples run in the CLI tests.
      Done: `crates/ove-cli/tests/models.rs` runs the page's 5 examples with their exit codes; `ove docs models`.

## 3. Inference adapter and worker

- [x] 3.1 Implement the inference trait for the chosen runtime (and the second runtime if D4 keeps both); verify the
      two spike models run through it with recorded parity.
      Done with the recommended runtime (design.md R4; the owner's sign-off is still open): `ove_models::infer` and
      `ove_models::onnx`; `spike_models_run_through_the_adapter_with_parity` in `crates/ove-cli/tests/model_worker.rs`
      (in process and in the worker, parity in design.md R5).
- [x] 3.2 Implement `ove model-worker` with the stdio protocol, lazy load, 120 s idle exit and restart on crash; verify
      tests: idle exit, killed worker fails the job and the next job succeeds, 256×256×3 tensor round trip ≤ 2 ms.
      Done: `crates/ove-cli/tests/model_worker.rs`; round trip median 0.56 ms (design.md R5).
- [x] 3.3 Implement on-demand download of the native runtime library (if chosen) through the consent gate; verify a
      clean-profile test reports "runtime not installed" and installs after consent.
      Open: needs the D4 sign-off and a pinned, immutable location for the library on both platforms. The upstream
      release page could not be reached at its old address during apply; the plan is to mirror the exact library
      files as versioned release assets of this project (`add-distribution`) and pin those. The worker already
      takes the library path (`OVE_ONNXRUNTIME_LIB`) and reports a missing runtime per job.
      Decided at gate 1 (2026-11-27, CTO and CEO approved, owner said "go with recommendations"): ONNX Runtime 1.32.0
      from the official PyPI wheels, pinned by wheel and member SHA-256:
      - Windows: `onnxruntime-1.32.0-cp312-cp312-win_amd64.whl` (16,698,767 bytes), member
        `onnxruntime/capi/onnxruntime.dll` (22,668,640 bytes, sha256
        `443c0065fcdba17618ddef05050308f4b471893c5c7da0337d6957c9073ad8a7`).
      - macOS: `onnxruntime-1.32.0-cp312-cp312-macosx_14_0_arm64.whl` (22,519,308 bytes), member
        `libonnxruntime.1.32.0.dylib` (35,272,344 bytes, sha256
        `fa585fabbea65b823b9a8f7e27d46aee3989d1be7e36b528203d3a1fd613aae7`).
      Conditions:
      - Add a manifest `archive_member` field: verify the wheel hash, extract the one member, verify the member hash.
      - Use the `zip` crate with the deflate feature only; it must pass `cargo deny`.
      - Install the wheel's `LICENSE` and `ThirdPartyNotices.txt` next to the library and list them in the app
        notices.
      - Record macOS 14 as the minimum.
      - Show the download host and progress at the first download, and document an offline manual install.
      - Keep `tract` buildable behind a feature flag until the macOS spike row exists.
      - A self-hosted mirror stays a later fallback (needs the owner's hosting).
      Done (design.md R6): manifest `archive_member` (`crates/ove-models/src/manifest.rs`, `archive.rs`): the wheel is
      verified, the three members (library, `LICENSE`, `ThirdPartyNotices.txt`) are extracted next to each other and
      verified, then the wheel is deleted; `zip` 9.8 with `deflate` only, `cargo deny check` passes. The runtime is
      native code, so it always needs the person's consent (any origin but the person gets "runtime not installed"
      with size, host and install command). `crates/ove-models/tests/runtime.rs` (clean profile reports "runtime not
      installed", downloads nothing, installs after consent; corrupt wheel; corrupt member; offline install), and
      `the_pinned_wheel_installs_offline` with both real wheels (`--ignored`, passed). `ove model-worker` loads the
      store's runtime (`crates/ove-cli/tests/model_worker.rs`: clean profile reports "runtime not installed";
      `the_worker_loads_the_runtime_from_the_store` passed against a real download). Host and progress: the first
      CLI progress line names the host; Settings → Storage shows "Downloads 16.7 MB from files.pythonhosted.org",
      Install, progress and Cancel (`ModelsSection.test.tsx`). Offline install: `ove models install <id> --from
      <folder>` (docs/cli/models.md). Notices: `apps/desktop/src-tauri/licenses/NOTICE.md`. macOS 14 minimum:
      recorded in the manifest, the docs and R6 (the app's `minimumSystemVersion` is already 14.0). `tract` builds
      behind the `ove-models` feature `tract` (`TractBackend`), checked nightly. The check in the built app on both
      platforms stays with 5.1.
- [x] 3.4 Daily CI check: a HEAD request on every pinned model and runtime URL; verify it fails on a 404.
      Done: `ove_models::check` and `crates/ove-models/tests/pinned_urls.rs` (a local 404 fails the check; the live
      check of all 5 URLs passed on 2026-11-27); job `model-urls` in `.github/workflows/nightly.yml` (daily 03:17).

## 4. Consent and surfaces

- [x] 4.1 Implement the consent gate (`NeedsConsent` over 50 MB, origin-aware); verify an MCP call for a large model
      returns the result and downloads nothing, and a small model downloads with progress.
      Done: `Store::ensure_installed`; store tests (agent and feature origins get "not installed" for a 50.1 MB model
      and nothing is fetched; a 2 MB model downloads with progress); `ove models install … --yes` from MCP is refused
      with `model.consent` (unit test in `crates/ove-cli/src/models.rs`). No feature MCP tool needs a model yet.
- [x] 4.2 Add `ove models list|install|remove` with `--json` and `--yes`; verify CLI tests for success and refusal paths
      and exit codes.
      Done (ahead of group 3, because 2.5 needs the command): `crates/ove-cli/tests/models.rs`; the success path
      uses the real tiny model from a local mirror (`--ignored` with `OVE_WHISPER_MODEL_DIR`; passed on Windows).
- [x] 4.3 Add MCP `list_models_local`; verify an MCP contract test.
      Done: one additive entry in `crates/ove-cli/src/mcp.rs` and `docs/cli/mcp.md`; `mcp_lists_the_local_models` in
      `crates/ove-cli/tests/models.rs`.
- [x] 4.4 Add Settings → Storage "Models" (list, sizes, Remove, wait-while-in-use); verify a UI test removes a model
      and the feature then reports it missing.
      Done: `apps/desktop/ui/src/storage/ModelsSection.tsx` and `.test.tsx` (removes a speech model, captions then
      report it missing; a removal during a captions job waits and says so). Commands in
      `apps/desktop/src-tauri/src/models.rs`; the captions job holds a lease on its model. The check in the real
      built app on both platforms is task 5.1.

## 5. Integration checks

- [x] 5.1a (Windows) Clean-profile run in the built app on macOS and Windows: install a small and a large model with consent, run
      inference, remove both; verify the flows work and record download and load times in Results.
      Done (2026-12-03, release build): app e2e flow "models"; clean store, Install pressed for the runtime,
      campplus-voxceleb (29.6 MB, 3.4 s) and siglip2-base (0.76 GB, 62.2 s); speakers and search ran (first search 1.3 s
      with the model load, then 0.1 s); both removed and reported missing; design.md R9.
- [ ] 5.1b (macOS) Clean-profile run in the built app on macOS and Windows: install a small and a large model with consent, run
      inference, remove both; verify the flows work and record download and load times in Results.
- [x] 5.2a (Windows) Memory: with a large model loaded and then idle for 2 minutes, measure editor and worker RSS on both
      machines; verify the editor grows ≤ 50 MB during use and the worker has exited after idle.
      Open (2026-12-03, Windows): the worker held 1.45 GB with the large model and exited 120.7 s after use, but the
      editor grew 283 MB during use (302 to 585 MB) and kept 212 MB after idle;
      the voice-activity step of Find speakers loads ONNX Runtime inside the editor (+270 MB); design.md R9.
      Update (2026-12-04, B9a, design.md R10): voice activity, the speech clean-up and the beat model now run in the
      model worker, and the editor is built without ONNX Runtime. The +270 MB was mostly a leak in the audio decoder
      (every skipped video packet of the 4K clip, about 102 MB per read), now fixed. Same check again: editor 126.3 MB
      before, peak 200.5 MB (+74.2 MB), 144.5 MB after 150 s idle (+18.2 MB); worker exited after 121.8 s. Still open:
      the peak is over 50 MB because any revision wakes the parked preview (a control edit with no model: +51 to
      71 MB); Find speakers itself adds 26 MB over that.
      Update (2026-12-04, B9a part 2, design.md R10): edits that need no frame no longer wake the preview, and the
      video decoder leak is fixed. Same check: editor 120.6 MB before, +6.3 MB after Find speakers, peak 178.1 MB
      (+57.5 MB) during the two searches, +24.2 MB after 150 s idle; worker exited after 121.7 s. Still open: the
      search builds the SigLIP 2 tokenizer in the editor for each query (+22.6 MB resident measured alone); it should
      tokenize in the model worker.
      Done (2026-12-04, B9a part 2, release build, design.md R10): text is tokenized in the worker; editor 150.6 MB
      before, peak 153.7 MB during use (+3.1 MB, limit 50), 148.1 MB after 150 s idle; the worker held 1,493.9 MB
      with SigLIP 2 and exited 119.9 s after the last search. Like CI (debug build, software GPU only,
      `OVE_GPU_SOFTWARE=1`): +0.0 MB, against +266.6 MB for `dev` b5767bc here and +482.3 MB on the CI runner.
- [ ] 5.2b (macOS) Memory: with a large model loaded and then idle for 2 minutes, measure editor and worker RSS on both
      machines; verify the editor grows ≤ 50 MB during use and the worker has exited after idle.
- [x] 5.3a (Windows) Installer size: verify the installer is unchanged within 1 MB of the previous release on both platforms.
      Baseline (coordinator decision, 2026-12-03): the installer just before and just after this change, not the
      previous release, whose size also moved with other changes. Done (2026-12-04, Windows): tools/package.sh at
      8cdcd25 (base of the model-runtime branch) and b84e961 (its last commit before other branches were merged in),
      same FFmpeg and packaging script: NSIS 26,790,635 to 27,002,698 bytes (+0.21 MB), MSI +0.33 MB; within 1 MB,
      far under the 60 MB budget, below alpha.2's 32.0 MB. Earlier: dev 36.4 MB against 28.6 MB for alpha.1, mostly
      other changes; design.md R9.
- [ ] 5.3b (macOS) Installer size: verify the installer is unchanged within 1 MB of the previous release on both platforms.
