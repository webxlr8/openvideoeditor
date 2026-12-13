# OpenVideoEditor

Agent-native desktop video editor (macOS Apple silicon + Windows 11 x64), built in Rust with a Tauri shell.
v1 rebuilds a proven reference design feature for feature; later versions add production-house workflows.

**Status:** what is done and what is still open is in [STATUS.md](STATUS.md).

## Using the app

Install: `tools/package.sh` builds an unsigned installer for the machine it runs on (macOS `.dmg`, Windows `.msi` /
setup `.exe`). The app targets macOS and Windows only; Linux is not a supported platform. A Linux machine is used only
as a build host: `tools/package.sh --target windows-x64-gnu` cross-builds the Windows setup `.exe` with MinGW-w64 (see
`tools/ffmpeg/README.md`), as the release workflow does. For development: `cd apps/desktop && pnpm install && pnpm
tauri dev`.

- **Home / Projects**: your projects with thumbnails (library: `~/Movies/OpenVideoEditor` on macOS,
  `%USERPROFILE%\Videos\OpenVideoEditor` on Windows, `OVE_LIBRARY` to override). Start a blank project, drop footage,
  or describe a video in the prompt box (the assistant starts on it).
- **Editor**: import media (probed, thumbnailed, appended to Main / Audio); the viewer plays the composited timeline
  (or one clip's source with the Source toggle); select, drag between tracks, trim edges with snapping, split (S),
  duplicate (D), copy/paste, delete, undo/redo, zoom; right-click menus; `?` lists shortcuts.
- **Inspector** for the selected clip: speed/reverse, transform, opacity, blend, crop, transitions; colour; volume and
  fades; text style; caption segments.
- **Panels**: Text (title styles), Captions (manual for now), Transitions, Effects (colour looks), Audio, Layout.
- **Assistant**: bring your own Anthropic API key (stored in the OS credential store). It reads and edits the
  timeline through `timeline.tsx`; each edit is one undo step; chats are saved in the project.
- **Export**: MP4 (H.264 + AAC) at 720p / 1080p / 4K, 24–60 fps, with progress and cancel; `ove export` does the same
  from the command line.
- **Timeline exchange**: Export → "Timeline for another editor" writes FCPXML (Final Cut Pro, Resolve), XML
  (Premiere Pro), CMX3600 EDL or OpenTimelineIO; the Media panel's timeline button imports them as new tracks.
  `ove timeline export|import` does the same (`docs/cli/interchange.md`).
- Every edit is a durable revision; `ove source print|apply` and agents see the same timeline.
- **Command line and MCP for agents**: `ove project|media|audio|look|app|source|export|timeline …` (`ove docs`,
  `ove docs agents` for the guide). While the app has a project open, `ove` edits go through it and appear in the
  editor at once (undoable). `ove mcp` serves the same commands as MCP tools; `ove skills install` sets up Claude
  Code / Codex (`claude mcp add openvideoeditor -- ove mcp`). Frames, contact sheets, scene cuts, silence and EBU R128
  loudness are built in.
- **Captions** transcribed on this computer (whisper models downloaded on first use) in 21 styles; **motion
  graphics** as sandboxed TSX code items with 8 templates; 16 **text animations** and a 16-family font library;
  41 **effects**, 24 **transitions**, 15 **layouts**, colour wheels, curves and LUTs.
- **Generate** images, video, voice, music and sound effects with your own fal.ai / OpenAI / ElevenLabs keys:
  the estimate shows first and nothing is spent without confirming; a placeholder fills in when the job is done.
- **Templates** for common videos, **Settings** (keys, agents, shortcut rebinding, privacy), local crash reports
  and an update check.
- New since v1 (implemented and checked on Windows 11 and, since 2026-12-13, on macOS on an Apple M4; what is still
  open on each system is in STATUS.md):
  - **Edit by text**: a Transcript panel; delete words to cut the video with natural pauses and quiet cut edges;
    remove dead air (judged against the speaker's own level) and fillers; phrase search across media. Agents get the
    same tools, with dry runs that show the `timeline.tsx` diff first.
  - **Editing**: ripple, insert, overwrite, lift and extract, slip, slide and roll; linked audio and video with J/L
    cuts; edits from people and agents at the same time stay correct.
  - **Audio**: volume keyframes and waveforms with a gain line on clips, meters, scrub audio, ducking under dialogue,
    a true-peak limiter, and loudness targets on export (for example −14 LUFS).
  - **Export**: a queue that survives restarts, ProRes (including 4444 with alpha), audio-only (M4A, WAV), and save a
    range as media, from an export dialog with presets and an Exports panel. HEVC, DNxHR, VP9 and AV1 need encoders
    the current FFmpeg build does not have yet.
  - **Picture**: a GPU compositor that checks itself against the CPU renderer (some effects still render on the
    CPU), a chroma key, live waveform, parade and vectorscope scopes, and `inspect_color` so agents can match shots.
  - **Agents**: one tool set for the in-app assistant, `ove mcp` and the CLI; an agent can undo only its own edits;
    agent spending needs a person to approve each quote, with a spend cap; feedback drafts stay on this computer;
    skills (playbooks) for agents, with a hash-pinned catalog you confirm, and one-step connection for Claude
    Desktop and Cursor.
  - **Search footage**: by description, "more like this", and phrase search in transcripts; folders, tags, subclips
    and smart folders. Release needs the owner's licence sign-off and model hosting; recall on real footage is not
    measured yet.
  - **Agent context**: @mentions of clips, ranges and media, a `/` menu for skills and templates, live agent
    activity on the timeline, and history grouped by agent. The check in the built app with Claude Code is pending.
  - **Audio sync and beats**: source timecode, sync by sound with drift correction, beats and downbeats as snap
    targets. The beat model needs the owner's hosting decision before users can download it.
  - **Viewer**: click to select, then move, scale, rotate and crop with handles; guides, safe areas, full screen and
    playback at 0.5–2×. Text fills, tilt and Lottie items are not done.
  - **Background work and models**: a scheduler that pauses during playback and export, hover skim, and local models
    (ONNX Runtime, downloaded on first use with consent).
- Installers: macOS `.dmg` 46.7 MB (Apple silicon, macOS 14 or later), Windows setup `.exe` 34.7 MB / `.msi` 48.6 MB
  (budget 60 MB). The shipped FFmpeg libraries are 11.6 MB on macOS and 12.6 MB on Windows, with dav1d, libvpx and opus (`tools/ffmpeg/out/*/sizes.txt`).
- Known limits: `ove transcript transcribe` needs the app to be open. The installers are unsigned (macOS asks you to
  confirm the first start; Windows SmartScreen warns).
- Not yet: subject masks, signed installers and in-place updates (need the owner's certificates).

## Docs

- `docs/03-architecture-plan.md` — decided architecture, alternatives, roadmap of OpenSpec changes, engineering
  standards, what the owner provides. Start here.
- `docs/owner-checklist.md` — the checks that need the owner's machines, accounts or approval, in priority order.
- `docs/01-reference-teardown.md` — how the reference app is built: architecture, every screen, main flows, weak spots.
- `docs/spec/` — behaviour contracts of the reference app that v1 rebuilds:
  - `document-model.md` — bundle layout, project document, items, projection rules, apply/merge ops, chat log
  - `ipc.md` — renderer↔main handlers and events, library worker, CLI↔app control socket
  - `cli.md` — CLI command surface (84 commands with arguments and flags)
  - `mcp-tools.md` — 50 MCP tools with parameters
  - `api.md` — 45 cloud endpoints (client-observed; not used in v1)
  - `agents.md` — agent providers, launch contracts, prompt rules, UI tools, templates
  - `presets.md` — effects (41) with parameter ranges, captions (21), layouts (15), transitions, LUTs, text animations,
    shortcuts (27 actions, 5 presets), fonts, generation models
  - `desktop-shell.md` — windowing/tabs, menus, document types, fuses, entitlements, updates, auth, plan gating

## Planning (OpenSpec)

Spec-driven with [OpenSpec](https://github.com/Fission-AI/OpenSpec) 1.17. Project rules: `openspec/config.yaml`.

```
npm install -g @fission-ai/openspec@1.17.0
openspec list                 # changes in flight and task progress
openspec show <change>        # proposal, specs, design, tasks
openspec validate --all --strict
```

Fully specified, in order: `add-desktop-shell-and-native-preview` (viewer gate R1), `add-project-document`,
`add-timeline-projection`. Changes 4–16 are listed in the roadmap and get specified just before they start.

Status: all roadmap changes have a first implementation (see each change's tasks for what is verified and what is
left); changes 1–3 implemented, plus the render/export engine, editor workspace and assistant (v1 slices of
changes 6–9) (see each change's `design.md` Results for what is verified and what still needs the
macOS / Windows machines). Layout:

```
crates/ove-core        document model, ops, invariants, revisions          crates/ove-store   bundles, durable log, locking, library
crates/ove-projection  timeline.tsx printer/parser/merge/verify            crates/ove-cli     `ove` command line
crates/ove-media       probe + decode (FFmpeg)                             crates/ove-playback clock, transport, A/V sync
crates/ove-gpu         wgpu viewer renderer                                crates/ove-bench   headless playback benchmark
apps/desktop           Tauri 2 shell + React UI                            tools/ffmpeg       LGPL FFmpeg build
```

```
cargo test -p ove-core -p ove-store -p ove-projection -p ove-cli -p ove-playback   # document core (no FFmpeg needed)
source tools/ffmpeg/env.sh && cargo test --workspace                                # everything
cd apps/desktop && pnpm install && pnpm tauri dev                                   # run the app
```
