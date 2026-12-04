# App end-to-end suite

`run.mjs` drives the debug build of the desktop app through tauri-driver. Its header lists the prerequisites, the
usage (`pnpm e2e:app -- --only <part of a flow name>`) and the environment variables.

## Machines without a GPU or an audio device (CI runners)

The GitHub-hosted Windows runner has no hardware GPU (only WARP, a software adapter) and no audio output device.
Some checks cannot run there. A flow detects this through the app itself and logs the skip on its own line. It never
skips on a machine that has the device. All other checks in the flow still run.

| Flow | Check that is skipped | How the flow detects the machine |
| --- | --- | --- |
| export formats | The Windows player check of the sound-only WAV. Windows' player does not start without an audio output. The probe and the decode check still run. | The WAV does not play, and `playback_state.audioAvailable` is false. |
| audio mixing | The loudness meters while playing. The meters read the mix that the app sends to the audio output. | `playback_state.audioAvailable` is false. |
| gpu compositor | The whole flow. With no GPU, or only a software GPU, the app composites on the CPU by design. | `compositing_status` gives the CPU backend with the reason "only a software GPU" or "no GPU". |

The runner also starts with no local models. The flows that need the ONNX runtime (for example the transcript agent's
`remove_silence`) install it through the app first (`ensureModels` in `lib/support.mjs`). The install stands for the
person's consent in Settings > Storage.

## Other copies of the app on the same machine

- The runner touches only the app it started: it finds the app's processes by their full executable path (the
  `OVE_E2E_APP` binary) and closes or kills them by process id. It never ends another copy of the app, such as an
  installed app or another worktree's build.
- The app is a single instance per user: while another copy runs, a new launch hands over to it and exits. So do not
  start a run while another copy of the app is running (check with `tasklist | findstr ove-desktop` on Windows); wait
  for it to finish.
