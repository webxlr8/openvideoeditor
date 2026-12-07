# App end-to-end suite

`run.mjs` drives the debug build of the desktop app through tauri-driver. Its header lists the prerequisites, the
usage (`pnpm e2e:app -- --only <part of a flow name>`) and the environment variables.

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
  highest value measured on the CI runner plus 15 percent. The diagnostics command reports both.
- The private working set (Task Manager's Memory) is logged only. It follows the system's trimming: on a CI runner the
  same app read under 10 MB after idle in one flow and over 300 MB in another, while it touches about 11 MB when idle.
- Set `OVE_GPU_SOFTWARE=1` to run on the software GPU adapter only (WARP), as on a runner without a GPU, and
  `OVE_HWACCEL_DEVICE` to choose the hardware decode device (for D3D11VA, the adapter index).
