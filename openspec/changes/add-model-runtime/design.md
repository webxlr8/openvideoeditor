# Design: add-model-runtime

## Context

See proposal.md (Why). Whisper already has a downloader with SHA pins, partial files, a cancel flag and an environment
override (`crates/ove-transcribe/src/models.rs`); this change generalises it. Requirements: specs/model-runtime.
Quality targets from docs/03-architecture-plan.md: installer ≤ 60 MB, idle RAM ≤ 250 MB.

## Goals / Non-Goals

**Goals:**
- One way to install, verify and remove every local model on both platforms.
- An inference path chosen by measurement, not by preference.
- No growth of the installer and no growth of idle memory.

**Non-Goals:**
- Choosing feature models (each feature change pins its own manifest).
- GPU acceleration as a requirement (it is an optimisation measured per feature).

## Decisions

### D1. Manifest format
A model is a manifest: id, version, purpose, licence, files `[{name, url, sha256, bytes}]`, runtime kind and
in-process flag. URLs point at an immutable revision (a commit or a versioned release asset), never a moving branch.
Manifests are compiled into the binary; an environment variable overrides the base URL for tests and offline mirrors.
Alternatives: a remote manifest index (needs signing and hosting, and adds a network call at start); per-feature
ad-hoc constants (what we have now; drifts).

### D2. Downloader
HTTP GET with `Range` resume into `<name>.part`, streaming SHA-256, rename on match, delete on mismatch. A free-space
check (size + 10 %) runs first. One download per model at a time; a cancel token is checked every chunk. Progress is
reported as bytes and percent. Uses the HTTP client and TLS verifier already in the workspace.
Alternatives: a download library with its own TLS stack (second TLS stack, larger binary); no resume (a 450 MB file on
a weak connection would rarely finish).

### D3. Store location and layout
`<app data>/models/<id>/<version>/<files>` plus `installed.json` (id, version, hashes, installed-at). Models are shared
by all projects. Whisper files are adopted in place: on first start the store hashes existing whisper files and records
them, so nothing downloads again.
Alternative: models inside each project bundle (duplicates large files per project).

### D4. Inference runtime: decided by a spike
Candidates:
- A dynamically loaded ONNX runtime (MIT), with the native library downloaded on first use like a model (about
  15–20 MB per platform). Broad operator coverage; optional hardware execution providers.
- A pure-Rust ONNX runtime (MIT/Apache-2.0). No native library and no download, but narrower operator coverage and CPU
  only.
The spike runs Silero VAD and Beat This (small variant) on both platforms and measures: operator support (does it load
and run), output parity with the reference implementation, real-time factor, peak memory and added binary size. The
default is the dynamically loaded runtime if it passes and the pure-Rust runtime fails any model; otherwise the
pure-Rust runtime wins on size. The result and numbers go in Results. A feature may still use the other runtime when a
crate it depends on brings it in (for example the denoiser), but only through the adapter in D5.
Alternatives considered and rejected without a spike: a statically linked ONNX runtime in the installer (15–20 MB per
platform breaks the size budget); platform-only runtimes (Core ML, DirectML-only) (no shared code path, no CPU parity).

### D5. Adapter and worker protocol
`ove-models` exposes one trait: load a model by manifest id, run named tensors in and out. Models flagged in-process
(≤ 10 MB) run in the editor process. Others run in `ove model-worker`, a child process speaking length-prefixed JSON
headers plus raw tensor bytes over stdio. The worker loads models lazily, serves one job at a time per model, and exits
after 120 s idle. The editor restarts it on demand and fails the job on a crash.
Alternatives: threads in the editor process (memory stays high after use; a model crash kills the editor); a local
HTTP server (ports, firewall prompts, more code).
Amended 2026-12-04 (R10): the editor runs no model in process, small ones included. Loading ONNX Runtime itself kept
about 270 MB in the editor (R9), so voice activity, the speech clean-up and the beat model also run in the worker,
and the editor is built without the ONNX backend. The manifest's in-process flag no longer decides where a model runs.

### D6. Consent gate
The store knows each manifest's total bytes. `ensure_installed(id, origin)` returns `NeedsConsent{bytes}` when the
total is over 50 MB and the origin is not the person in the app. The app shows a dialog; the CLI prints the install
command (`ove models install <id>`), which needs `--yes` for large models. MCP returns the same result as data.
Alternative: always auto-download (surprises people on metered connections and fills disks).

