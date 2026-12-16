# Design: add-workspace-modes-and-background-access

## Context

See proposal.md (Why). `Editor.tsx` holds a `Layout` of four booleans and fixed panel sizes. The native viewer sits
under a transparent web view (macOS) or streams frames into a canvas (Windows), and `viewerRect.ts` reports its rect.
`transport.rs` supports shuttle at ±1× and ±2× only. Closing the window ends the app (inferred from `CloseRequested`
handling in `lib.rs`). The control link is loopback with a per-launch token. Onboarding is a 3-screen welcome plus a
checklist that ticks from project state. `Support.tsx` builds a text report. `releaseNotes.ts` is static.
Requirements: specs/workspace-modes, specs/background-access.

## Goals / Non-Goals

**Goals:**
- Agents can reach the app without a window, and the person always sees and controls that access.
- Layout and viewing changes never block playback or editing.
- Nothing leaves the computer without the person's action.

**Non-Goals:**
- Free-form docking layouts.
- Launch at login and a second-display output.

## Decisions

### D1. Layout presets with splitters
Four presets: Edit (default), Assistant (chat wide), Review (viewer large, timeline small), Vertical (viewer tall for
9:16). Splitters are pointer-drag handles; sizes are fractions, saved per preset in preferences. Backtick maximises the
focused panel and restores it on a second press. During a splitter drag the native viewer rect updates at most once per
animation frame. Alternative: a docking library (large, hard to keep the native viewer aligned).

### D2. Full-screen viewer
A viewer-only mode: the window goes full screen, panels hide, the native viewer rect covers the window. Floating
controls fade after 2 s of no pointer motion; Esc exits. Playback rate is a transport command (`SetRate`) with rates
0.5, 1, 1.25, 1.5 and 2. Audio at rates other than 1× is time-stretched to keep pitch, using a permissively licensed
stretcher chosen during apply; if none passes the licence gate, audio is muted at those rates and the UI says so.
Alternative: OS full screen of the whole editor only (no clean viewing surface).

### D3. Background mode
Setting "Keep running when the window is closed", off by default, offered once when a person connects an agent. When on,
closing the window destroys the web view (frees its memory) and keeps the native process, the control link and the
project engine alive. On macOS the app switches to the accessory activation policy, so it leaves the Dock. The tray
menu lists Open, Recent projects, the project an agent is editing, Pause agent access and Quit. Alternative: hide the
window instead of destroying it (keeps web view memory, misses the idle RAM goal).

### D4. Headless open for agents
The control-link `open` method accepts `background: true`. The app takes the project lock and starts the engine with no
window. `ove app start --background` launches the app in background mode when it is not running. Pause agent access
makes the control link refuse write methods with a clear error until resumed. Alternative: let the CLI edit bundles
offline only (works today, but edits do not appear live and the person cannot see agent activity).

### D5. Notifications
OS notifications for export finished, export failed, generation finished and generation failed, through the Tauri
notification plugin (MIT/Apache). Settings → General has one switch. Alternative: in-app toasts only (not seen in
background mode).

### D6. Aspect-mismatch prompt
When the first visual clip enters a project whose aspect was never chosen, the project adopts the clip's aspect with no
prompt. When the aspect was chosen and the timeline has no visual clip yet, a differing clip shows an inline prompt in
the timeline: "Keep <current>" or "Switch to <clip>", plus "Don't ask again". Switching is one undoable revision. The
"aspect was chosen" flag is per-project UI state, not part of the project document. CLI and MCP imports never prompt;
their result includes an `aspectMismatch` hint. Alternative: a modal sheet that holds the import (blocks agents and
batch imports).

### D7. Onboarding v2
Three screens: (1) what the app does, with a language picker preselected from the OS; (2) assistant choice; (3) "the
editor you know", which sets the keymap preset and layout, plus the privacy points. The answer is stored in local
preferences only. Each checklist step gets "Show me": a spotlight over an element marked with a `data-tour-anchor`
attribute, placed from its bounding box, with a prepare step that opens the needed panel. When the native viewer layer
covers the web layer, the spotlight outlines the viewer instead of dimming it. Alternative: a full guided tour that
moves the person step by step (it blocks people who already know editors).

### D8. Feedback with screenshot
Capture the web view through the platform snapshot call, then paste the engine's current viewer frame into the viewer
rect natively, because the native layer is not in the web view snapshot. Preview before saving: screenshot off by
default, video frame blurred by default, crop handles. "Save report" writes a folder with `report.txt` and
`screenshot.png`; "Copy report" copies the text; an optional prefilled issue link carries text only. The MCP
`report_problem` tool writes a draft that appears in this dialog for review. No OS screen-recording permission is
needed. Alternative: OS screen capture (asks for screen-recording permission and captures other apps).

