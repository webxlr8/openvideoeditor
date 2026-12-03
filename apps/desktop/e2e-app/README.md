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