### D7. Surfaces
Settings → Storage section "Models" (name, purpose, size, location, Remove). CLI `ove models list|install|remove
[--json]`. MCP `list_models_local` (read-only). Exit codes follow docs/spec/cli.md (0 ok, 1 refused).

## Risks / Trade-offs

- Mirror or host removes a file → installs fail. Mitigation: commit-pinned URLs plus the base-URL override; a weekly
  CI job fetches each manifest URL with a HEAD request. Detection: that job fails.
- Native runtime library must be signed and notarised on macOS and may be flagged on Windows. Mitigation: download it
  through the same signed-asset path as other release files; until signing exists (`add-distribution`), document the
  first-run prompt. Detection: smoke test on clean macOS and Windows machines.
- Worker protocol overhead on large tensors. Mitigation: raw bytes after a small JSON header, no base64. Detection:
  benchmark of a 256×256×3 image tensor round trip ≤ 2 ms.
- Antivirus on Windows quarantines the worker. Mitigation: the worker is the same signed `ove` binary, not a new
  executable. Detection: Windows smoke test with Defender on.

## Migration Plan

Whisper files are adopted in place (D3). No project data changes. Removing this change means features fall back to
"model not installed".

## Open Questions

- Waves proceed in the order of the master roadmap; this change is in wave 1 and blocks the model-based features.
- Models and the runtime library download on first use, with explicit consent above 50 MB (D6). The owner should
  confirm this pattern for the installer budget.
- Hardware execution providers on Windows (DirectML) stay off by default, with the CPU path as fallback, until the
  owner rules on the DirectML redistribution licence.
- Each feature change must check that its model weights (not only the code) carry a licence allowed by
  openspec/config.yaml before pinning them.

## Results

### R1. Weight licences (task 1.1)

| Model | Code licence | Weight licence | Evidence |
|---|---|---|---|
| Silero VAD 16 kHz (package 6.3) | MIT | MIT | The weights ship inside the package with its `LICENSE` file ("MIT License, Copyright (c) 2020-present Silero Team"); the package metadata classifies it as MIT. The project README shows a badge whose alt text says "CC BY-NC 4.0" while the badge itself and the licence file say MIT; the licence file governs, but a feature that pins this model should re-check it. |
| Beat This, `small0` checkpoint (package 1.1.0) | MIT | MIT | Project README, License section: "The code and the published model weights are released under the MIT license." The README notes that some training data has other licences; that does not bind the weights. Checkpoints are served from the authors' university file share (`cloud.cp.jku.at/public.php/dav/files/7ik4RrBKTS273gp/<name>.ckpt`), which is not commit-pinned: a feature that pins this model must mirror the file on a versioned release asset. |
| Whisper ggml (tiny, base, small) | MIT | MIT | Model card of the whisper.cpp model repository declares `license: mit`. The files are now fetched from commit `5359861c739e955e79d9a303bcbc70fb988958b1` instead of the moving `main` branch; the size and SHA-256 of `ggml-tiny.bin` at that commit match the pins already in the code. |

### R2. Export and parity (task 1.1)

Our own exporter (`tools/model-spike/export_models.py`, torch 2.15.0, opset 17, onnxruntime 1.32.0 in Python):

- Silero VAD: the network is rebuilt as our own PyTorch module, loaded with the weights from the upstream TorchScript
  file and exported. One 32 ms step: 64 samples of context plus 512 new samples and the recurrent state in;
  speech probability and new state out. The LSTM cell is written out and `squeeze` is replaced by indexing, so the
  graph holds only plain operators (see R3). File: 1,247,273 bytes.
- Beat This `small0`: upstream's module exported with a fixed input of 1500 spectrogram frames (30 s, the chunk size
  upstream inference uses). File: 9,961,009 bytes. The log-mel spectrogram stays outside the model.

Reference: the upstream implementation in PyTorch (TorchScript model for Silero, run the way upstream runs it; the
PyTorch module for Beat This). Fixtures: 30 s each, made by the script: repeated speech, speech with white noise,
synthetic music (Silero); two synthetic drum loops at 100 and 128 BPM and the speech (Beat This).