### D9. What's-new slides
Bundled `whats-new/<version>.json` with translated keys and small images (≤ 1.5 MB per release). Shown once when the
app version is newer than `lastSeenVersion` in preferences; never on a fresh install. Each slide may have "Try it",
which opens the feature. No network fetch. Alternative: load slides from a website (needs network, content changes after
release).

### D10. Activity and usage
A local view grouped by revision source and actor (you, assistant, CLI or MCP agent, template, generation), plus spend
from the existing local cost ledger per project and per chat. It reads revisions and the ledger; it writes nothing.
Alternative: a hosted usage dashboard (needs accounts).

### D11. Light theme
A second token set and "Same as system" in Appearance, on the tokens from add-preferences-i18n-and-keymaps. Clip
colours keep their per-kind values in both themes, with label contrast recomputed. Alternative: invert colours
automatically (poor contrast and wrong accents).

## Risks / Trade-offs

- People forget the app runs in the background. Mitigation: a one-time OS notification when the window first closes in
  background mode, and a tray icon that shows agent activity. Detection: e2e test checks the notification is sent once.
- The native viewer lags behind splitter drags on Windows. Mitigation: freeze the last frame while dragging; the stream
  backend is the fallback. Detection: frame-drop counter in diagnostics during a scripted drag.
- 4K full screen drops frames on the Windows stream backend. Mitigation: drop the preview resolution in full screen
  when drops exceed a threshold. Detection: measured frame drops recorded in Results.
- A spotlight covered by the native layer. Mitigation: outline-only spotlight for the viewer. Detection: screenshot test
  per platform.
- The screenshot leaks client footage. Mitigation: blur on by default and preview before save. Detection: a test that
  the saved image has the viewer region blurred when the default is kept.
- Background mode idle memory too high. Mitigation: destroy the web view on close. Detection: measured RSS with no
  window, target ≤ 120 MB, recorded in Results.

## Migration Plan

New preferences default to current behaviour: background mode off, Edit layout, dark theme, notifications on. No
document change.

## Open Questions

- Waves proceed in master-plan order; this change is wave 4.
- No telemetry and no accounts: feedback and usage stay on this computer.
- Background mode is off by default; whether to offer it automatically after Connect or only in Settings.
- Which time-stretch library passes the licence gate for pitch-kept playback at 1.25× and above.

## Results

### Group 1: layouts and splitters (2026-12-03, Windows 11)

- `ui/src/workspace/Workspace.test.tsx`: the chat widened by 10 % in Assistant keeps its width after Edit and back
  (stored in `preferences.json` as thousandths per preset); the timeline maximised with backtick and restored by a
  second press at the same height; Mod+3 and Mod+1 switch presets; Vertical suggested once for a 9:16 project,
  accept switches to Vertical, decline keeps Edit and never asks again for that project.
- Decision: sizes are thousandths of the window (`--panel-w`, `--chat-w`, `--timeline-h` on `.editor`), with a
  minimum in pixels per region (the old fixed widths for the side panel and the chat, 320 and 384 px, which their
  contents are laid out for: the 1280×800 layout check found the inspector overflowing a narrower panel), so a small
  window never hides or squeezes a region. The Edit defaults reproduce the old fixed
  sizes on a 1920×1080 window (320 px panel, 384 px chat, 236 px timeline).
- Decision: Windows has no menu bar, so the presets are in a Layout menu in the transport bar; the macOS View menu
  runs the same keymap actions (`layoutEdit` … `layoutVertical`, `maximizePanel`). Under Premiere-style, backtick
  stays Full screen viewer and maximise has no key until the person binds one.
- Decision: the native viewer rectangle already follows at most once per animation frame (`useViewerRectSync`
  sends only changed rectangles from a requestAnimationFrame loop). While a splitter is dragged the stream backend
  skips frame fetches and repaints and keeps the last frame; it pulls the current frame when the drag ends.

### Group 2: full-screen viewer and rates (2026-12-03, Windows 11)

- 2.1: the full-screen viewer, floating controls, 2 s auto-hide and Esc came with add-viewer-interaction-and-text-fills
  (3.3); this change adds the check that the chord enters, Esc leaves, and the playhead is unchanged
  (`Workspace.test.tsx`, "full-screen viewer").
