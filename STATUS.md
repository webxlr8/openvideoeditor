# Project status

What is done and what is still open, on the `dev` branch. Updated 2026-12-13 (branch `claude/macos-complete`, the
macOS round on an Apple M4).

The feature table and the list of open tasks at the end come from the OpenSpec task lists
(`openspec/changes/*/tasks.md`): a task is ticked there when it is built and verified. Run
`python tools/status.py` to recount after a task list changes.

Legend: ✅ done · 🟡 in progress or partly done · ⬜ not started · 🔒 blocked on the owner or on hardware.

## Platforms

- ✅ **Windows 11 x64**: the supported platform today. Built, packaged and tested on GitHub's Windows runners and on
  the development PC.
- 🟡 **macOS 14+ (Apple silicon)**: built, packaged and tested on an Apple M4 (2026-12-13): the whole Rust workspace
  (1,546 tests), the UI tests, the model tests, the long and timing-sensitive tests, and the packaged app by hand
  (viewer, playback, export, feedback screenshot, background mode). The .dmg is 46.7 MB and every shipped library is
  built for macOS 14. Unsigned until the owner's Apple Developer ID arrives. Open on macOS: the GPU performance budgets
  on an integrated GPU, the memory budget with 4K media, and the hands-on checks still listed below.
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
- [ ] 🔒 Owner's answer: gate the alpha.2 tag on Windows CI only, or wait for the macOS fixes of 2026-12-13 to be on
      `dev` and ship a macOS .dmg too
      Recommendation (2026-12-14, after the macOS fixes merged into `dev` and a macOS release candidate was checked by
      hand): tag alpha.2 **Windows-only, as its notes already say**, and give Mac testers the unsigned .dmg privately
      (the build in `OpenVideoEditor-macOS-output`, with SHA256SUMS) rather than on the release page. Reasons: CI is
      green on both systems; the macOS candidate passed the hands-on checks (exports, queue across a quit, agent
      path, 4K full screen with 0 drops, background mode, cold start 0.45 s, .dmg 47 MB); but it is unsigned, and on
      macOS 15 and later an unsigned download opens only through System Settings → Privacy & Security → "Open
      Anyway", which is a poor first step on a public page; and its memory is over budget (342 MB with a 4K project,
      165 MB after closing into background mode), like Windows. Ship the .dmg publicly once the Apple Developer ID
      signs and notarises it (task 1.4 of add-distribution).
- [ ] Push the tag `v0.1.0-alpha.2`; the release workflow builds, tests and drafts the pre-release
- [ ] 🔒 Owner publishes the draft release

## Recently finished (macOS round, 2026-12-13)

- [x] macOS build: LGPL FFmpeg 9.0.2 with VideoToolbox for macOS 14; dav1d, libvpx and opus built from pinned sources
      (Homebrew's bottles would only load on the build machine's macOS); their licences ship; the bundler refuses any
      library built for a newer macOS
- [x] macOS fixes: ProRes 4444 decodes in software (VideoToolbox's chroma is wrong for it); Settings installs the
      command line with the system password prompt; agents open in Terminal without an automation permission; the
      Claude Desktop extension carries every library; background mode leaves the Dock and the window comes back from
      the Dock, Finder or `ove app open`; finish notifications through the notification centre; feedback screenshots
      with the video frame; speech recognition on Metal (2x the CPU)
- [x] Release builds work again (appindicator on the Linux build host); nightly tests `dev`; yanked crates replaced
- [x] i18n: string check in CI, dev-only pseudo-locales, projection byte identity across languages
- [x] Measurement tools for macOS: `tools/idle-memory.py`, `tools/cold-start.py`, `tools/speaker-fixture/make-fixture.py`

## Earlier round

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

- [ ] 🔒 The Windows halves of the "on macOS and Windows" checks (a Windows PC; the macOS halves ran on the M4)
- [ ] 🔒 Live API keys to verify generation, stock search and voice cloning against the real services
- [ ] 🔒 Code signing certificates (Windows, Apple) and the update-signing key: unsigned builds make SmartScreen warn
      and have no in-place updates
- [ ] 🔒 Licence decisions: SigLIP 2 weights (semantic search), DirectML, SVT-AV1; OpenH264 (left out for now)
- [ ] 🔒 Owner reviews: project schema and projection format specs; real camera footage for the decode tests
- [ ] 🔒 Owner's sign-off of the desktop-shell gate decision (task 6.3a, awaiting owner sign-off; the record is in its
      design.md)