| Model | Fixture | Max absolute difference | Output compared |
|---|---|---|---|
| Silero VAD | speech | 1.64e-4 | speech probability (the model's output is after the sigmoid) |
| Silero VAD | speech + noise | 2.2e-6 | speech probability |
| Silero VAD | music | 5.1e-7 | speech probability |
| Beat This small0 | drums 100 BPM | 2.9e-5 | beat and downbeat logits |
| Beat This small0 | drums 128 BPM | 6.2e-5 | beat and downbeat logits |
| Beat This small0 | speech | 1.4e-5 | beat and downbeat logits |

All six are below the 1e-3 limit.

### R3. Runtime spike on Windows (task 1.2)

Machine: Windows 11 x64, AMD Ryzen 9 5950X (16 cores), 128 GB. Bench: `tools/model-spike/bench`, release profile
as the workspace (`lto = "thin"`, `codegen-units = 1`), one model per process, median of 3 runs, 90 s of audio per
model (three fixtures). Candidates: `ort` 2.0.0-rc.15 with `load-dynamic` and the onnxruntime 1.32.0 library;
`tract-onnx` 0.23.10. Parity is against the PyTorch reference outputs from R2.

| Runtime | Model | Loads | Max abs. difference | Load time | Real-time factor | Faster than real time | Peak RSS |
|---|---|---|---|---|---|---|---|
| onnxruntime, 1 thread | Silero VAD | yes | 1.64e-4 | 14 ms | 0.0027 | 368× | 37 MB |
| onnxruntime, 4 threads | Silero VAD | yes | 1.64e-4 | 13 ms | 0.0026 | 381× | 37 MB |
| tract, 1 thread | Silero VAD | yes (after the export change below) | 1.62e-4 | 16 ms | 0.0021 | 476× | 15 MB |
| onnxruntime, 1 thread | Beat This small0 | yes | 6.2e-5 | 227 ms | 0.036 | 28× | 566 MB |
| onnxruntime, 4 threads | Beat This small0 | yes | 6.2e-5 | 302 ms | 0.016 | 63× | 567 MB |
| tract, 1 thread | Beat This small0 | yes | 8.4e-5 | 368 ms | 0.075 | 13× | 600 MB |

Added size (Windows x64 release binary, against the same bench without a runtime, 163,328 bytes):

| Runtime | Added to the binary | Compressed (zip, deflate 9) | Downloaded on first use |
|---|---|---|---|
| onnxruntime (load-dynamic) | +208 KB | +83 KB | `onnxruntime.dll` 22,668,640 bytes (7.6 MB compressed) |
| tract | +25.3 MB | +8.1 MB | nothing |

Findings:
- Both runtimes load and run both models within tolerance on the CPU. tract first rejected the Silero export: the
  exporter had turned `squeeze` into an `If` node whose two branches have different ranks. Replacing `squeeze` with
  indexing fixed it. This is a sign of tract's narrower operator coverage: feature models must be exported with
  tract in mind if tract is used.
- Speed: for the tiny streaming model both are far faster than needed (tract slightly faster, it has less per-call
  overhead). For the transformer, onnxruntime is 2.1× faster on one thread and 4.8× faster with 4 threads (tract runs
  single-threaded here).
- Memory: Beat This on a full 30 s chunk peaks near 570 to 600 MB in both runtimes (attention over 1500 frames).
  This confirms D5: such a model must run in the worker, not in the editor. A feature can lower the peak with shorter
  chunks.
- Size: the measured size result is the opposite of the assumption in D4. tract is compiled into the binary and adds
  8.1 MB compressed to every installer (the CLI is in the installer, and the worker is the same binary), which breaks
  task 5.3 (installer unchanged within 1 MB). onnxruntime adds 83 KB compressed to the installer; its library is
  downloaded on first use like a model (7.6 MB compressed, 22.7 MB on disk on Windows).
- Not measured: macOS (Apple silicon). The table must be repeated there (`tools/model-spike/README.md`).

### R4. Decision (task 1.3, awaiting owner sign-off)

The D4 rule assumed that the pure-Rust runtime is the smaller one. Measured, it is not: it adds about 25 MB to the
binary, while the dynamically loaded runtime adds 0.2 MB and downloads its library on first use. Both pass every model.
Recommendation: the dynamically loaded ONNX runtime is the default, because it is the only candidate that keeps the
installer within 1 MB (task 5.3) and it is 2 to 5 times faster on the transformer model. tract stays available only
where a feature's own dependency brings it in, through the adapter (D5). The runtime library is downloaded through
the model store with the same pins and consent rules as a model (it is under 50 MB, so it may download on first use
with visible progress). This needs the owner's sign-off and the macOS row before task 1.3 is ticked.

### R5. Adapter and worker (tasks 3.1 and 3.2, Windows)

- Protocol: a 4-byte length, a JSON header, then the raw little-endian tensor bytes; on both shipped platforms the
  in-memory layout is the wire layout, so tensors are written and read without per-element conversion.
- Round trip of a 1×256×256×3 float tensor through `ove model-worker` (echo model, 50 runs after 5 warm-up runs):
  median 0.56 ms (min 0.52, max 0.96) in the test profile; median 0.69 ms in a release build. Limit: 2 ms. A first
  version that converted each element took 3.5 ms in release, which is why the byte view exists.
- Idle exit: with `--idle-secs 1` the worker had exited within 5 s of its last job, and the next job started a new
  process. The default is 120 s.
- Crash: killing the worker during a 10 s job failed that job within 3 s with "the model worker stopped during the
  job"; the next job started a new worker and succeeded. A job that fails inside a healthy worker (for example a
  model that cannot load) keeps the worker.