- 2.2: `every_rate_plays_ten_seconds_in_ten_over_the_rate` (`crates/ove-playback/tests/player.rs`): 10 s of timeline
  in 10 s / rate of wall time within one frame at 0.5, 1, 1.25, 1.5 and 2. The control-link `rate` method and its
  refusal are tested in `control.rs` (`rate_param`); agents set the rate with `play { rate }`.
- 2.3: no time-stretch library was added: the licence of a pitch-kept stretcher is the owner's decision. Audio is
  muted at every rate other than 1× (`ove_playback::playback_audio` feeds silence of the retimed length, so the audio
  clock still masters the picture), and the rate menu marks those rates "audio muted" with a notice next to the rate.
  Checked by `audio_is_muted_at_rates_other_than_one_but_keeps_the_retimed_length` (1.5× among them) and the rate
  test above. A pitch-kept stretcher waits for a licence decision; when one is approved, `playback_audio` is the one
  place to call it.

### Group 3: background access (2026-12-03, Windows 11)

- Native: `keep_running.rs` (background mode, tray, pause, headless open), `os_notify.rs` (finish notifications),
  `control.rs` (pause refusal, `open { background }`, `project.locked`, context `window` / `backgroundMode` /
  `agentAccessPaused`). Tauri's `tray-icon` feature is on; toasts use the `windows` crate's WinRT toast API (already a
  dependency, three more features). `cargo deny check`: advisories, bans, licences and sources ok.
- Decision: background mode never starts by itself. The setting is off by default; `--background` (from
  `ove app start --background`) starts without a window only when the person turned the setting on, otherwise the app
  opens its window and the command says so. Pause agent access lasts for the run (not stored).
- Decision: closing the window in background mode lets Tauri destroy the window and its web view; `RunEvent::
  ExitRequested` without an exit code is then prevented, so the process, control link and open project stay. Quit in
  the tray calls `app.exit(0)`, whose `RunEvent::Exit` closes the project as before. A second launch, Open in the tray
  or a recent project makes the window again; the new window asks `project_view` and shows the open project.
- Decision: "write" methods refused while paused: open, apply, restore, undo, seek, play, pause, rate, confirm_spend
  and task cancel. Reads (`context`, task list and wait, `notify`) go on.
- Decision: exports run in `ove` worker processes, so a watcher thread reads the shared export queue every 2 s and
  notifies once per job that finishes during the run; clicking an export toast opens its folder. A cancel is not
  notified. The "still running" notice is sent once even with notifications off.
- `cargo test -p ove-desktop --lib`: `keep_running` (write methods), `os_notify` (export done/failed once, cancel
  silent; generation done/failed; nothing with the switch off). `cargo test -p ove-cli --test background`: 4 passed
  (open in the background, edit through the app, reopen with the window and the edit in the history; `project.locked`
  naming the holder; `agent.paused` with the document unchanged, then resumed; `ove app start` with the app running
  and with no app program). `Workspace.test.tsx`: pause and resume from the editor. `clipColors.test.tsx`:
  notifications on by default and switchable, background mode off by default.

### Group 4: aspect-mismatch prompt (2026-12-03, Windows 11)

- 4.1: `ui/src/workspace/Aspect.test.tsx`, 4 passed: a never-chosen 16:9 project becomes 9:16 on its first vertical
  clip with no prompt; with the aspect chosen in the aspect menu, the prompt shows over the timeline while the clip is
  already placed, Switch makes the project 9:16 in one revision and Ctrl+Z returns it to 16:9 with the clip kept; Keep
  leaves 16:9; Don't ask again stops the prompt for later projects; the decision rules (adopt, prompt, none for a
  second picture clip, same shape or audio only).
- Decision: "chosen" means the person picked the aspect in the aspect menu, or the project was created with a shape
  or from a template. It is kept as a list of project ids in `preferences.json` (`aspectChosen`), never in the
  document. A shape outside the six project aspects (within 2 %) does not prompt.
- 4.2: `cargo test -p ove-cli --features media --test aspect`, 2 passed: `ove media add` of a 180×320 clip into a
  16:9 project succeeds, keeps 16:9 and returns `aspectMismatch {project: "16:9", clip: "9:16", file}`; a second
  picture clip and a same-shape clip return none; the MCP `add_media` result carries the same `aspectMismatch` and
  its text says the project stays 16:9. Tool goldens regenerated (the `add_media` description names the hint).

### Group 6: feedback, what's new, activity (2026-12-03, Windows 11)

