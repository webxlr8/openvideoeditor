# Project status

What is done and what is still open, on the `dev` branch. Updated 2026-12-02 (`dev` at 9251cdb).

The feature table and the list of open tasks at the end come from the OpenSpec task lists
(`openspec/changes/*/tasks.md`): a task is ticked there when it is built and verified. Run
`python tools/status.py` to recount after a task list changes.

Legend: ✅ done · 🟡 in progress or partly done · ⬜ not started · 🔒 blocked on the owner or on hardware.

## Platforms

- ✅ **Windows 11 x64**: the supported platform today. Built, packaged and tested on GitHub's Windows runners and on
  the development PC.
- 🟡 **macOS (Apple silicon)**: the second target. The code builds there and the core tests pass on GitHub's macOS
  runners. Five workspace tests still fail there and need a Mac to fix. The built app has not been tried on a Mac yet.
- ❌ **Linux**: not a supported platform (owner's decision, 2026-12-01). Linux machines are used only as build hosts:
  they cross-build the Windows installer and run the licence check, nightly fuzzing and the release's publish step.

## Release 0.1.0-alpha.2 (Windows only, draft pre-release for private testers)

- [x] `dev` built and tested on Windows: Rust workspace, UI, app end-to-end flows, GPU parity, licences
- [x] Installer size 32 MB (budget 60 MB); cold start 0.5–0.8 s (budget 1.5 s)
- [x] Release notes written (`docs/releases/0.1.0-alpha.2.md`), including the known limits
- [x] OpenH264 left out of the release FFmpeg; H.264 export uses Media Foundation
- [x] Semantic media search turned off in release builds (its model's licence is under review)
- [x] Memory over budget (500–700 MB with a project open; budget 250 MB): waived for alpha.2 only by the owner
- [x] Release check on a clean Windows machine (GitHub runner): install, command line, app start, viewer picture,
      no network connection without a key, recovery after a forced kill
- [x] CI on GitHub's Windows runners green: core, workspace + desktop, app e2e 29/29
- [x] In-app chat through an installed agent (Claude) in the release, hardened after a security review
- [x] Installer from the release branch installed and running on the owner's PC
- [ ] 🔒 Owner's answer: gate the alpha.2 tag on Windows CI only (the macOS workspace tests need a Mac)
- [ ] Push the tag `v0.1.0-alpha.2`; the release workflow builds, tests and drafts the pre-release
- [ ] 🔒 Owner publishes the draft release

## Recently finished (this round)

- [x] In-app chat through an installed agent (Claude; Codex and others where their settings allow): edits only the
      open project through the app's tools, Undo this turn, Stop ends every process it started, honest billing text
- [x] Settings → API keys: Anthropic, fal.ai, OpenAI, ElevenLabs and Pexels in one place (Save / Test / Remove)
- [x] Stock photos and video from Pexels in the Media panel (own key, free), with credits
- [x] Voice cloning with ElevenLabs, only after the person confirms they may clone the voice
- [x] CI on GitHub's runners: FFmpeg dependencies, tests that assumed the development PC, e2e flows
- [x] Layout: the playback bar, viewer top bar and assistants card no longer overlap on narrower windows
- [x] Linux dropped; CI tests macOS and Windows
- [x] PRs: #6 merged into `dev`; #4 and #5 closed as superseded (their work is on `dev`)

## Blocked on the owner or on hardware

- [ ] 🔒 A Mac (or working macOS runners for hands-on checks) for the macOS fixes and every "on macOS and Windows"
      check in the task lists
- [ ] 🔒 Live API keys to verify generation, stock search and voice cloning against the real services
- [ ] 🔒 Code signing certificates (Windows, Apple) and the update-signing key: unsigned builds make SmartScreen warn
      and have no in-place updates
- [ ] 🔒 Licence decisions: SigLIP 2 weights (semantic search), DirectML, SVT-AV1; OpenH264 (left out for now)
- [ ] 🔒 Owner reviews: project schema and projection format specs; real camera footage for the decode tests
- [ ] Memory budget (250 MB with a project open): a hard gate for alpha.3 and the public alpha

## Features

<!-- Generated below by tools/status.py: do not edit by hand. -->

Tasks across all changes: **326 done**, **268 open**.

| | Feature area | Change | Done | Open |
| --- | --- | --- | ---: | ---: |
| 🟡 | Agent chat context and activity | `add-agent-chat-context-and-activity` | 10 | 2 |
| 🟡 | Agent CLI and MCP | `add-agent-cli-and-mcp` | 9 | 2 |
| 🟡 | Agent skills and connectors | `add-agent-skills-and-connectors` | 14 | 4 |
| 🟡 | AI generation | `add-ai-generation` | 5 | 1 |
| 🟡 | Audio intelligence | `add-audio-intelligence` | 12 | 6 |
| 🟡 | Audio mixing and monitoring | `add-audio-mixing-and-monitoring` | 18 | 3 |
| 🟡 | Background tasks and media derivatives | `add-background-tasks-and-media-derivatives` | 16 | 4 |
| 🟡 | Captions | `add-captions` | 3 | 2 |
| ⬜ | Color management and subject mattes | `add-color-management-and-subject-mattes` | 0 | 19 |
| 🟡 | Desktop shell and native preview | `add-desktop-shell-and-native-preview` | 6 | 18 |
| 🟡 | Distribution | `add-distribution` | 3 | 2 |
| 🟡 | Edit planners and links | `add-edit-planners-and-links` | 20 | 3 |
| 🟡 | Effects and color | `add-effects-and-color` | 2 | 3 |
| 🟡 | GPU compositor and scopes | `add-gpu-compositor-and-scopes` | 15 | 7 |
| 🟡 | Local agents and onboarding | `add-local-agents-and-onboarding` | 20 | 3 |
| 🟡 | Markers keyframe lanes and versions | `add-markers-keyframe-lanes-and-versions` | 18 | 1 |
| 🟡 | Model runtime | `add-model-runtime` | 14 | 5 |
| 🟡 | Motion graphics | `add-motion-graphics` | 4 | 1 |
| ⬜ | Preferences i18n and keymaps | `add-preferences-i18n-and-keymaps` | 0 | 27 |
| 🟡 | Project document | `add-project-document` | 11 | 9 |
| 🟡 | Semantic media search | `add-semantic-media-search` | 12 | 6 |
| 🟡 | Settings and templates | `add-settings-and-templates` | 2 | 2 |
| ⬜ | Speakers and caption tools | `add-speakers-and-caption-tools` | 0 | 16 |
| ✅ | Text animations and fonts | `add-text-animations-and-fonts` | 3 | 0 |
| 🟡 | Timeline projection | `add-timeline-projection` | 13 | 8 |
| ⬜ | Timelines nesting and multicam | `add-timelines-nesting-and-multicam` | 0 | 15 |
| 🟡 | Transcript editing | `add-transcript-editing` | 15 | 9 |
| 🟡 | Viewer interaction and text fills | `add-viewer-interaction-and-text-fills` | 6 | 14 |
| ⬜ | Workspace modes and background access | `add-workspace-modes-and-background-access` | 0 | 25 |
| ⬜ | Extend AI generation actions | `extend-ai-generation-actions` | 0 | 20 |
| 🟡 | Extend export formats and queue | `extend-export-formats-and-queue` | 14 | 7 |
| 🟡 | Fix render and edit correctness | `fix-render-and-edit-correctness` | 11 | 5 |
| 🟡 | Harden for alpha | `harden-for-alpha` | 30 | 2 |
| ⬜ | Improve interchange and packaging | `improve-interchange-and-packaging` | 0 | 14 |
| 🟡 | Unify agent tool layer | `unify-agent-tool-layer` | 20 | 3 |

Many open tasks are hands-on checks in the built app "on macOS and Windows": they wait for a Mac. Changes
marked ⬜ are planned (proposal, design and tasks written) but not started.

## Every open task

#### Agent chat context and activity (`add-agent-chat-context-and-activity`)

- [ ] 4.3a Frame time under 16 ms for the 1,000-apply flood, measured in the built app on both systems (moved out of the jsdom unit test on 2026-11-28 because its wall-clock numbers depend on machine load; …
- [ ] 6.1 On built apps on macOS and Windows: - mention an item and have the assistant edit it; - run Claude Code over MCP while the person watches the outlines and badge; - undo Claude Code's changes from …

#### Agent CLI and MCP (`add-agent-cli-and-mcp`)

- [ ] 1.3 Verify the link on macOS and Windows builds (endpoint file permissions on Windows: library ACL).
- [ ] 3.5 Launch Claude Code / Codex from the app in the project folder with the skill and MCP preconfigured — change 9.

#### Agent skills and connectors (`add-agent-skills-and-connectors`)

- [ ] 1.3 Send the skill index as a second cached system block, capped at 60 skills. Verify: - a test that the fixed prompt bytes are identical with 0 and 20 skills; - a measured cache hit rate across 10 …
- [ ] 3.3 Draft a skill from the sample project's finished cut and run it on the same media in a new project. Verify: `ove verify` diff of the two timelines within tolerance (record in Results). Open: …
- [ ] 5.1 On built apps on macOS and Windows, install the extension in Claude Desktop and connect Cursor through its link. Each client lists the editor's tools and makes one edit that appears in the open …
- [ ] 5.2 On both OSes, install a catalog skill from a test catalog, export it to Claude Code, and invoke it there as a slash prompt. Record the results.

#### AI generation (`add-ai-generation`)

- [ ] 1.4 Verify against the live provider APIs with real keys (OpenAI request shape unverified against current docs).

#### Audio intelligence (`add-audio-intelligence`)

- [ ] 4.2 Integrate the speech enhancement library and model through the model runtime, record the weight licence, and render the delay-compensated cleaned FLAC as a background task; verify the …
- [ ] 4.3 Blend original and cleaned sound in the mixer by the amount, with original-only playback and a progress chip until ready; verify a test that amount 50 equals the average of both and that the …
- [ ] 4.4 Add the export rule (render missing copies, refuse on failure, `--allow-unprocessed`); expose `ove audio denoise`, MCP `denoise_audio` and the Inspector slider; verify export tests for the …
- [ ] 5.1 In the built app on macOS and Windows: sync a camera and a recorder with drift, check the result summary, play back across the whole length and confirm no audible echo at start and end; record …
- [ ] 5.2 In the built app on macOS and Windows: detect beats on a music clip, cut three clips to downbeats with "Snap to beats", denoise a noisy interview at 70, export, and confirm the exported sound is …
- [ ] 5.3 Run cargo fmt, cargo clippy -D warnings, cargo test, cargo deny check and the UI tests on all CI targets.

#### Audio mixing and monitoring (`add-audio-mixing-and-monitoring`)

- [ ] 7.1 In the built app on macOS and Windows: import a long interview, see waveforms appear, drag gain lines, add volume keyframes, scrub, watch the meters, duck music under dialogue, and undo each …
- [ ] 7.2 In the built app on macOS and Windows: export at −14 LUFS and as audio-only WAV and m4a; verify loudness and true peak with `ove audio loudness` and FFmpeg `ebur128`, and record results.
- [ ] 7.3 Run cargo fmt, cargo clippy -D warnings, cargo test, cargo deny check and the UI tests on all CI targets.

#### Background tasks and media derivatives (`add-background-tasks-and-media-derivatives`)

- [ ] 1.3 Add OS background priority on macOS and Windows; verify a test reads back the thread priority on both OSes.
- [ ] 7.1 In the built app on macOS and Windows: play a 4K 10-bit clip for 60 s while indexing-like P3 tasks run; verify zero dropped frames caused by background work and record numbers in design.md …
- [ ] 7.2 Start an export during a heavy background load on both OSes; verify the export starts within 1 s.
- [ ] 7.3 Import 200 files, skim them, build proxies, relink the folder, and reopen the project on both OSes; verify derived data is reused, the first skim tile shows within 16 ms of a pointer move, and …

#### Captions (`add-captions`)

- [ ] 1.4 Behind-subject styles (needs a subject mask).
- [ ] 1.5 Assistant transcript tool and remove-silences action. Taken over by `add-transcript-editing` (its tasks 5.2, 5.3 and 3.2: `get_transcript`, `remove_silence` and the assistant tools); tracked …

#### Color management and subject mattes (`add-color-management-and-subject-mattes`)

- [ ] 1.1 Add `project.color` (working, output, peak brightness), media `colorSpace`, effect `color-transform` and LUT `space` to the schema, projection and `timeline.d.ts`; verify projection round-trip …
- [ ] 1.2 Implement `colorspace.rs`: transfer curves (sRGB, BT.1886, PQ, HLG, Apple Log, S-Log3, LogC3, LogC4, V-Log, Log3G10, ACEScct, DWG Intermediate) and primaries matrices; verify each curve against …
- [ ] 1.3 Input space detection from file tags and override as one revision; verify detection on HLG, PQ and Rec.709 fixtures and the untagged-log override scenario.
- [ ] 1.4 Document colour fields and the transform effect in `docs/spec/project-schema-v1.md` and `ove docs`; verify the typings drift check passes.
- [ ] 2.1 Stop forcing SDR at decode; carry source transfer and primaries to the renderer; verify old-project golden frames are unchanged with default settings.
- [ ] 2.2 Grade lattice in the working encoding (65³ half float where needed), linear-light compositing, output transform with tone map, on GPU (rgba16f) and CPU (f32 oracle); verify parity within the …
- [ ] 2.3 LUT `space` handling; verify the log-LUT-in-ACEScct scenario against a reference render.
- [ ] 3.1 HDR export frames (10-bit, PQ and HLG, BT.2020) with mastering display and content light metadata, SDR graphics at 203 nits, using encoders from extend-export-formats-and-queue; verify ffprobe …
- [ ] 3.2 HDR preview on capable displays with tone-mapped SDR fallback and a diagnostics overlay message; verify on a macOS XDR display and a Windows HDR10 monitor, and the SDR-display scenario.
- [ ] 3.3 Round-trip an iPhone HLG clip through edit and HLG export; verify by visual check and ffprobe, recorded in Results.
- [ ] 4.1 Pick the model from the candidates by test-set IoU, speed and weight licence; record the licence text and SHA in Results; verify the licence is Apache-2.0 or MIT for code and weights.
- [ ] 4.2 Implement `matte.rs` in the inference worker: 512 px inference, temporal smoothing, lossless sidecar keyed by `contentId`, run as a background job with progress and cancel; verify IoU ≥ 0.9, …
- [ ] 4.3 Download with consent above 50 MB through add-model-runtime; verify the consent-declined scenario leaves no files and shows the unavailable state.
- [ ] 4.4 Guided-filter upsampling in the renderer and `look --view matte`; verify golden edges and the agent matte scenario.
- [ ] 5.1 Effect `region: subject|background`; verify the background-blur golden frame and the missing-matte fallback, warning and export refusal.
- [ ] 5.2 Captions `behind-subject` and footage-filled text with the subject as source; verify golden frames.
- [ ] 5.3 `ove color inspect --region subject`; verify the skin readout scenario and the no-matte refusal.
- [ ] 5.4 Mark add-effects-and-color task 1.4 as covered by this change; verify the task list references this change.
- [ ] 6.1 Built app on macOS and Windows: open an S-Log3 clip and an HLG clip, set input spaces, grade in ACEScct, export Rec.709 and HLG, compute a matte, blur the background, place a caption behind the …

#### Desktop shell and native preview (`add-desktop-shell-and-native-preview`)

- [ ] 1.2 Create the Cargo workspace (`crates/ove-media`, `ove-playback`, `ove-gpu`, `ove-bench`, `ove-core` stub) with edition 2024, shared lints (`clippy -D warnings`), and `deny.toml` with the allowed …
- [ ] 1.3 Add GitHub Actions CI on `macos-15` (arm64) and `windows-2025` (x64): fmt, clippy, tests, cargo-deny, UI typecheck/lint/tests, debug app build; verify a PR shows all jobs green on both OSes.
- [ ] 1.4 Add `tools/ffmpeg` reproducible LGPL build (pinned FFmpeg 9.x source + checksum, minimal configure for the formats in specs/media-playback, VideoToolbox / D3D11VA enabled) producing shared …
- [ ] 2.1 Build the real-media test matrix: list of files (ProRes 422 Proxy/LT/HQ/4444, DNxHR HQ in MXF, H.264 4K60, HEVC 10-bit 4:2:0 and 4:2:2, iPhone HEVC HDR VFR, AV1, VP9, audio-only AAC/PCM, a …
- [ ] 2.4 Implement hardware decode (VideoToolbox, D3D11VA) with automatic fallback, including mid-stream fallback on decoder error (fault-injected in tests); verify the same checksum suite passes on the …
- [ ] 3.2 Implement audio output with device-change handling (cpal); verify on both OSes by switching output devices during playback (manual test recorded in Results) and with a test for the no-device …
- [ ] 3.3 Implement `ove-bench` (headless playback + 100 random seeks, JSON metrics: decode path, presented/dropped frames, A/V offset stats, seek p50/p95, peak memory); verify it runs on every matrix file …
- [ ] 4.1 Scaffold the Tauri 2 app with React 19 + TypeScript + Vite UI; dark window, macOS hidden-inset title bar, window state persistence with off-screen clamping, 1024×640 minimum; verify the …
- [ ] 4.3 Add single instance, "Open with", drag-and-drop onto window and Dock/taskbar routing; verify each scenario in specs/desktop-shell on both OSes.
- [ ] 4.4 Add rotating logs (startup line with OS, GPU adapter, decode capabilities) and panic containment at worker boundaries; verify a forced worker panic shows an error and the window stays usable, and …
- [ ] 4.5 Measure cold start to interactive UI; verify ≤ 1.5 s on both reference machines (record in Results).
- [ ] 5.1 Implement `ove-gpu`: device creation, surface management, NV12/P010/RGBA frame upload (zero-copy import where available), letterboxed viewer render, device-loss recovery; verify with a …
- [ ] 5.2 Implement viewer layering candidate 1 (under + transparent web view) on macOS and Windows with rect/scale sync from the UI; verify all placement scenarios (resize, display/scale change, …
- [ ] 5.3 If candidate 1 fails any placement or performance scenario on an OS, implement candidate 2, then candidate 3, for that OS behind the same viewer interface; verify the same tests. Record each …
- [ ] 5.4 Wire playback into the viewer with transport UI (buttons, J/K/L, arrow-key step, Home/End, scrub bar, timecode entry, loop) and the diagnostics overlay; verify every media-playback transport …
- [ ] 6.1 Run `ove-bench` and in-app playback for the full matrix on the macOS and Windows reference machines, with the UI idle and with a panel animating; record all numbers in design.md Results and …
- [ ] 6.2 Measure the release build installer size and idle RAM with one file open on both OSes; record in Results.
- [ ] 6.3 Write the gate decision in design.md (chosen layering per OS, unmet targets, follow-ups) and present it to the owner for sign-off before changes 5–7 start.

#### Distribution (`add-distribution`)

- [ ] 1.4 Code signing and notarisation (owner's certificates).
- [ ] 1.5 In-place signed updates (Tauri updater with the owner's key).

#### Edit planners and links (`add-edit-planners-and-links`)

- [ ] 5.3 Two-up viewer layout fed by the frame-grab path, latest request wins; verify a drag shows both frames within 100 ms on the reference machines (record numbers in Results).
- [ ] 6.1 Concurrency soak 30 minutes: GUI ripples racing agent print-edit-apply rounds; verify zero lost edits and zero invariant failures against an oracle model.
- [ ] 6.2 In the built app on macOS and Windows: ripple delete, insert, overwrite, slip, slide, roll, J and L cuts, undo of each; verify each is one undo step and the two-up view appears.

#### Effects and color (`add-effects-and-color`)

- [ ] 1.3 GPU path.
- [ ] 1.4 Subject/background regions.
- [ ] 1.5 Waveform and vectorscope scopes.

#### GPU compositor and scopes (`add-gpu-compositor-and-scopes`)

- [ ] 2.2 Build the tolerance parity harness (charts plus 3 reference frames, max, mean and CIEDE2000 p99) and replace the Linux-only effect golden hashes; verify the harness runs on Linux, macOS and …
- [ ] 2.3 Add WARP and lavapipe GPU jobs to CI and a nightly real-GPU job that records timings; verify a deliberately wrong shader fails the parity job and names the case.
- [ ] 4.3 Port separable blurs, then the 24 transitions, then the remaining per-pixel effects, then distortion effects to WGSL with the shared integer noise hash; verify parity for each one as it lands. …
- [ ] 4.4 Raise timeline preview to 1080p when the GPU backend is active; verify 0 dropped frames over 60 s for the four-layer project on the reference machines and record numbers in Results.
- [ ] 5.1 Implement `chroma-key` (CbCr distance scaled by luma, spill suppression, choke, matte levels, edge blur, matte view) on CPU and GPU; verify against the CC0 green and blue test plates with …
- [ ] 7.1 Built app on macOS and Windows: play a 4-layer 1080p project with grade and effects, key a green-screen clip with the sampler, read scopes; verify no dropped frames and record numbers in …
- [ ] 7.2 Export 4K on both reference machines with each backend; verify GPU export ≥ 1.5× realtime and the CPU and GPU files match within the parity tolerance.

#### Local agents and onboarding (`add-local-agents-and-onboarding`)

- [ ] 3.3a Tools for seeing the project in the pinned server and for the built-in assistant: timeline and media frames, contact sheet, frame statistics, sound levels, silences, loudness, transcripts; …
- [ ] 3.7 Each of the six agents run once by hand against a real install; results recorded here. Results (Windows 11, 2026-12-01, `ove-agents/examples/acp_probe.rs` with `ove mcp --project` on a throwaway …
- [ ] 4.2 Connect buttons for Codex, OpenCode, Hermes, Kimi and Grok as each command is checked against a real install. Done for Codex: `codex mcp add` / `codex mcp get` were run against codex-cli 0.101.0 …

#### Markers keyframe lanes and versions (`add-markers-keyframe-lanes-and-versions`)

- [ ] 5.1 In the built app on macOS and Windows: marker review round trip with an MCP agent, keyframe lane edits, save and restore a version, agent-only undo; verify each behaves as specified and each …

#### Model runtime (`add-model-runtime`)

- [ ] 1.2 Run both models under the dynamically loaded ONNX runtime and the pure-Rust runtime on macOS and Windows; verify and record in design.md Results: loads yes/no, parity, real-time factor, peak RSS, …
- [ ] 1.3 Record the decision (D4) with the numbers; verify the owner signs off in the change notes. Recommendation recorded in design.md R4 (dynamically loaded runtime); waiting for the owner's sign-off.
- [ ] 5.1 Clean-profile run in the built app on macOS and Windows: install a small and a large model with consent, run inference, remove both; verify the flows work and record download and load times in …
- [ ] 5.2 Memory: with a large model loaded and then idle for 2 minutes, measure editor and worker RSS on both machines; verify the editor grows ≤ 50 MB during use and the worker has exited after idle.
- [ ] 5.3 Installer size: verify the installer is unchanged within 1 MB of the previous release on both platforms.

#### Motion graphics (`add-motion-graphics`)

- [ ] 1.5 Lottie import (not supported).

#### Preferences i18n and keymaps (`add-preferences-i18n-and-keymaps`)

- [ ] 1.1 Add the native preferences file (atomic write, change events, invalid-file fallback with a kept copy); verify unit tests for write, reload, corrupt input and concurrent writes.
- [ ] 1.2 Move web-storage shortcut and crash opt-in keys into the file on first start and delete the old keys; verify a migration test with valid, missing and corrupt old values.
- [ ] 1.3 Expose preferences to the UI through typed commands and a subscription; verify a UI test that a change made in one window appears in another.
- [ ] 2.1 Add the typed `t()` hook with ICU plural and select support and the generated key union; verify `tsc` fails on an unknown key and unit tests cover plural rules for en, pl and ar.
- [ ] 2.2 Load the same locale files in the native shell with `{name}` substitution, and rebuild native menus on language change; verify a native unit test and a check that the menu labels change without …
- [ ] 2.3 Translate errors by code with English fallback; verify a test for a translated code and an untranslated code.
- [ ] 2.4 Add the "reply in the interface language" hint to assistant requests; verify an agent test with a mock model inspects the request.
- [ ] 2.5 Document how to add strings and locales in `docs/`; verify the documented commands run in CI.
- [ ] 3.1 Write `scripts/i18n-check.mjs` (missing, unused, placeholder parity, plural ban in native keys, ban on translation calls in agent crates and MCP descriptions); verify fixture tests for each …
- [ ] 3.2 Generate the expanded and mirrored pseudo-locales in development builds only; verify the release build's language list has no pseudo-locale.
- [ ] 3.3 Add a projection byte-identity test across two interface languages; verify it passes.
- [ ] 4.1 Extract strings area by area (Home, Editor panels, Inspector, Settings, dialogs, onboarding, menus); verify per area an `en` screenshot diff with no change and an `en-XA` screenshot with no plain …
- [ ] 4.2 Move CSS to logical properties and set `dir` from the locale, with left-to-right islands for timeline, ruler, waveforms, timecodes and transport; verify `ar-XB` screenshots and a UI test that …
- [ ] 5.1 Add es, pt-BR, de, fr, ja, zh-Hans and ar translations and record the reviewer per locale; verify the string check reports zero missing keys and zero placeholder mismatches.
- [ ] 5.2 Fix overflow found in de and ja screenshots; verify the overflow check passes on fixed-width controls.
- [ ] 6.1 Build the action registry with the 27 reference actions and platform `mod` mapping; verify unit tests per action default and a test that each default chord triggers its action.
- [ ] 6.2 Add the 5 presets, the reserved-chord table per OS and "Reset to preset"; verify unit tests for each preset's listed overrides and for refusal of reserved chords.
- [ ] 6.3 Build Settings → Shortcuts (search, rebind, conflict swap or cancel, reset per action, import and export); verify UI tests for conflict, reserved chord, invalid file and a macOS-to-Windows round …
- [ ] 6.4 Generate native menu accelerators and the overlay from the keymap; verify a test that a rebind updates both.
- [ ] 6.5 Match letter keys by physical position on non-Latin layouts; verify a unit test with Cyrillic key events.
- [ ] 6.6 Document actions and presets in `docs/`; verify the doc list matches the registry in a CI check.
- [ ] 7.1 Replace hex colour literals with tokens; verify a lint that finds no hex literal outside the token file and an unchanged dark-theme screenshot.
- [ ] 7.2 Add per-kind clip colour tokens, the colour-blind-safe preset and contrast-based label colour; verify an axe contrast check passes for every preset and a test that colours persist after restart.
- [ ] 7.3 Add Settings → General (language, notifications) and Settings → Appearance (clip colours); verify UI tests.
- [ ] 8.1 In the built app on macOS and Windows: switch between en, de, ja and ar with a project open; verify panels, dialogs, menus and the tray strings change without restart and the timeline stays left …
- [ ] 8.2 In the built app on macOS and Windows: apply each preset and press split, export and fullscreen; verify each triggers and no OS shortcut is captured.
- [ ] 8.3 Measure cold start to Home with the localization runtime loaded on both reference machines; verify it stays ≤ 1.5 s and record the number in design.md Results.

#### Project document (`add-project-document`)

- [ ] 1.1 Write `docs/spec/project-schema-v1.md`: every track and item field with type, unit, range, default and required flag, checked line by line against docs/spec/document-model.md; owner review; …
- [ ] 2.4 Fuzz the JSON reader and batch apply (`cargo fuzz`, 30 min per target in CI nightly); verify no panics, only structured errors.
- [ ] 4.1 Implement bundle create/open/close with folder sanitisation and collision suffixes; verify table tests for the sanitisation rules (including Windows reserved names `CON`, `NUL`, `COM1`, which get …
- [ ] 4.3 Build the crash harness: a child process applies random batches and is killed at random points (including inside write/flush/rename via failpoints) 1,000 times per OS; verify every reopen yields …
- [ ] 4.5 Implement OS advisory locking with holder info and stale takeover; verify second-writer and stale-lock scenarios with two real processes on both OSes.
- [ ] 5.1 Implement library location (defaults, setting, env var override, network-volume refusal); verify on both OSes with a local folder and an SMB share.
- [ ] 5.2 Implement listing via `cache/index.json` with fallback parse and damaged-bundle reporting, rename, duplicate and move to Trash/Recycle Bin; verify each library scenario on both OSes.
- [ ] 6.1 Run the performance suite (5,000-item open ≤ 200 ms; 1,000 single-op batches p95 ≤ 10 ms; 10,000-revision project open and prune times) on both reference machines; record numbers in design.md …
- [ ] 6.2 Provide `ove-doc` test CLI (create, list, apply-ops-json, history, undo, redo, restore) used by later changes' tests; verify an end-to-end script exercising every command passes on both OSes in …

#### Semantic media search (`add-semantic-media-search`)

- [ ] 1.1 Confirm the weight and tokenizer licences at a pinned revision and record them in design.md; verify the owner signs off. _Apply note: licences checked and recorded (design.md "Model and tokenizer …
- [ ] 1.2 Export the image encoder (half precision and 8-bit) and the 8-bit text encoder with our own scripts, add their manifest to `ove-models`; verify cosine ≥ 0.99 against the reference implementation …
- [ ] 3.1 Implement best-frame-per-shot ranking, calibrated confidence, suggested windows and "more like this"; verify recall@5/@10 and MRR on the labelled set and record them in design.md Results. _Apply …
- [ ] 3.3 Measure query latency at 10,000 and 100,000 rows on both OSes; verify it is ≤ 50 ms at 100,000 rows. _Apply note: Windows measured (18 ms at 100,000 rows, design.md Results). Open: macOS._
- [ ] 7.1 In the built app on macOS and Windows: install the model with consent, index 10 hours of footage, search, drag results; verify results appear within 300 ms and record indexing throughput and …
- [ ] 7.2 Run an agent session over MCP on both OSes that searches, pastes hits into `timeline.tsx` and organises media; verify every step is one revision and the project opens correctly afterwards.

#### Settings and templates (`add-settings-and-templates`)

- [ ] 1.3 Choosing another library folder from Settings (environment variable today).
- [ ] 1.4 Installing the command line into PATH from Settings.

#### Speakers and caption tools (`add-speakers-and-caption-tools`)

- [ ] 1.1 Review the licences of the candidate speaker-model weights and pin one model with its SHA-256 and size; verify the licence review is recorded in design.md and the model downloads through the …
- [ ] 1.2 Implement window embeddings over speech cells, per-file clustering and per-word labels, cached by content identity; verify DER at most 15% on the 2-speaker 10-minute fixture and record the speed …
- [ ] 1.3 Implement cross-file matching with optimal assignment and centroid updates; verify the same person in 3 files gets 1 speaker and two analysis orders give identical labels.
- [ ] 1.4 Add the project speaker list and per-media speaker corrections to the document with migration, projection header printing and apply; verify round-trip, migration and merge tests and the …
- [ ] 1.5 Add speaker runs to the timeline transcript; CLI `ove speakers` and MCP `identify_speakers`, documented in `docs/cli/`; verify CLI and MCP contract tests including the unknown-speaker refusal.
- [ ] 1.6 Audio panel Speakers section (rename, recolour, merge, split, threshold) and speaker tint on waveforms; verify UI tests for each action and that each action is one revision.
- [ ] 2.1 Add segmentation settings (words, characters, lines, gap, case) with the renderer-based fit check and the gap and overlap pass; verify golden tests at 9:16 and 16:9 and the impossible-limit …
- [ ] 2.2 Expose the settings in the Captions panel, `ove audio captions` flags from docs/spec/cli.md and `caption_from_transcript` options; verify CLI and MCP tests and the docs examples.
- [ ] 2.3 Implement the SRT and WebVTT parser with encoding detection, and import as one revision; verify a fixture corpus (CRLF, BOM, Windows-1252, styling tags, hours above 99, broken time line).
- [ ] 2.4 Implement SRT and WebVTT export with optional WebVTT word timestamps; CLI `ove captions import|export`, MCP `import_subtitles` and `export_subtitles`, panel buttons; verify the round-trip and …
- [ ] 3.1 Render gallery previews with `ove-render`, cached per preset and aspect, and remove CSS previews; verify a golden test that preview frames equal export frames.
- [ ] 3.2 Add optional per-word styles (colour, scale, emphasis) to caption word timings, `timeline.d.ts`, the renderer and the Inspector; verify schema round-trip, the out-of-range warning and golden …
- [ ] 3.3 Implement `translate_captions` through the connected agent with id validation, one retry and character-share word timing; CLI `ove captions translate`; verify mock-agent tests for success, wrong …
- [ ] 4.1 In the built app on macOS and on Windows: analyse a 3-file podcast, check speakers match across files, rename and recolour a speaker, and see the waveform tint; verify each action appears in …
- [ ] 4.2 In the built app on both OSes: build captions with a 2-line limit, import an SRT, translate a track through the assistant, export SRT and WebVTT; verify the exported files open in a common video …
- [ ] 4.3 An external agent over MCP renames a speaker through `timeline.tsx`, styles a keyword and exports subtitles; verify the changes appear live in the open app.

#### Timeline projection (`add-timeline-projection`)

- [ ] 1.1 Write `docs/spec/projection-format.md`: header layout, element and attribute order per item type, number and string printing rules, default omission, literal grammar, diagnostic codes; verify …
- [ ] 2.1 Implement the printer (header, tracks, items, attribute order, number/string rules, default omission); verify golden tests pass byte-for-byte on macOS and Windows.
- [ ] 3.3 Property test round trip (10,000 generated documents): `parse(print(D)) == normalise(D)` and print idempotence; verify passes on both OSes.
- [ ] 3.4 Fuzz the parser (nightly, 30 min); verify no panics and every input yields a result or diagnostics.
- [ ] 5.1 Implement `src` resolution and new-path registration (`awaiting-probe`, de-duplicated names); verify the media reference scenarios with real files on both OSes, including `~/` and `..` paths and …
- [ ] 6.1 Implement `ove source print|check|apply`, `verify`, `history`, `undo [rev]` with project resolution, `--json`, exit codes and lock-held refusal; verify a CLI integration test suite runs each …
- [ ] 7.1 Concurrency soak: one process applies random GUI-style batches while another prints, edits and applies projections for 30 minutes; verify zero lost edits (checked against an oracle model) and …
- [ ] 7.2 Performance: 5,000-item print ≤ 100 ms and one-item check + apply ≤ 150 ms on both reference machines; record numbers in design.md Results.

#### Timelines nesting and multicam (`add-timelines-nesting-and-multicam`)

- [ ] 1.1 Add the timeline entity, track `timelineId`, invariants and the migration to `tl_main`; verify a migration test opens every existing corpus bundle and renders identical golden frames.
- [ ] 1.2 Per-timeline projection files and scoped apply in `ove-projection`, with `--timeline` on `ove source` and the MCP parameter; verify property: a scoped apply never changes another timeline (10,000 …
- [ ] 1.3 Document the layout in `docs/spec/document-model.md` (Bundle layout) and `docs/spec/projection-format.md`; verify docs examples run in CLI integration tests.
- [ ] 2.1 `nest` item type with `nest.timeline.exists` and `nest.acyclic` (depth ≤ 8) and refused timeline removal; verify invariant unit tests for each refusal.
- [ ] 2.2 Recursive evaluation in `ove-render` with a cache per child timeline and subtree revision; verify golden frames for nested content and a benchmark with 3 levels recorded in Results.
- [ ] 2.3 Nest and flatten planners in `ove-edit` that keep ids and warn on lost nest properties; verify property: flatten after nest is render-equivalent to the original.
- [ ] 2.4 Tab bar, double-click to open a nest, per-timeline view state; verify UI tests that opening and switching tabs creates no revision.
- [ ] 3.1 Multicam timeline kind, member roles and labels, `multicam` program item and `multicam.angle.exists` invariant; verify unit tests and golden round trip.
- [ ] 3.2 Group creation using `sync_items` from `add-audio-intelligence`, with confidence report; verify a fixture with three synced cameras and one unrelated file.
- [ ] 3.3 Angle-switch planner with coverage refusal and joins only at planner seams; verify property: switching keeps program timing, and switch then switch back restores the original items.
- [ ] 3.4 Multicam viewer grid with click and number-key switching; `ove multicam create|switch|show` and MCP tools; verify UI tests, CLI integration tests and an MCP contract test.
- [ ] 4.1 `ove version fork --as-timeline` and `ove version port` using the 3-way merge; verify properties: a port with no fork edits creates no revision; conflicts follow the chosen preference.
- [ ] 4.2 Timeline action "save range as media" with optional replace, using the range render from `extend-export-formats-and-queue`; verify an SSIM check of the rendered clip against an export of the same …
- [ ] 5.1 In the built app on macOS and Windows: create a second timeline, nest and flatten, a three-camera multicam edit with angle switches, fork and port, save range as media; verify each behaves as …
- [ ] 5.2 Agent round trip: an MCP agent edits `timelines/<id>.tsx` while the user edits the main timeline for 10 minutes; verify zero lost edits and no cross-timeline changes.

#### Transcript editing (`add-transcript-editing`)

- [ ] 1.2 Enable GPU recognition builds (Metal on macOS, Vulkan on Windows) with a runtime probe and CPU fallback, and add the "accurate" model option behind download consent; verify realtime factor per …
- [ ] 2.3 Property test: after a cut, the remaining source words in timeline order equal the transcript minus the selected words (10,000 generated cases); verify it passes on both OSes. Windows: …
- [ ] 2.4 Audio test with the synthetic speech fixture: remove a known word, export, transcribe again; verify the word is gone, its neighbours remain, and the seam peak meets the scenario limit.
- [ ] 3.1 Implement speech masks with the chosen runtime, cached in the bundle, and the relative-level dead-air rule with minimum pause and padding; verify the silence/music-bed fixture and record …
- [ ] 5.1 CLI commands `ove transcript`, `ove transcript search`, `ove edit remove-words`, `ove edit remove-silence` with `--json` and exit codes, documented in `docs/cli/`; verify CLI integration tests …
- [ ] 5.6 The shipped `ove` CLI is built without the `speech` feature (gate 2, 2026-11-27): `transcribe_media` and `ove transcript transcribe` route through the running app over the control link; with no …
- [ ] 6.1 In the built app on macOS and on Windows: transcribe a 10-minute interview, cut words from the panel, remove pauses, undo and redo, export; verify the export plays with no clicks at seams and …
- [ ] 6.2 An external agent over MCP reads the transcript, removes fillers and dead air with dry runs first, then applies; verify the edits appear live in the open app and can be undone.
- [ ] 6.3 Performance: cut planning for 200 removals on a 1-hour interview under 1 s on both reference machines; record the numbers in design.md Results.

#### Viewer interaction and text fills (`add-viewer-interaction-and-text-fills`)

- [ ] 1.1 Implement `layer_geometry(doc, t)` in `ove-render::eval` from the compositor's layer data; verify the property test (quad contains point ⇔ rendered alpha > 0 for ≥ 99.5% of sampled points) on …
- [ ] 2.1 SVG overlay layer over the viewer rectangle on every viewer backend; verify it lines up with the frame within 1 screen pixel on macOS and on the Windows stream backend. (Windows stream backend: …
- [ ] 2.3 Tilt handles for text; verify a UI test that one tilt drag creates one revision. (Waits for `transform.rotationX/Y`, task 4.1.)
- [ ] 3.3 Full-screen viewer with floating controls and Esc exit; verify a UI test on both operating systems. (UI suite and the built app on Windows pass; macOS open.)
- [ ] 4.1 Add `textFill`, `footageMatteColor`, `transform.rotationX`, `transform.rotationY` and `textSpans` to the schema, projection and `timeline.d.ts`; verify projection round-trip tests and range …
- [ ] 4.2 Footage fill (stencil pass) and inverted fill (difference blend) on CPU and GPU; verify golden frames for both fills and the nothing-below scenario.
- [ ] 4.3 Projective draw on CPU and GPU and tilt rendering; verify corners within 0.5 px of the analytic result and quad-to-alpha IoU ≥ 0.98.
- [ ] 4.4 Per-word spans combined with word animations, with out-of-range drop and `check` warning; verify golden frames and the shortened-text scenario.
- [ ] 4.5 Document the new attributes in `docs/spec/projection-format.md`, `docs/spec/timeline.d.ts` and `ove docs`; verify the typings drift check passes.
- [ ] 5.1 Spike: build ThorVG through dotlottie-rs on macOS arm64 and Windows x64 with cargo-deny passing; verify CI builds on both and record build time and binary size in Results. (Windows x64 built, …
- [ ] 5.2 `lottie` item type in `ove-graphics` with direct frame rendering, cache by asset, frame and size, `speed`, `loop`, `holdLast` and colour slots; verify byte-identical repeat renders and ≤ 4 ms per …
- [ ] 5.3 Lottie import and `check` diagnostics for unsupported features and corrupt files; verify the licence-checked corpus scores SSIM ≥ 0.98 against reference PNGs and the corrupt-file refusal.
- [ ] 5.4 Mark add-motion-graphics task 1.5 as covered by this change; verify the task list references this change.
- [ ] 6.1 Built app on macOS and Windows: select by click, move, rotate, crop and tilt a title with handles, turn on guides, play full screen at 1.25×, import and play a Lottie file, export; verify one …

#### Workspace modes and background access (`add-workspace-modes-and-background-access`)

- [ ] 1.1 Add the four layout presets, splitters with per-preset sizes in preferences, and maximise/restore; verify UI tests for size memory per preset and maximise twice.
- [ ] 1.2 Throttle native viewer rect updates during splitter drags to one per animation frame, and freeze the frame on the stream backend while dragging; verify frame drops during a scripted drag and …
- [ ] 1.3 Suggest the Vertical preset once for 9:16 projects; verify a UI test for accept and decline.
- [ ] 2.1 Add the full-screen viewer mode with floating controls, auto-hide and Esc; verify a UI test that the playhead is the same on exit.
- [ ] 2.2 Add the transport rate command with 0.5, 1, 1.25, 1.5 and 2, its control-link method, and the rate indicator; verify unit tests for timing at each rate and a control-link test.
- [ ] 2.3 Choose and add a licence-approved pitch-kept time stretcher, or mute audio at non-1× rates with a notice; verify the licence gate and an audio test at 1.5×.
- [ ] 3.1 Add the background-mode setting, tray icon and menu, web view teardown on close and the macOS accessory policy; verify on both OSes that `ove app context` works with the window closed and quit …
- [ ] 3.2 Add `background: true` to the control-link `open` method and `ove app start --background`; verify CLI tests for open, edit, reopen with window, and lock-held refusal.
- [ ] 3.3 Add Pause agent access with refusal of write methods; verify a control-link test for paused and resumed.
- [ ] 3.4 Add finish notifications with the General switch; verify notification calls in tests for export and generation success and failure, and none when switched off.
- [ ] 3.5 Document background mode and the new CLI flag in `docs/cli/`; verify the examples run in the CLI tests.
- [ ] 4.1 Adopt the aspect silently when never chosen; show the inline keep/switch prompt otherwise, with Don't ask again; verify UI tests for both paths and one-step undo.
- [ ] 4.2 Return an `aspectMismatch` hint from CLI and MCP imports; verify a CLI test and an MCP contract test.
- [ ] 5.1 Rebuild the welcome as language, assistant and "the editor you know" screens that set preset and layout locally; verify an e2e first-run test on a clean profile and that no request carries the …
- [ ] 5.2 Add "Show me" spotlights with anchors and prepare steps, with outline-only mode over the native viewer; verify screenshot tests per platform.
- [ ] 6.1 Capture the web view snapshot and composite the viewer frame; add preview with blur on by default, crop, save folder and copy; verify the saved image has the viewer region blurred by default and …
- [ ] 6.2 Add the MCP `report_problem` draft that opens in the dialog; verify an MCP test that nothing is saved before the person acts.
- [ ] 6.3 Add bundled what's-new slides with `lastSeenVersion` and "Try it" links; verify upgrade shows them once and a fresh install shows none.
- [ ] 6.4 Add the local Activity and Usage view from revisions and the cost ledger; verify totals match per-turn costs in a test project.
- [ ] 6.5 Add the Settings → Storage pane frame that lists entries registered by other changes; verify a UI test with a stub entry.
- [ ] 7.1 Add the light token set and Same as system, with clip label contrast recomputed; verify the axe contrast check passes in both themes and a test that an OS theme change applies without restart.
- [ ] 8.1 In the built app on macOS and Windows: close the window in background mode, have an MCP agent open a project and edit it, see the tray entry, pause access, then reopen the window; verify each …
- [ ] 8.2 In the built app on macOS and Windows: play 4K media in the full-screen viewer at 1× and 1.5×; verify frame drops and record them in design.md Results.
- [ ] 8.3 Measure idle RAM with no window in background mode on both reference machines; verify ≤ 120 MB and record it.
- [ ] 8.4 First run on clean profiles on both OSes, timed from start to first export; record the time in Results.

#### Extend AI generation actions (`extend-ai-generation-actions`)

- [ ] 1.1 Define the catalog schema and migrate today's 10 models into the embedded catalog; verify a test that every current CLI and MCP generation call produces the same request body as before.
- [ ] 1.2 Implement signature verification, schema-version gating, domain allow-list checks and the load order (embedded, cached, remote, once a day); verify unit tests for good, tampered, wrong-key, …
- [ ] 1.3 Implement request templates and output pointers; verify golden tests that turn each catalog entry into its request body against a stand-in server.
- [ ] 1.4 Add the catalog signing step to release CI and the Settings controls (refresh off, local file, extra trusted key); verify a CI dry run signs and the app accepts the signed file.
- [ ] 1.5 Document the catalog format in `docs/spec/generation-catalog.md`; verify the schema in the doc is generated from the code with a drift check.
- [ ] 2.1 Verify every (inferred) provider endpoint and upload flow against current provider documentation and record the result in design.md; verify by a stand-in contract test per endpoint built from …
- [ ] 2.2 Implement `refs`, tag validation, uploads with the content-hash cache and lineage in `data.generated`; verify the two-references, missing-reference and upload-reused scenarios against a stand-in …
- [ ] 2.3 Implement preprocessing through range export (trimmed range, timeline span, downscale, transcode, cleanup); verify the trimmed-range and timeline-span scenarios by probing the uploaded files.
- [ ] 2.4 Implement price rules, the spend ledger and budgets with the confirmation rule; verify unit tests per price rule and the agent-over-budget and ledger scenarios.
- [ ] 3.1 Implement the action table and take / replace / audio-lane placement; verify the take, replace-keeps-edits and provider-failure scenarios against stand-in servers, each as one revision with one …
- [ ] 3.2 Implement upscale, reframe / extend, lip sync, prompt edit, rerun and draft to enhance; verify a stand-in test per action.
- [ ] 3.3 Implement video to sound effects, video to music, dubbing (polled), voice cleanup, voice changer and voice clone with consent; verify a stand-in test per action and the clone-without-consent …
- [ ] 3.4 Implement AI transitions (gap and cut, fit by speed or trim, take fallback); verify the gap-by-trim, gap-too-long and gap-filled-meanwhile scenarios; the fitted duration equals the gap to the …
- [ ] 4.1 Add `ove generate action|transition|models --refresh`; verify CLI integration tests including exit codes and the unknown-item error.
- [ ] 4.2 Add MCP `ai_clip_action`, `generate_transition` and catalog-driven `list_models` in the tool registry with quote and confirm; verify MCP contract tests including a refused unconfirmed call.
- [ ] 4.3 Rebuild the Generate panel from capabilities with the mention picker; add the timeline AI submenu, the Inspector AI section and take-lane show / hide; verify UI tests for unsupported-mode hiding …
- [ ] 4.4 Update `docs/cli/` generation pages and the agent guide with actions, transitions, budgets and takes; verify their examples run in the CLI integration tests against stand-ins.
- [ ] 5.1 In the built app on macOS and Windows with real keys: upscale a clip as a take, replace with a reframe, generate a transition in a gap, add video-to-sound-effects; verify placements, undo and the …
- [ ] 5.2 Agent path on both OSes: an MCP client runs an action within budget, then one over budget that waits for the person's confirmation; verify both outcomes.
- [ ] 5.3 Weekly live smoke test with a maintainer key runs once against every catalog action; record pass / fail and estimate-versus-reported cost in design.md Results.

#### Extend export formats and queue (`extend-export-formats-and-queue`)

- [ ] 1.1 Enable the HEVC, ProRes, DNxHD/DNxHR, libvpx-vp9, libopus and hardware AV1 encoders and the MOV, Matroska, WebM, iPod, WAV and FLAC muxers in `tools/ffmpeg/build.sh` for macOS and Windows; verify …
- [ ] 1.2 Add a run-time encoder inventory to `ove doctor`; verify it lists the expected encoders on the macOS and Windows reference machines. Open: implemented and checked on Windows (see design.md …
- [ ] 2.3 Implement ProRes (all profiles), DNxHR (all profiles), HEVC 8/10-bit, VP9 and hardware AV1 encoding paths; verify an ffprobe matrix test (codec, profile, pixel format, colour tags) and luma SSIM …
- [ ] 2.4 Implement alpha export for ProRes 4444 and VP9 with a transparent canvas; verify the alpha scenarios with a text-only timeline. Open: ProRes 4444 alpha verified; VP9 alpha needs libvpx and the …
- [ ] 6.1 In the built app on macOS and Windows: export ProRes 422 HQ, DNxHR HQ, HEVC 10-bit (where an encoder exists), VP9 WebM, ProRes 4444 with alpha and 24-bit WAV from the sample project; verify each …
- [ ] 6.2 In the built app on both OSes: queue three exports, quit, reopen; verify all finish, and record encode speed (× realtime) per codec at 1080p in design.md Results. Open: Windows half done (e2e …
- [ ] 6.3 Agent path: an MCP client queues an export, polls `job_status`, and cancels a second one; verify on both OSes. Open: Windows half done (e2e flow "agent export"); macOS half not available here.

#### Fix render and edit correctness (`fix-render-and-edit-correctness`)

- [ ] 1.3 Make the effect golden tests compare with a tolerance (max channel difference ≤ 1) and run them on macOS, Windows and Linux; verify `cargo test -p ove-render` passes on all three. (Implemented; …
- [ ] 3.1 Enable NVENC, AMF and QSV encoders (with their MIT headers / dispatcher) on Windows and OpenH264 on both systems in `tools/ffmpeg/build.sh`; extend `check-license.sh`; verify the licence check …
- [ ] 3.2 Record the size change in `sizes.txt` and the README; verify the installer stays within 60 MB. (Needs the rebuild from 3.1.)
- [ ] 3.3 Export with each encoder forced on the Windows test machine and with all hardware encoders disabled; verify H.264 output and no fallback warning while OpenH264 is present. (Needs the rebuild from …
- [ ] 6.1 In the built app on macOS and Windows: render the blend-mode fixture, split and trim a reversed, sped-up, keyframed clip, export with the hardware encoder disabled, close the app during a …

#### Harden for alpha (`harden-for-alpha`)

- [ ] 4.2 Desktop viewer uses the GPU HDR path (`OutputFormat::DisplayHdr` + `upload_with_transfer`). HDR already displays correctly through the CPU path; needs verification on macOS/Windows hardware …
- [ ] 6.5 One green CI run on all three OSes (blocked: GitHub Actions jobs do not start on this account).

#### Improve interchange and packaging (`improve-interchange-and-packaging`)

- [ ] 1.1 Extend the interchange model with transform, crop, opacity, volume in dB, fades, keyframes, enabled and source timecode; add source timecode to the media probe if `add-audio-intelligence` has …
- [ ] 1.2 Write the full item under `metadata.ove` in OTIO and prefer it on import, with native fallback and report; verify the round-trip and extra-data-stripped scenarios.
- [ ] 2.1 Add target and version to the FCPXML writer with per-target conversion tables (position, scale, rotation, crop, compound references for one-sided use, retime maps, keyframe offsets, volume dB); …
- [ ] 2.2 Add Basic Motion, Crop, Opacity and Audio Levels to the FCP7 XML writer; verify golden XML tests.
- [ ] 2.3 Measure the conversion factors by round trips in DaVinci Resolve 19/20 and Final Cut Pro 11 and record them in `docs/cli/interchange.md` with a manual checklist per editor release; verify the …
- [ ] 2.4 Read the extended properties back in the FCPXML, FCP7 XML and OTIO importers; verify round-trip tests within the stated tolerances for each format.
- [ ] 3.1 Make the report aware of format, target and version, with counts and example names; verify the report-lists-effects and nothing-lost scenarios.
- [ ] 3.2 Add `--target` and `--version` to `ove timeline export`, `target` and `version` to MCP `export_timeline` / `import_timeline`, and the pickers plus report to the export dialog; verify CLI, MCP …
- [ ] 4.1 Implement the packaging job (space check, `.partial` staging, bundle copy, content deduplication with full-hash confirmation, one relink batch in the copy, rename); verify the opens-elsewhere (on …
- [ ] 4.2 Implement trim to used with handles through the export pipeline, proxies and zip options; verify the trimmed package scenario.
- [ ] 4.3 Implement the package report, missing-media handling and strict mode; verify the missing-file and strict scenarios.
- [ ] 4.4 Add `ove project package`, MCP `package_project`, File → Package Project with progress in the Exports panel; verify CLI, MCP and UI tests including the destination-exists refusal; document in …
- [ ] 5.1 In the built app on macOS and Windows: export the sample project for Resolve and open it in DaVinci Resolve; on macOS also export for Final Cut Pro and open it there; verify framing, levels and …
- [ ] 5.2 On both OSes: package a project with external media, copy it to the other OS, open it; verify no offline media and record packaging speed (MB/s) in design.md Results.

#### Unify agent tool layer (`unify-agent-tool-layer`)

- [ ] 8.1 On built apps on macOS and Windows: - Claude Code connects through `ove mcp --project`, makes 20 edits without printing again, and undoes its own changes, while the person's edits remain. - …
- [ ] 8.2 On both OSes, a full generation flow: agent quote, then price card, then approval, then placeholder fill, then undo. Record timings in Results.
- [ ] 8.3 Prompt-cache check: the in-app cache hit rate across 10 turns is within 5% of the rate before this change. Record the numbers in Results.