- Parity through the adapter (ONNX Runtime 1.32.0 library): Silero VAD 1.64e-4 and Beat This 6.2e-5 against the
  PyTorch reference, the same in process and in the worker. 2,814 VAD steps plus 3 Beat This chunks took 2.7 s in
  the worker.

### R6. Runtime library download (task 3.3, Windows)

Decided at gate 1: ONNX Runtime 1.32.0 from the official wheels on the Python package index. The file locations
there are content addressed (`/packages/<2>/<2>/<60 hex>/<file>`), so the manifest check accepts them as immutable.

| Platform | Wheel (download) | Library (installed) | Notices installed next to it |
|---|---|---|---|
| Windows x64 | 16,698,767 bytes | `onnxruntime.dll`, 22,668,640 bytes | `LICENSE` 1,094 bytes, `ThirdPartyNotices.txt` 341,120 bytes |
| macOS arm64 (14 or later) | 22,519,308 bytes | `libonnxruntime.1.32.0.dylib`, 35,272,344 bytes | `LICENSE` 1,073 bytes, `ThirdPartyNotices.txt` 334,795 bytes |

- Every member is pinned by size and SHA-256 as well as the wheel; both real wheels pass an offline install with
  those pins (`the_pinned_wheel_installs_offline`).
- Consent: the runtime is native code from a third-party host, so it downloads only after the person's action
  (Settings → Storage Install, or `--yes` at the terminal), although it is under 50 MB. A feature or agent gets
  "runtime not installed" with the download size, the host and the install command.
- Clean-profile install on Windows (debug `ove`, home connection): "runtime not installed" (exit 1) without
  `--yes`; with `--yes` the 16.7 MB wheel downloaded, verified and extracted in 5.3 s; the store then holds the
  library, `LICENSE` and `ThirdPartyNotices.txt` (23.0 MB) and no wheel. `ove model-worker` with no
  `OVE_ONNXRUNTIME_LIB` loaded that library from the store.
- Added dependency: `zip` 9.8.2 (MIT), `deflate` feature only (pulls `flate2` with `zlib-rs`, and `zopfli`).
- `tract` stays buildable as the `ove-models` feature `tract`; the nightly job builds it. It is not in any shipped
  binary.
- Not measured here: the macOS download and load (needs the macOS machine; part of 5.1).

### R9. Built app on Windows (tasks 5.1a, 5.2a, 5.3a), 2026-12-03 (batch B8c)

App e2e flow "models: from a clean store, …" (`apps/desktop/e2e-app/flows-verify.mjs`), release build of `dev`
(b108e9f + B8c test changes), `OVE_VISUAL_SEARCH=1` (visual search is off in release builds until its licence review
ends), a model store of its own (the e2e store). Machine: Ryzen 9 5950X, 128 GB, home connection.

5.1a. The flow removes the runtime and both models first (a clean store), then presses Install in Settings → Storage
for each (the press is the consent; the row shows the host first):