- [ ] Memory budget (250 MB with a project open): a hard gate for alpha.3 and the public alpha

## Features

<!-- Generated below by tools/status.py: do not edit by hand. -->

Tasks across all changes: **566 done**, **131 open**.

| | Feature area | Change | Done | Open |
| --- | --- | --- | ---: | ---: |
| 🟡 | Agent chat context and activity | `add-agent-chat-context-and-activity` | 12 | 2 |
| 🟡 | Agent CLI and MCP | `add-agent-cli-and-mcp` | 11 | 3 |
| 🟡 | Agent skills and connectors | `add-agent-skills-and-connectors` | 15 | 4 |
| 🟡 | AI generation | `add-ai-generation` | 5 | 1 |
| 🟡 | Audio intelligence | `add-audio-intelligence` | 19 | 3 |
| 🟡 | Audio mixing and monitoring | `add-audio-mixing-and-monitoring` | 22 | 2 |
| 🟡 | Background tasks and media derivatives | `add-background-tasks-and-media-derivatives` | 21 | 3 |
| ✅ | Captions | `add-captions` | 5 | 0 |
| ⬜ | Color management and subject mattes | `add-color-management-and-subject-mattes` | 0 | 19 |
| 🟡 | Desktop shell and native preview | `add-desktop-shell-and-native-preview` | 26 | 14 |
| 🟡 | Distribution | `add-distribution` | 3 | 2 |
| 🟡 | Edit planners and links | `add-edit-planners-and-links` | 23 | 2 |
| ✅ | Effects and color | `add-effects-and-color` | 5 | 0 |
| 🟡 | GPU compositor and scopes | `add-gpu-compositor-and-scopes` | 20 | 5 |
| 🟡 | Local agents and onboarding | `add-local-agents-and-onboarding` | 21 | 2 |
| 🟡 | Markers keyframe lanes and versions | `add-markers-keyframe-lanes-and-versions` | 20 | 1 |
| 🟡 | Model runtime | `add-model-runtime` | 18 | 5 |
| ✅ | Motion graphics | `add-motion-graphics` | 5 | 0 |
| 🟡 | Preferences i18n and keymaps | `add-preferences-i18n-and-keymaps` | 22 | 9 |
| 🟡 | Project document | `add-project-document` | 23 | 3 |
| 🟡 | Semantic media search | `add-semantic-media-search` | 14 | 5 |
| 🟡 | Settings and templates | `add-settings-and-templates` | 4 | 2 |
| 🟡 | Speakers and caption tools | `add-speakers-and-caption-tools` | 15 | 3 |
| ✅ | Text animations and fonts | `add-text-animations-and-fonts` | 3 | 0 |
| 🟡 | Timeline projection | `add-timeline-projection` | 22 | 3 |
| 🟡 | Timelines nesting and multicam | `add-timelines-nesting-and-multicam` | 15 | 1 |
| 🟡 | Transcript editing | `add-transcript-editing` | 23 | 3 |
| 🟡 | Viewer interaction and text fills | `add-viewer-interaction-and-text-fills` | 18 | 5 |
| 🟡 | Workspace modes and background access | `add-workspace-modes-and-background-access` | 23 | 9 |
| 🟡 | Extend AI generation actions | `extend-ai-generation-actions` | 18 | 3 |
| 🟡 | Extend export formats and queue | `extend-export-formats-and-queue` | 34 | 5 |
| 🟡 | Fix render and edit correctness | `fix-render-and-edit-correctness` | 18 | 2 |
| 🟡 | Harden for alpha | `harden-for-alpha` | 30 | 2 |
| 🟡 | Improve interchange and packaging | `improve-interchange-and-packaging` | 12 | 5 |
| 🟡 | Unify agent tool layer | `unify-agent-tool-layer` | 21 | 3 |

Many open tasks are hands-on checks in the built app "on macOS and Windows": they wait for a Mac. Changes
marked ⬜ are planned (proposal, design and tasks written) but not started.

## Every open task

#### Agent chat context and activity (`add-agent-chat-context-and-activity`)