- 6.1a: `feedback_shot.rs`: the window is captured with WebView2 `CapturePreview` (PNG of the web view only: no OS
  screen-recording permission, no other app). On Windows the viewer is a canvas in the web view (stream backend), so
  the frame is in the snapshot without compositing; compositing a native viewer layer is the macOS half (6.1b).
  `cargo test -p ove-desktop --lib feedback_shot`: 2 passed (with the default options the viewer region's
  neighbour difference drops below a tenth of the panels', which stay byte-identical; crop keeps the chosen part;
  the saved folder holds report.txt and screenshot.png). `FeedbackShot.test.tsx`: off by default and text-only save
  with no fetch, no page opened; on: capture, blur on by default, crop by drag, saved with the viewer rectangle. The
  real-app capture is checked in the integration run (8.x).
- 6.2: agents keep drafting with `send_feedback` (unify-agent-tool-layer); the drafts now appear in Send feedback to
  use. `mcp_feedback.rs` checks that an MCP draft makes no network connection and saves no report folder;
  `FeedbackShot.test.tsx` that a draft shown in the dialog saves nothing until Save report.
- 6.3: `WhatsNew.test.tsx`, 5 passed: shown at the first start after an update (0.0.9 to 0.1.0) and not at the second;
  nothing on a fresh install, which records the version; a pre-release uses its release's slides; no fetch. Slides
  are text only (no images) for 0.1.0.
- 6.4: `usage_view.rs` test: revisions grouped as You, the MCP client by name, an unnamed MCP agent, the assistant and
  a generation; per-chat cost 0.20 and 0.30 and the total 0.50 equal the turns' own costs (3 turns, 350 input
  tokens). `Activity.test.tsx`: the groups with counts and the agent's name, spend per chat and the total.
- 6.5: `storage/StoragePane.tsx` lists entries other changes register (models, derived data); `Activity.test.tsx`
  registers a stub entry and sees it in order.

### Group 7: light theme (2026-12-03, Windows 11)

- `theme/theme.test.tsx`: every surface, line and text token has a light value; text, muted text, text-1 to text-6
  and danger reach 4.5:1 on their surfaces in both themes, and every clip label on its default colour; the choice
  applies at once and "Same as system" follows an OS change without a restart.
- App e2e (`workspace: layouts …`, optimized build): axe `color-contrast` over the side panel, transport, project bar
  and rail: dark 20 passed, 0 violations; light 20 passed, 0 violations. The first runs found two real problems, both
  fixed: the light theme drew the project bar's text on the viewer's dark surround (1.25:1; the light surround is
  now mid grey), and the media-search pill's muted text was 4.34:1 in the dark theme (now `--text-1`).

### Group 8 and the Windows halves (2026-12-03, Windows 11, Ryzen 9 5950X, RTX 4070)

Builds: the app e2e suite drives the debug build (WebDriver needs it). The numbers below that depend on speed come from
an optimized build with debug assertions on (`CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true`, so the e2e hooks and the
WebView2 driver switches stay), in a separate target folder that was deleted afterwards.

- 1.2a: a splitter dragged back and forth four times over 3.0 s while the timeline played (320×180 clip): 156 frames
  presented, 0 dropped (optimized build). The debug build presented 81 and dropped 29 in the same drag.