| Model | Offer shown before the press | Download and install | Speed |
| --- | --- | --- | --- |
| `onnxruntime` (runtime) | "Downloads 16.7 MB from files.pythonhosted.org" | 1.6 s | 13.4 MB/s |
| `campplus-voxceleb` (small, speakers) | "Downloads 29.6 MB from github.com" | 3.4 s | 8.2 MB/s |
| `siglip2-base` (large, visual search) | "Downloads 0.76 GB from huggingface.co" | 62.2 s | 11.6 MB/s |

Use: Find speakers on three files took 2.1 s, worker start and model load included (3 speakers). Indexing the
project's 4K clip (P3 tasks in the worker) took 65.3 s; the first search took 1,298 ms (the large model loads into
the worker) and the second 102 ms; the result named the right clip. Removing both models in Settings → Storage: each
row goes back to "not installed", and then the speaker view reports the speaker model missing and the search status
reports the search model missing.

5.2a (not met). Private working set (Task Manager's Memory):

| Process | Value |
| --- | --- |
| Editor before use (project open, 12 s idle) | 302.3 MB |
| Editor peak during use (speakers, reopen, indexing, two searches) | 585.3 MB (+283 MB) |
| Editor after use | 550.8 MB |
| Model worker with SigLIP 2 base loaded | 1,453.1 MB |
| Worker after idle | exited 120.7 s after the last search |
| Editor after 150 s idle | 514.4 MB (+212 MB over the start) |

The worker side meets the design (it holds the large model and exits after 120 s), but the editor grows far more
than 50 MB. A second run logged each step: 351 MB before, 620.6 MB after Find speakers (+270 MB), 551 MB after
indexing, 481 MB after 150 s idle (worker exited after 118 s). So the speaker pass is the cause, not the large model:
its voice-activity step (`ove_tools::tools::deadair::compute_mask`) loads ONNX Runtime and the Silero model inside the
editor process (`OnnxBackend::load`), and the runtime stays loaded; only the speaker embeddings go to the worker.
Moving voice activity into the worker is a design change for this change's owner. 5.2a stays open.

5.3a (not met as worded). Installer of `dev` (B2 report, tools/package.sh, 2026-12-03): NSIS 36,408,898 bytes;
previous release 0.1.0-alpha.1: `OpenVideoEditor_0.1.0_x64-setup.exe` 28,612,249 bytes, so 7.8 MB larger. The growth
comes mostly from other changes (the FFmpeg build with encoders, new features); the runtime itself adds 83 KB
compressed (R3) and downloads its library on first use. The check as worded compares with the previous release, which
cannot pass now; it needs a baseline decision (for example the installer just before this change). Left open.

5.3a, before and after this change (2026-12-04, batch B9b). Baseline as decided by the coordinator: the installer just
before and just after the model runtime. The change was built on its own branch from 8cdcd25 (base) to b84e961 (its last
commit; the next one, 04faa1b, merges the tool registry and edit planners in, and 932a0c1 brings all of it into the
main line). Both were packaged on the Windows 11 development PC with today's `tools/package.sh --skip-ffmpeg`
(copied into each checkout, since the native Windows packaging fixes came later) and the same LGPL FFmpeg build, so only
the code differs:

| Installer | 8cdcd25 (before) | b84e961 (after) | Change |
| --- | --- | --- | --- |
| NSIS `-setup.exe` | 26,790,635 B (25.5 MB) | 27,002,698 B (25.8 MB) | +212,063 B (+0.21 MB) |
| MSI | 37,023,744 B (35.3 MB) | 37,351,424 B (35.6 MB) | +327,680 B (+0.33 MB) |
| `.mcpb` | 16.4 MB | 16.6 MB | +0.2 MB |

Within 1 MB, so 5.3a passes on this baseline. The NSIS installer is far under the 60 MB budget and below alpha.2's
32.0 MB. ONNX Runtime itself is not in the installer: it downloads on first use.

### R10. No model in the editor process; the audio-decode leak (task 5.2a), Windows, 2026-12-04 (batch B9a)

Change. Voice activity (Silero, used by dead-air detection and Find speakers), the speech clean-up
(DeepFilterNet3) and the beat model now run in the shared model worker through `SharedWorkerSession`
(`ove_tools::tools::models::worker_session`), like the speaker and visual search models. `ove-tools` no longer
enables the `ove-models` ONNX backend, so the editor binary contains no ONNX Runtime code at all (`OrtGetApiBase`
appears 0 times in the new `ove-desktop.exe`, 3 times in the old one; `cargo tree -p ove-desktop -i ort` finds
nothing). The editor still checks that the runtime is installed before it starts the worker, so a missing runtime is
reported the same way as before. A worker started before the runtime was installed is restarted once; if it still
has no runtime, the job fails with `model.runtimeMissing`.

Finding. The ONNX Runtime was not the main cause of the growth in R9. In the editor, loading ONNX Runtime with Silero
cost about 5 MB private working set. The cause was a leak in `ove_media::AudioDecoder`: it reused one packet for
every `av_read_frame` call, and `av_read_frame` does not release the packet it is given, so every skipped video
packet leaked. Reading the audio of the 62 s 4K HEVC clip leaked about 102 MB each time. Find speakers reads each file
twice (voice activity and embeddings), and dead-air detection reads it once more for levels. Fixed in
`crates/ove-media/src/audio.rs` (and the same pattern in the frame-rate scan of `probe.rs`). Test:
`reading_the_audio_of_a_video_file_releases_the_video_packets` (5 decodes of a 19.6 MB file: +98.9 MB before the
fix, +0.1 MB after). The same pattern is still in `ove_media::VideoDecoder::feed` (skipped audio packets during
playback, a few hundred KB per minute); that file belongs to the playback work and was not changed here.

Results, release builds, app e2e flow "vad memory" (`flows-verify.mjs`): three speaker fixture files (Find speakers),
then a 10-minute recording (dead air through `remove_silence` as a preview), with or without the 62 s 4K HEVC clip in
the project. Editor private working set (Task Manager's Memory) in MB. "Old" is a release build of `dev` before
this change (in-process voice activity, leaking decoder); "no ONNX" is this change without the decoder fix; "fixed" is
the final build. A control edit (a title added, no model) shows what any revision costs: it wakes the parked preview,
which parks again after 10 s.

| Project | Build | Start | Control edit | Before speakers | After speakers | 15 s later | Before dead air | After dead air | 150 s idle | ONNX Runtime in editor |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 3 WAV + 10 min WAV | old | 113.0 | 177.5 | 165.5 | 201.6 (+36.1) | 185.6 | 182.3 | 186.5 (+4.2) | 145.3 | yes |
| 3 WAV + 10 min WAV | no ONNX | 116.2 | 181.7 | 169.9 | 200.4 (+30.5) | 184.4 | 172.0 | 173.7 (+1.7) | 140.9 | no |
| + 4K HEVC clip | old | 223.5 | 294.8 | 282.8 | 511.2 (+228.4) | 495.1 | 496.8 | 603.1 (+106.3) | 560.6 | yes |
| + 4K HEVC clip | no ONNX | 219.5 | 282.4 | 270.4 | 501.4 (+231.0) | 485.3 | 478.1 | 582.4 (+104.3) | 543.7 | no |
| + 4K HEVC clip | fixed | 139.6 | 190.3 | 178.3 | 204.4 (+26.1) | 188.4 | 182.8 | 185.3 (+2.5) | 147.7 | no |

The model worker held 174 to 177 MB with Silero and the speaker model, and exited 118 to 121 s after the last job
(93 s in the old build, whose worker had only the speaker job). With the fix, the editor is 8 MB above its start after
the jobs and the idle time, against 337 MB before.

Job time (the move adds one worker round trip per 32 ms step of voice activity):

| Job | In process (before) | In the worker (after) |
| --- | --- | --- |
| Voice activity of 620.9 s of speech (`vad_worker.rs`, runtime and model load included) | 1.72 s | 3.81 s cold (worker start included), 3.64 s warm |
| `detect_silence` speech mode over MCP on that file (decode, levels, voice activity) | – | 3.67 s |
| Find speakers, 3 files in the app (e2e, worker start included) | 1.9 to 2.2 s | 2.3 to 2.6 s |
| Dead air on the 10-minute file in the app (e2e) | 1.7 s | 3.1 to 3.4 s |
| Find speakers on the 10.3 min fixture (`speakers_model.rs`) | 7.7 s (add-speakers-and-caption-tools Results, 2026-12-02) | 9.1 s |

Voice activity is about 2 times slower (0.1 ms per step for the pipe round trip), which is still 170 times faster
than real time; the result is cached per media. Batching steps inside the worker would remove most of this, if it is
needed later.

The 5.2a check itself (app e2e flow "models", final build, the same project as R9: three speaker files and the 4K
clip, Find speakers, indexing with SigLIP 2, two searches, 150 s idle):

| Process | R9 (before) | R10 (after) |
| --- | --- | --- |
| Editor before use | 302.3 MB | 126.3 MB |
| Editor after Find speakers | 620.6 MB (second R9 run) | 194.9 MB |
| Editor peak during use | 585.3 MB (+283 MB) | 200.5 MB (+74.2 MB) |
| Model worker with SigLIP 2 base loaded | 1,453.1 MB | 1,458.8 MB |
| Worker after idle | exited after 120.7 s | exited after 121.8 s |
| Editor after 150 s idle | 514.4 MB (+212 MB) | 144.5 MB (+18.2 MB) |

5.2a is still not met as worded: the editor peak is 74 MB over its start, not 50. The rest is not a model: Find speakers
makes one revision, and any revision wakes the parked preview (the control edit above, with no model, added 51 to
71 MB; Find speakers itself added 26 MB over that). The preview parks again 10 s later, and after the idle time the
editor is 18 MB over its start. Deciding whether the check should count the preview's wake-up, or making the wake-up
cheaper (playback work), is left to the owners of 5.2a and of the preview.

Follow-up (2026-12-04, batch B9a part 2):

- Video decoder leak. `ove_media::VideoDecoder::feed` had the same reused packet, so every skipped packet (a clip's
  sound) leaked during playback. Fixed in `crates/ove-media/src/video.rs`. Test
  `reading_the_video_of_a_file_with_sound_keeps_memory_flat` (`ove-media/tests/decode.rs`): 40 reads of
  `prores_hq.mov` grow 0.3 MB (40.0 MB before the fix). App e2e flow "playback memory" (release, a 1080p clip with
  6-channel 24-bit PCM sound, 60 s of timeline playback): the editor grew 41.4 MB from 5 s to 60 s before the fix
  and 13.5 MB after (samples move by about 20 MB with the frames in flight).
- The preview no longer wakes for edits that need no frame. The engine opened the timeline again for every revision.
  Now a revision waits as a pending document when the frame at the play head is unchanged
  (`timeline::same_frame`: the layers drawn, their media and registry entries, project settings, tracks, size, rate
  and duration; speaker maps, the speaker list, media names and markers are never drawn) or when the viewer is
  hidden. A parked preview stays parked. The document is applied before the next transport command (a parked
  preview takes it as it resumes, through the existing resume path) or when the viewer is shown again with a changed
  frame. An edit that changes the frame with the viewer shown, and any edit during playback, opens the timeline again
  as before. Tests: `the_frame_counts_as_unchanged_only_for_edits_that_cannot_change_it` (`timeline.rs`).
  E2e "vad memory" (final build, with the 4K clip): start 122.0 MB, control edit (a title at the play head, so a
  frame is needed) 184.1, before Find speakers 172.1, after Find speakers 134.5 (the preview had parked again and
  stayed parked), 15 s later 134.4, before dead air 176.7, after 176.3, after 150 s idle 128.0. Find speakers and
  dead air add nothing to the editor now.
- 5.2a check again (e2e "models", final build): editor 120.6 MB before, 126.9 after Find speakers (+6.3), 133.4
  after indexing, peak 178.1 (+57.5) after the two searches, 144.8 after 150 s idle (+24.2); worker 1,458.7 MB with
  SigLIP 2, exited after 121.7 s. Still over 50 MB. The peak comes during the searches: each text query builds a
  `SiglipEncoder` in the editor, which loads the SigLIP 2 SentencePiece tokenizer (256k pieces). Measured alone in
  a test process, loading it adds 22.6 MB resident (freed when dropped; the parse peak and the allocator's retained
  pages come on top). Tokenizing in the model worker (an add-semantic-media-search change) is the next step for
  5.2a.
- Visual search text is tokenized in the model worker. Each text query and each indexing task built a
  `SiglipEncoder` in the editor, which loaded the SigLIP 2 tokenizer (+22.6 MB resident). The worker now serves
  `siglip-tokenizer:<path>` as a model (`ove_models::worker::serve_with` takes models known by name), and the app
  and the tools use `SiglipEncoder::in_worker`. Test `the_worker_tokenizes_like_this_process` (`ove-cli/tests/
  media_search_model.rs`, ignored, needs the tokenizer file): identical ids for five texts (ASCII, accents, CJK, an
  emoji, empty, over-long), and a missing tokenizer file fails the job with its path. The worker holds 35 MB more
  with SigLIP loaded (1,493.9 against 1,458.7 MB) and still exits after 120 s.
- CI evidence (the coordinator's report): the app e2e "models" flow on GitHub's windows-2025 runner (debug build, no
  hardware GPU) failed with the editor at 192.9 MB before and 675.2 MB right after Find speakers (+482.3 MB), 353.9
  after indexing and 132.9 after idle, on `dev` b5767bc. Reproduced here with `OVE_GPU_SOFTWARE=1` (new: only the
  software adapter, WARP, so the viewer runs on WARP and the compositor on the CPU, as on the runner) and a debug
  build: before 135.2, after Find speakers 401.8 (+266.6), after indexing 94.9, after idle 103.7. The app log shows
  the cause: the preview had parked after the import and woke for the Find speakers revision (parked again 36 s
  later); a woken preview of the 4K clip on the CPU compositor in a debug build holds the extra memory. Release
  builds with `OVE_BACKEND=cpu`, with `OVE_HWACCEL=off` as well, or on WARP did not reproduce it (+38 to +46 MB).

  | Run (models flow) | Before | Peak | After idle | Result |
  | --- | --- | --- | --- | --- |
  | CI runner, debug, no GPU, `dev` b5767bc | 192.9 | 675.2 (+482.3) | 132.9 | failed |
  | This PC, debug, WARP, `dev` b5767bc | 135.2 | 401.8 (+266.6) | 103.7 | failed |
  | This PC, debug, WARP, this change | 108.6 | 108.6 (+0.0) | 80.9 | passed |
  | This PC, release, WARP, `dev` b5767bc | 152.6 | 190.7 (+38.1) | 158.7 | passed |
  | This PC, release, WARP, this change | 90.4 | 90.5 (+0.1) | 84.8 | passed |
  | This PC, release, GPU, this change (5.2a) | 150.6 | 153.7 (+3.1) | 148.1 | passed |

  5.2a final (release, GPU, this PC): the editor grows 3.1 MB during use (limit 50) and is 2.5 MB under its start
  after 150 s idle; the worker held 1,493.9 MB with SigLIP 2 and exited 119.9 s after the last search. In the same
  run: "vad memory" passed (Find speakers and dead air add nothing; the preview stays parked), "playback memory"
  passed (+9.8 MB over 55 s).
- The idle park and the resume after it are unchanged (e2e "idle park resume", final release build; its import
  helper now works on release builds): 0 frames dropped in the first second and 0 from 1 s to 7 s in all three
  rounds (181 to 182 presented); first frame 62 to 78 ms after the request, playing 115 to 133 ms after it
  (gpu-compositor Results: 68 to 74 ms and 142 to 159 ms).

Results unchanged (`crates/ove-cli/tests/vad_worker.rs`, ignored by default, needs the runtime, the model store and
the fixture): the speech probabilities through the worker equal the in-process ones exactly (max difference 0, 19,403
cells, 146 speech runs); the 145 dead-air ranges from both masks and from `detect_silence` over MCP are identical.
Speakers (`speakers_model.rs`): DER 0.00% (collar 0.25 s) and 1.96% (no collar), 2 speakers; voice A is S1 in all
three files in both analysis orders; the same as the add-speakers-and-caption-tools Results.

Errors: a worker killed during voice activity fails the job with "voice activity failed: the model worker stopped
during the job (…)" and the next job starts a new worker and succeeds; a model file missing in the worker fails the job
with its path and keeps the worker; a worker that cannot load the runtime reports `model.runtimeMissing` "runtime not
installed …" (that test runs in every `cargo test`). The calling process loads no ONNX Runtime and grew 2.3 MB during
voice activity of the 10-minute file (`the_calling_process_loads_no_runtime_and_keeps_its_memory`).