- [ ] 4.3b (macOS) Frame time under 16 ms for the 1,000-apply flood, measured in the built app on both systems (moved out of the jsdom unit test on 2026-11-28 because its wall-clock numbers depend on …
- [ ] 6.1b (macOS) On built apps on macOS and Windows: - mention an item and have the assistant edit it; - run Claude Code over MCP while the person watches the outlines and badge; - undo Claude Code's …

#### Agent CLI and MCP (`add-agent-cli-and-mcp`)

- [ ] 1.3b (macOS) Verify the link on macOS and Windows builds (endpoint file permissions on Windows: library ACL).
- [ ] 3.4b (macOS) "Install command line tool" in Settings (symlink into PATH on macOS; PATH entry on Windows) — change 13. Settings adds `ove` to the user's PATH on Windows (registry, then a …
- [ ] 3.5b (macOS) Launch Claude Code / Codex from the app in the project folder with the skill and MCP preconfigured — change 9.

#### Agent skills and connectors (`add-agent-skills-and-connectors`)

- [ ] 1.3 Send the skill index as a second cached system block, capped at 60 skills. Verify: - a test that the fixed prompt bytes are identical with 0 and 20 skills; - a measured cache hit rate across 10 …
- [ ] 3.3 Draft a skill from the sample project's finished cut and run it on the same media in a new project. Verify: `ove verify` diff of the two timelines within tolerance (record in Results). Open: …
- [ ] 5.1 On built apps on macOS and Windows, install the extension in Claude Desktop and connect Cursor through its link. Each client lists the editor's tools and makes one edit that appears in the open …
- [ ] 5.2b (macOS) On both OSes, install a catalog skill from a test catalog, export it to Claude Code, and invoke it there as a slash prompt. Record the results. Open: macOS.

#### AI generation (`add-ai-generation`)

- [ ] 1.4 Verify against the live provider APIs with real keys (OpenAI request shape unverified against current docs).

#### Audio intelligence (`add-audio-intelligence`)

- [ ] 5.1b (macOS) In the built app on macOS and Windows: sync a camera and a recorder with drift, check the result summary, play back across the whole length and confirm no audible echo at start and end; …
- [ ] 5.2b (macOS) In the built app on macOS and Windows: detect beats on a music clip, cut three clips to downbeats with "Snap to beats", denoise a noisy interview at 70, export, and confirm the exported …
- [ ] 5.3b (macOS) Run cargo fmt, cargo clippy -D warnings, cargo test, cargo deny check and the UI tests on all CI targets.

#### Audio mixing and monitoring (`add-audio-mixing-and-monitoring`)

- [ ] 7.1b (macOS) In the built app on macOS and Windows: import a long interview, see waveforms appear, drag gain lines, add volume keyframes, scrub, watch the meters, duck music under dialogue, and undo …
- [ ] 7.3b (macOS) Run cargo fmt, cargo clippy -D warnings, cargo test, cargo deny check and the UI tests on all CI targets.

#### Background tasks and media derivatives (`add-background-tasks-and-media-derivatives`)

- [ ] 7.1b (macOS) In the built app on macOS and Windows: play a 4K 10-bit clip for 60 s while indexing-like P3 tasks run; verify zero dropped frames caused by background work and record numbers in …
- [ ] 7.2b (macOS) Start an export during a heavy background load on both OSes; verify the export starts within 1 s.
- [ ] 7.3b (macOS) Import 200 files, skim them, build proxies, relink the folder, and reopen the project on both OSes; verify derived data is reused, the first skim tile shows within 16 ms of a pointer …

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

- [ ] 1.3b (macOS) Add GitHub Actions CI on `macos-15` (arm64) and `windows-2025` (x64): fmt, clippy, tests, cargo-deny, UI typecheck/lint/tests, debug app build; verify a PR shows all jobs green on both …
- [ ] 2.1 Build the real-media test matrix: list of files (ProRes 422 Proxy/LT/HQ/4444, DNxHR HQ in MXF, H.264 4K60, HEVC 10-bit 4:2:0 and 4:2:2, iPhone HEVC HDR VFR, AV1, VP9, audio-only AAC/PCM, a …
- [ ] 3.2b (macOS) Implement audio output with device-change handling (cpal); verify on both OSes by switching output devices during playback (manual test recorded in Results) and with a test for the …
- [ ] 4.1b (macOS) Scaffold the Tauri 2 app with React 19 + TypeScript + Vite UI; dark window, macOS hidden-inset title bar, window state persistence with off-screen clamping, 1024×640 minimum; verify the …
- [ ] 4.3b (macOS) Add single instance, "Open with", drag-and-drop onto window and Dock/taskbar routing; verify each scenario in specs/desktop-shell on both OSes.
- [ ] 5.2b (macOS) Implement viewer layering candidate 1 (under + transparent web view) on macOS and Windows with rect/scale sync from the UI; verify all placement scenarios (resize, display/scale change, …
- [ ] 5.3b (macOS) If candidate 1 fails any placement or performance scenario on an OS, implement candidate 2, then candidate 3, for that OS behind the same viewer interface; verify the same tests. Record …
- [ ] 5.4b (macOS) Wire playback into the viewer with transport UI (buttons, J/K/L, arrow-key step, Home/End, scrub bar, timecode entry, loop) and the diagnostics overlay; verify every media-playback …
- [ ] 6.1a (Windows) Run `ove-bench` and in-app playback for the full matrix on the macOS and Windows reference machines, with the UI idle and with a panel animating; record all numbers in design.md …
- [ ] 6.1b (macOS) Run `ove-bench` and in-app playback for the full matrix on the macOS and Windows reference machines, with the UI idle and with a panel animating; record all numbers in design.md Results …
- [ ] 6.3a (Windows) Write the gate decision in design.md (chosen layering per OS, unmet targets, follow-ups) and present it to the owner for sign-off before changes 5–7 start. Awaiting owner sign-off …
- [ ] 6.3b (macOS) Write the gate decision in design.md (chosen layering per OS, unmet targets, follow-ups) and present it to the owner for sign-off before changes 5–7 start.
- [ ] 6.4 Memory follow-up (2026-12-07, from the region breakdown in design.md "Committed memory by region after the 200-files flow"): on the CI runner mimalloc keeps 464 MB committed for 13 MB of live …
- [ ] 6.5 Memory follow-up (2026-12-07): on the CI runner the native heaps hold 187 to 195 MB after the 200-files flow (about 21 MB here). Attribute them (FFmpeg decoders of the derived-data tasks, …

#### Distribution (`add-distribution`)

- [ ] 1.4 Code signing and notarisation (owner's certificates).
- [ ] 1.5 In-place signed updates (Tauri updater with the owner's key).

#### Edit planners and links (`add-edit-planners-and-links`)

- [ ] 5.3b (macOS) Two-up viewer layout fed by the frame-grab path, latest request wins; verify a drag shows both frames within 100 ms on the reference machines (record numbers in Results).
- [ ] 6.2b (macOS) In the built app on macOS and Windows: ripple delete, insert, overwrite, slip, slide, roll, J and L cuts, undo of each; verify each is one undo step and the two-up view appears.

#### GPU compositor and scopes (`add-gpu-compositor-and-scopes`)

- [ ] 4.4a (Windows) Raise timeline preview to 1080p when the GPU backend is active; verify 0 dropped frames over 60 s for the four-layer project on the reference machines and record numbers in Results. …
- [ ] 4.4b (macOS) Raise timeline preview to 1080p when the GPU backend is active; verify 0 dropped frames over 60 s for the four-layer project on the reference machines and record numbers in Results.
- [ ] 7.1b (macOS) Built app on macOS and Windows: play a 4-layer 1080p project with grade and effects, key a green-screen clip with the sampler, read scopes; verify no dropped frames and record numbers in …
- [ ] 7.2a (Windows) Export 4K on both reference machines with each backend; verify GPU export ≥ 1.5× realtime and the CPU and GPU files match within the parity tolerance. Status (open): needs the …
- [ ] 7.2b (macOS) Export 4K on both reference machines with each backend; verify GPU export ≥ 1.5× realtime and the CPU and GPU files match within the parity tolerance. Open (macOS, 2026-12-13): on the …

#### Local agents and onboarding (`add-local-agents-and-onboarding`)

- [ ] 3.7 Each of the six agents run once by hand against a real install; results recorded here. Results (Windows 11, 2026-12-01, `ove-agents/examples/acp_probe.rs` with `ove mcp --project` on a throwaway …
- [ ] 4.2 Connect buttons for Codex, OpenCode, Hermes, Kimi and Grok as each command is checked against a real install. Done for Codex: `codex mcp add` / `codex mcp get` were run against codex-cli 0.101.0 …

#### Markers keyframe lanes and versions (`add-markers-keyframe-lanes-and-versions`)

- [ ] 5.1b (macOS) In the built app on macOS and Windows: marker review round trip with an MCP agent, keyframe lane edits, save and restore a version, agent-only undo; verify each behaves as specified and …

#### Model runtime (`add-model-runtime`)

- [ ] 1.2b (macOS) Run both models under the dynamically loaded ONNX runtime and the pure-Rust runtime on macOS and Windows; verify and record in design.md Results: loads yes/no, parity, real-time factor, …
- [ ] 1.3 Record the decision (D4) with the numbers; verify the owner signs off in the change notes. Recommendation recorded in design.md R4 (dynamically loaded runtime); waiting for the owner's sign-off.
- [ ] 5.1b (macOS) Clean-profile run in the built app on macOS and Windows: install a small and a large model with consent, run inference, remove both; verify the flows work and record download and load …
- [ ] 5.2b (macOS) Memory: with a large model loaded and then idle for 2 minutes, measure editor and worker RSS on both machines; verify the editor grows ≤ 50 MB during use and the worker has exited after …
- [ ] 5.3b (macOS) Installer size: verify the installer is unchanged within 1 MB of the previous release on both platforms.

#### Preferences i18n and keymaps (`add-preferences-i18n-and-keymaps`)

- [ ] 2.2b (macOS) Load the same locale files in the native shell with `{name}` substitution, and rebuild the app menu (native on macOS, in-window on Windows) on language change; verify a native unit test …
- [ ] 4.1 Extract strings area by area (Home, Editor panels, Inspector, Settings, dialogs, onboarding, menus); verify per area an `en` screenshot diff with no change and an `en-XA` screenshot with no plain …
- [ ] 4.2 Move CSS to logical properties and set `dir` from the locale, with left-to-right islands for timeline, ruler, waveforms, timecodes and transport; verify `ar-XB` screenshots and a UI test that …
- [ ] 5.1 Add es, pt-BR, de, fr, ja, zh-Hans and ar translations and record the reviewer per locale; verify the string check reports zero missing keys and zero placeholder mismatches.
- [ ] 5.2 Fix overflow found in de and ja screenshots; verify the overflow check passes on fixed-width controls.
- [ ] 6.4b (macOS) Generate the app menu accelerators (native on macOS, in-window on Windows) and the overlay from the keymap; verify a test that a rebind updates both.
- [ ] 8.1 In the built app on macOS and Windows: switch between en, de, ja and ar with a project open; verify panels, dialogs, menus and the tray strings change without restart and the timeline stays left …
- [ ] 8.2b (macOS) In the built app on macOS and Windows: apply each preset and press split, export and fullscreen; verify each triggers and no OS shortcut is captured.
- [ ] 8.3b (macOS) Measure cold start to Home with the localization runtime loaded on both reference machines; verify it stays ≤ 1.5 s and record the number in design.md Results.

#### Project document (`add-project-document`)

- [ ] 1.1 Write `docs/spec/project-schema-v1.md`: every track and item field with type, unit, range, default and required flag, checked line by line against docs/spec/document-model.md; owner review; …
- [ ] 5.1b (macOS) Implement library location (defaults, setting, env var override, network-volume refusal); verify on both OSes with a local folder and an SMB share.
- [ ] 6.1 Run the performance suite (5,000-item open ≤ 200 ms; 1,000 single-op batches p95 ≤ 10 ms; 10,000-revision project open and prune times) on both reference machines; record numbers in design.md …

#### Semantic media search (`add-semantic-media-search`)

- [ ] 1.1 Confirm the weight and tokenizer licences at a pinned revision and record them in design.md; verify the owner signs off. _Apply note: licences checked and recorded (design.md "Model and tokenizer …
- [ ] 1.2 Export the image encoder (half precision and 8-bit) and the 8-bit text encoder with our own scripts, add their manifest to `ove-models`; verify cosine ≥ 0.99 against the reference implementation …
- [ ] 3.1 Implement best-frame-per-shot ranking, calibrated confidence, suggested windows and "more like this"; verify recall@5/@10 and MRR on the labelled set and record them in design.md Results. _Apply …
- [ ] 7.1 In the built app on macOS and Windows: install the model with consent, index 10 hours of footage, search, drag results; verify results appear within 300 ms and record indexing throughput and …
- [ ] 7.2 Run an agent session over MCP on both OSes that searches, pastes hits into `timeline.tsx` and organises media; verify every step is one revision and the project opens correctly afterwards.

#### Settings and templates (`add-settings-and-templates`)

- [ ] 1.3b (macOS) Choosing another library folder from Settings (environment variable today).
- [ ] 1.4b (macOS) Installing the command line into PATH from Settings.

#### Speakers and caption tools (`add-speakers-and-caption-tools`)

- [ ] 1.2 Implement window embeddings over speech cells, per-file clustering and per-word labels, cached by content identity; verify DER at most 15% on the 2-speaker 10-minute fixture and record the speed …
- [ ] 4.1b (macOS) In the built app on macOS and on Windows: analyse a 3-file podcast, check speakers match across files, rename and recolour a speaker, and see the waveform tint; verify each action …
- [ ] 4.2b (macOS) In the built app on both OSes: build captions with a 2-line limit, import an SRT, translate a track through the assistant, export SRT and WebVTT; verify the exported files open in a …

#### Timeline projection (`add-timeline-projection`)

- [ ] 1.1 Write `docs/spec/projection-format.md`: header layout, element and attribute order per item type, number and string printing rules, default omission, literal grammar, diagnostic codes; verify …
- [ ] 3.4 Fuzz the parser (nightly, 30 min); verify no panics and every input yields a result or diagnostics.
- [ ] 5.1 Implement `src` resolution and new-path registration (`awaiting-probe`, de-duplicated names); verify the media reference scenarios with real files on both OSes, including `~/` and `..` paths and …

#### Timelines nesting and multicam (`add-timelines-nesting-and-multicam`)

- [ ] 5.1b (macOS) In the built app on macOS and Windows: create a second timeline, nest and flatten, a three-camera multicam edit with angle switches, fork and port, save range as media; verify each …

#### Transcript editing (`add-transcript-editing`)

- [ ] 1.2 Enable GPU recognition builds (Metal on macOS, Vulkan on Windows) with a runtime probe and CPU fallback, and add the "accurate" model option behind download consent; verify realtime factor per …
- [ ] 3.1 Implement speech masks with the chosen runtime, cached in the bundle, and the relative-level dead-air rule with minimum pause and padding; verify the silence/music-bed fixture and record …
- [ ] 6.1 In the built app on macOS and on Windows: transcribe a 10-minute interview, cut words from the panel, remove pauses, undo and redo, export; verify the export plays with no clicks at seams and …

#### Viewer interaction and text fills (`add-viewer-interaction-and-text-fills`)

- [ ] 2.1b (macOS) SVG overlay layer over the viewer rectangle on every viewer backend; verify it lines up with the frame within 1 screen pixel on macOS and on the Windows stream backend. Open: macOS.
- [ ] 3.3b (macOS) Full-screen viewer with floating controls and Esc exit; verify a UI test on both operating systems. Open: macOS.
- [ ] 5.2 `lottie` item type in `ove-graphics` with direct frame rendering, cache by asset, frame and size, `speed`, `loop`, `holdLast` and colour slots; verify byte-identical repeat renders and ≤ 4 ms per …
- [ ] 5.3 Lottie import and `check` diagnostics for unsupported features and corrupt files; verify the licence-checked corpus scores SSIM ≥ 0.98 against reference PNGs and the corrupt-file refusal. …
- [ ] 6.1b (macOS) Built app on macOS and Windows: select by click, move, rotate and tilt a title with handles, crop (video, image, code, Lottie; text and captions have none) a clip with its handles, turn …

#### Workspace modes and background access (`add-workspace-modes-and-background-access`)

- [ ] 1.2b (macOS) Throttle native viewer rect updates during splitter drags to one per animation frame, and freeze the frame on the stream backend while dragging; verify frame drops during a scripted drag …
- [ ] 3.1b (macOS) Add the background-mode setting, tray icon and menu, web view teardown on close and the macOS accessory policy; verify on both OSes that `ove app context` works with the window closed …
- [ ] 5.1 Rebuild the welcome as language, assistant and "the editor you know" screens that set preset and layout locally; verify an e2e first-run test on a clean profile and that no request carries the …
- [ ] 5.2 Add "Show me" spotlights with anchors and prepare steps, with outline-only mode over the native viewer; verify screenshot tests per platform.
- [ ] 6.1b (macOS) Capture the web view snapshot and composite the viewer frame; add preview with blur on by default, crop, save folder and copy; verify the saved image has the viewer region blurred by …
- [ ] 8.1b (macOS) In the built app on macOS and Windows: close the window in background mode, have an MCP agent open a project and edit it, see the tray entry, pause access, then reopen the window; verify …
- [ ] 8.2b (macOS) In the built app on macOS and Windows: play 4K media in the full-screen viewer at 1× and 1.5×; verify frame drops and record them in design.md Results.
- [ ] 8.3b (macOS) Measure idle RAM with no window in background mode on both reference machines; verify ≤ 120 MB and record it.
- [ ] 8.4b (macOS) First run on clean profiles on both OSes, timed from start to first export; record the time in Results.

#### Extend AI generation actions (`extend-ai-generation-actions`)

- [ ] 5.1 In the built app on macOS and Windows with real keys: upscale a clip as a take, replace with a reframe, generate a transition in a gap, add video-to-sound-effects; verify placements, undo and the …
- [ ] 5.2b (macOS) Agent path on both OSes: an MCP client runs an action within budget, then one over budget that waits for the person's confirmation; verify both outcomes.
- [ ] 5.3 Weekly live smoke test with a maintainer key runs once against every catalog action; record pass / fail and estimate-versus-reported cost in design.md Results. Open (owner-blocked): needs a …

#### Extend export formats and queue (`extend-export-formats-and-queue`)

- [ ] 6.1b (macOS) In the built app on macOS and Windows: export ProRes 422 HQ, DNxHR HQ, HEVC 10-bit (where an encoder exists), VP9 WebM, ProRes 4444 with alpha and 24-bit WAV from the sample project; …
- [ ] 6.2b (macOS) In the built app on both OSes: queue three exports, quit, reopen; verify all finish, and record encode speed (× realtime) per codec at 1080p in design.md Results. Open: macOS not …
- [ ] 6.3b (macOS) Agent path: an MCP client queues an export, polls `job_status`, and cancels a second one; verify on both OSes. Open: macOS not available here.
- [ ] 7.3b (macOS) Measure cold start before and after the probe; verify it is not slower and record both in Results. Open: needs the macOS machine.
- [ ] 9.4 Run CI at least three times on the final head and record each run.

#### Fix render and edit correctness (`fix-render-and-edit-correctness`)

- [ ] 3.3b (Windows, AMF and QSV) Export with `h264/hevc/av1_amf` and `h264/hevc/av1_qsv` forced; verify their codec's output and no fallback warning. Open: the test PC has an NVIDIA RTX 4070 only; needs a …
- [ ] 6.1 In the built app on macOS and Windows: render the blend-mode fixture, split and trim a reversed, sped-up, keyframed clip, export with the hardware encoder disabled, close the app during a …

#### Harden for alpha (`harden-for-alpha`)

- [ ] 4.2 Desktop viewer uses the GPU HDR path (`OutputFormat::DisplayHdr` + `upload_with_transfer`). HDR already displays correctly through the CPU path; needs verification on macOS/Windows hardware …
- [ ] 6.5 One green CI run on macOS and Windows (Ubuntu dropped: v1 ships on macOS and Windows only).

#### Improve interchange and packaging (`improve-interchange-and-packaging`)

- [ ] 2.3a (Windows) Measure the conversion factors by round trips in DaVinci Resolve 19/20 and Final Cut Pro 11 and record them in `docs/cli/interchange.md` with a manual checklist per editor release; …
- [ ] 2.3b (macOS) Measure the conversion factors by round trips in DaVinci Resolve 19/20 and Final Cut Pro 11 and record them in `docs/cli/interchange.md` with a manual checklist per editor release; …
- [ ] 5.1a (Windows) In the built app on macOS and Windows: export the sample project for Resolve and open it in DaVinci Resolve; on macOS also export for Final Cut Pro and open it there; verify framing, …
- [ ] 5.1b (macOS) In the built app on macOS and Windows: export the sample project for Resolve and open it in DaVinci Resolve; on macOS also export for Final Cut Pro and open it there; verify framing, …
- [ ] 5.2b (macOS) On both OSes: package a project with external media, copy it to the other OS, open it; verify no offline media and record packaging speed (MB/s) in design.md Results.

#### Unify agent tool layer (`unify-agent-tool-layer`)

- [ ] 8.1b (macOS) On built apps on macOS and Windows: - Claude Code connects through `ove mcp --project`, makes 20 edits without printing again, and undoes its own changes, while the person's edits …
- [ ] 8.2 On both OSes, a full generation flow: agent quote, then price card, then approval, then placeholder fill, then undo. Record timings in Results.
- [ ] 8.3 Prompt-cache check: the in-app cache hit rate across 10 turns is within 5% of the rate before this change. Record the numbers in Results.
