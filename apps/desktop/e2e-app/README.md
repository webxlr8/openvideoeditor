# App end-to-end suite

`run.mjs` drives the debug build of the desktop app through tauri-driver. Its header lists the prerequisites, the
usage (`pnpm e2e:app -- --only <part of a flow name>`) and the environment variables.

## Machines without a GPU, an audio device, Claude Code or the speaker voices (CI runners)

The GitHub-hosted Windows runner has no hardware GPU (only WARP, a software adapter) and no audio output device. It
also has no installed Claude Code, and it lacks some of the Windows voices that the speaker fixtures use. Some checks
cannot run there. A flow detects what is missing and calls `ctx.skip(<what>)`:

- The skip is logged on its own line (`skipped: ...`).
- The end of the run lists every skip with its flow and reason, and `summary.json` keeps them under `skips`.
- A flow never skips on a machine that has what the check needs. On the dev PC every flow runs in full.
- Where only one check needs the missing thing, the flow runs all its other checks and skips only that one.

| Flow | What is skipped | How the flow detects the machine |
| --- | --- | --- |
| export formats | An optional preset whose encoder this build or computer does not have. On a runner: HEVC 10-bit, whose hardware encoders (NVENC, Quick Sync, AMF) are in the FFmpeg build but cannot open without their GPU. | The dialog disables the preset: the hardware encoder probe found no encoder for it that works on this computer. The export's own error ("no encoder on this computer could be opened") stays as the fallback. |
| export formats | The Windows player check of the sound-only WAV. Windows' player does not start without an audio output. The probe and the decode check still run. | The WAV does not play, and `playback_state.audioAvailable` is false. |
| audio mixing | The loudness meters while playing. The meters read the mix that the app sends to the audio output. | `playback_state.audioAvailable` is false. |
| gpu compositor | The whole flow. With no GPU, or only a software GPU, the app composites on the CPU by design. | `compositing_status` gives the CPU backend with the reason "only a software GPU" or "no GPU". |
| idle park resume | The no-drop and 30 frames a second budget after a resume. Every resume must still present frames. | `hardwareGpu` in `lib/support.mjs` (the compositor's status, as above). |
| viewer title | The Lottie frame-rate check (more than 5 frames in 1.5 s). The Lottie item must still advance. | `hardwareGpu`. |
| background 200 files | The first-tile budget (p95 at most 16.7 ms). The import, derived data, relink, reopen and idle RAM checks still run. | `hardwareGpu`. |
| edit verbs | The 100 ms budget from a slip, slide or roll pointer move to both two-up frames on screen. The edits, their single revisions and their undos still run. | `hardwareGpu`. |
| background 4K | The whole flow. It measures dropped frames of 4K playback while indexing runs, against a quiet run. | `hardwareGpu`. |
| background export | The whole flow. It measures one budget: an export starts within 1 s under a load of 4K proxies and captions. | `hardwareGpu`. |
| vad memory | The whole flow. It needs the speaker fixtures, including the 10-minute two-voice file. | As for speakers. |
| chat with installed claude (both), claude code | The whole flow. | No `claude` on PATH and `OVE_E2E_CLAUDE` is not set. A computer with Claude Code must run these flows with `OVE_E2E_REAL_AGENTS=1`. |
| speakers, speakers over MCP | The whole flow. These flows need three distinct voices. | One of Microsoft David, Zira or Hazel Desktop is not installed, and the fixtures are not in the cache. |
| models | The speakers-found check. The speaker model still runs on one recording in the default voice. | As for speakers. |

Flows that only need some speech (captions tools, the translation, timelines, package) use the speaker fixtures when
they can be made. Otherwise they use a sentence in the default voice, padded with silence (`speechRecording`).

The runner also starts with no local models. The flows that need the ONNX runtime (for example the transcript agent's
`remove_silence`) install it through the app first (`ensureModels` in `lib/support.mjs`). The install stands for the
person's consent in Settings > Storage.

The debug build that the suite drives is not optimised. Waits for long work have no product budget behind them and
are set for that build. One example is ducking under a 10-minute dialogue: about 110 s on the dev PC, more on a
runner.

## Other copies of the app on the same machine

- The runner touches only the app it started: it finds the app's processes by their full executable path (the
  `OVE_E2E_APP` binary) and closes or kills them by process id. It never ends another copy of the app, such as an
  installed app or another worktree's build.
- The app is a single instance per user: while another copy runs, a new launch hands over to it and exits. So do not
  start a run while another copy of the app is running (check with `tasklist | findstr ove-desktop` on Windows); wait
  for it to finish.

## Memory checks in the flows

- The "background 200 files" flow ends with an idle memory regression check, not the product budget. The product
  budget (idle RAM with one project open) is measured by `tools/idle-memory.py`; how it is stated is an open owner
  question.
- It asserts the live Rust heap (debug builds count it; `ove_desktop_lib::heap`) and the committed private bytes,
  against limits at the top of `flows-verify.mjs`: the Rust heap at most 32 MB, and the private bytes at most the
  highest value measured on the CI runner plus 15 percent (782.6 MB in run 47848916182, so 900 MB). The diagnostics
  command reports both; `debug_memory_regions` breaks the commit down by region, and the flow logs it.
- The private working set (Task Manager's Memory) is logged only. It follows the system's trimming: on a CI runner the
  same app read under 10 MB after idle in one flow and over 300 MB in another, while it touches about 11 MB when idle.
- Set `OVE_GPU_SOFTWARE=1` to run on the software GPU adapter only (WARP), as on a runner without a GPU, and
  `OVE_HWACCEL_DEVICE` to choose the hardware decode device (for D3D11VA, the adapter index).