- 3.1a / 8.1a (`background: the window closes …`, debug build): background mode off by default and turned on in
  Settings > General; after the window closed the process kept running with no window, `ove app context` answered
  (`window: false`), the tray icon was shown with Open OpenVideoEditor, Recent projects, Pause agent access and Quit,
  and the one-time notice was recorded as sent; an MCP agent opened the project with `open_in_app {background: true}`
  and added a marker (a new revision of the app's session); the tray then read "An agent is editing Background E2E";
  Pause agent access refused the agent's next edit with `agent.paused` and left the revision unchanged; Open made a new
  window that loaded the project's timeline; Quit ended the app and `ove app context` then exited with 3. The tray
  entries are run through a control-link method that exists only in debug builds under the suite
  (`debug.tray`), because WebDriver cannot click the OS tray; the menu items, their handler and the tray icon are
  the real ones. Outside WebDriver, a plain launch with background mode on kept running after `CloseMainWindow` and
  answered `ove app context` with `window: false`.
- 6.1a (`feedback: a window screenshot …`, debug build): the screenshot was taken from the running app with no
  permission prompt; saved PNGs of the same window: 185,996 bytes with the default (frame blurred) and 296,872 bytes
  with blur off. The blurred one compresses better because the frame is blurred; the pixel check is the native test.
- 8.2a (`full screen: 4K …`, optimized build, a 3840×2160 30 fps H.264 test clip, full-screen viewer on this PC's
  display, stream backend): 1×, 6 s: 72 frames presented, 90 dropped; 1.5×, 6 s: 38 presented, 218 dropped. This
  misses any reasonable bar: the Windows stream backend copies each 4K frame (33 MB RGBA) to the web view canvas. The
  design's mitigation (a lower preview resolution in full screen when drops pass a threshold) is not built in this
  batch; preview performance is the B-PERF batch's gate.
- 8.2b (macOS, Apple M4 MacBook Air, 2026-12-14, packaged release candidate): `tests/media/files/h264_4k60.mp4`
  (3840×2160, 60 fps H.264, 1 s) placed eight times on a 30 fps timeline; full-screen viewer, native presenter
  (`nativeBelow`, Metal), surface 2844×1598 px, composited at 1920×1080 on the GPU (2 ms/frame); counters from the
  diagnostics overlay (⌘⇧D). 1×, 6 s: **177 presented, 0 dropped**; 1.5× (set in the transport's rate menu), 4 s of
  wall time covering 6 s of timeline: **180 presented, 0 dropped**. The overlay showed 569 MB of app memory during the
  4K playback (the memory budget is deferred).
- 8.2a re-measured after the B-PERF changes (2026-12-04, same flow, an optimized build with debug assertions on, stream
  backend, no rustc running at the start): 1×, 6 s: **180 presented, 0 dropped**; 1.5×, 6 s: **271 presented, 0
  dropped**; a second run: 181 / 0 and 273 / 0. The build before the engine's 2 ms playback tick (the frame pipeline changes only): 181
  / 0 at 1× and 270 / 1 at 1.5×. The 4K clip is a timeline clip: it is composited at 1080 lines (decoded ahead with
  slice-threaded conversion), and the stream backend sends frames capped at 1920×1080, so the frame pipeline removed
  the drops; the mitigation (a lower preview resolution in full screen) is not needed on this PC.
- 8.3a (`python tools/idle-memory.py --background …`, optimized build, 320×180 clip, 15 s idle, private working set of
  ove-desktop.exe, three runs each): started with `--background` and the project opened headless: 23, 24, 24 MB;
  started with the window, the project opened there (timeline loaded), then the window closed: 107, 106, 107 MB
  (working set 241 MB, private bytes 372-378 MB). No WebView2 process runs in either case. Budget 120 MB: met.
- 8.4 (not ticked): first run to first export took 18.5 s in the debug build (launch, the welcome's screens, a new
  project, one clip, the default export). Windows keeps the onboarding state in the person's profile, so the welcome
  was reopened from Help: this was not a clean profile, which the task asks for.

### First run on a clean profile (task 8.4a, Windows), 2026-12-04 (batch B9c)

What makes the profile clean:
- The app's own configuration folder now follows `OVE_CONFIG_DIR` like `preferences.json` already did: the welcome's
  state, the assistant's settings, the window state and the compositing choice (`preferences::config_dir`). Before,
  Windows kept them in the person's `%APPDATA%` folder, which is why the earlier run had to reopen the welcome from
  Help.
- The e2e runner starts each run with a new `OVE_CONFIG_DIR` and a new library under a fresh temporary folder, and the
  flow is the run's first launch.
- Web storage: msedgedriver starts the app's WebView2 with a new temporary profile for each session (the WebView2
  process was seen with `--user-data-dir=...\Temp\scoped_dir…\EBWebView`), so the page starts with nothing stored.
- The owner's profile was not used for any of this; only the app's log folder is shared with other runs.

App e2e flow "clean first run" (flows-workspace.mjs), timed from the launch to the finished export:

| Build | Welcome shown | Welcome done | Project | Clip imported | Export dialog | Export finished |
| --- | --- | --- | --- | --- | --- | --- |
| Release | 1.07 s | 1.25 s | 1.78 s | 1.82 s | 1.92 s | **4.1 s** |
| Debug | 1.15 s | 1.39 s | 2.01 s | 2.27 s | 2.41 s | **6.9 s** |

The welcome (three screens) appeared on its own at the first launch. The project is named, one clip (`h264_longgop.mp4`,
4 s) is imported and exported with the first preset ("YouTube 1080p" in the release build, the dialog's default in the
debug build). The release build shows the system's file dialogs, so there the import and the export go to the
commands those dialogs' answers go to; the debug build answers its dialogs from the test folder. A person reading
the screens and choosing a file takes longer; these times are the app's part.
