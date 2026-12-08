# CI runners

The repository is public, so CI, Release and Nightly run on **GitHub-hosted runners** by default (free for public
repositories): `ubuntu-24.04`, `macos-15` (Apple silicon) and `windows-2025`.

**Security.** Self-hosted runners should not serve a public repository: a pull request from anyone could run code on
them. Keep the `OVE_RUNNER_*` variables unset, or point them only at isolated, disposable machines. Also require
approval for workflow runs from outside contributors (Settings → Actions → General).

## How each platform is built

| Platform | Built on | Tested |
| --- | --- | --- |
| Windows installer (`-setup.exe`) | `ubuntu-24.04`, cross-compiled with MinGW-w64 and packaged with NSIS | `ove.exe` under Wine, then the installer is installed on `windows-2025`: the `ove` command line runs the full smoke test and the app must start and stay up (a screenshot is kept) |
| macOS installer (`.dmg`) | `macos-15` | The `ove` command line inside the `.app` runs the full smoke test |
| Linux | not a supported platform (owner's decision, 2026-12-01) | — |

Linux runners remain build hosts only: they cross-build the Windows installer, run the Windows cross clippy, the licence
check, nightly fuzzing and the release's publish step.

## Stuck and crashed tests (Windows)

- `tools/ci/with-hang-watchdog.sh <minutes> <command>` runs the test steps of the workspace job with
  `tools/ci/hang-watchdog.ps1` watching them. A test binary that runs longer than the limit (12 minutes; the slowest
  takes about 3 on `windows-2025`) is stopped: the log gets an `::error::` line with its name and the stack of every
  thread (libtest names each test thread after its test), and the `hang-dumps-windows` artifact gets a dump, the
  binary and its `.pdb`.
- `tools/ci/crash-dumps.ps1 -Enable` makes Windows keep a dump of any program that crashes (a test binary, or the app
  in the e2e job); `-Collect` at the end of the job names each one, prints its stack and adds the program and its
  `.pdb` to the artifact (`hang-dumps-windows`, or `crash-dumps-e2e-windows-2025`).
- The workspace job stops after 180 minutes.

Open a dump with WinDbg (`File → Open dump file`), with the artifact's folder on the symbol path.

## Self-hosted runners (optional, private use only)

- **Mac** (needed for the `.dmg`): on any Apple-silicon Mac with macOS 14+, run
  `tools/runners/macos-runner.sh --repo webxlr8/openvideoeditor --token <token>`. Get the token from Settings → Actions →
  Runners → New self-hosted runner. The script installs everything below and starts the runner as a service.
- **Windows** (optional): in an elevated PowerShell on Windows 11 x64, run
  `tools\runners\windows-runner.ps1 -Repo webxlr8/openvideoeditor -Token <token>`.

## Which OSes CI runs on

The repository variable `OVE_CI_OSES` (a JSON array) picks the CI matrix for the core and workspace jobs; it defaults to
`["macos","windows"]`. `OVE_E2E_OSES` picks the app e2e matrix; it defaults to `["windows-2025"]` (tauri-driver has no
macOS driver). A Windows-only release can set `OVE_CI_OSES` to `["windows"]` for its tag run.

## Labels

By default a job runs on a GitHub-hosted runner (see the `runs-on` expressions in `.github/workflows/*.yml`). A
repository variable switches one OS to self-hosted runners:

| Job OS | Default (GitHub-hosted) | Override (repository variable, JSON array) |
| --- | --- | --- |
| macOS | `macos-15` | `OVE_RUNNER_MACOS`, e.g. `["self-hosted","macOS","ARM64"]` |
| Windows | `windows-2025` | `OVE_RUNNER_WINDOWS`, e.g. `["self-hosted","Windows","X64"]` |
| Linux (build host only) | `ubuntu-24.04` | `OVE_RUNNER_LINUX`, e.g. `["self-hosted","Linux","X64"]` |

Set the variable in Settings → Secrets and variables → Actions → Variables. A job whose labels match no online runner
waits in the queue. Self-hosted runners are for private use only (see Security above).

## What each runner needs

All runners:
- `git`, `bash`, `python3`.
- Nothing Rust-specific: each job installs rustup (into the runner user's home) if missing, and the pinned toolchain.
- Network access to crates.io, npm and GitHub.

The workflow installs Node 22, pnpm 10 and its cached build tools itself.

macOS (Apple silicon, macOS 14+):
- Xcode command-line tools.
- Homebrew (the workflow installs `dav1d nasm pkg-config ffmpeg`).

Windows 11 x64:
- Visual Studio 2022 Build Tools with the C++ workload.
- Chocolatey, and vcpkg on `PATH` (the workflow installs `nasm`, `ffmpeg`, `dav1d`).
- MSYS2 is set up by the workflow.
- WebView2 runtime (present on Windows 11).

Linux x64 (Ubuntu 24.04), build host only:
- The release `publish` job also needs the `gh` CLI and `sha256sum`.
- The Windows installer is cross-built here (release `package-windows`, CI `windows-cross`): MinGW-w64, NSIS and
  Wine, installed by the workflow with passwordless `sudo apt-get`, or present: `gcc-mingw-w64-x86-64
  g++-mingw-w64-x86-64 mingw-w64-tools nasm meson ninja-build pkg-config cmake clang libclang-dev nsis wine wine64
  p7zip-full ffmpeg`. The rustup target `x86_64-pc-windows-gnu` is added by the workflow.

Releases do not need a Windows runner: the NSIS `-setup.exe` comes from the Linux cross build (no `.msi`, which needs
WiX on Windows) and its `ove.exe` is smoke-tested under Wine. The macOS installer needs a Mac runner: once one is
registered, set the repository variable `OVE_RELEASE_MACOS` to `true`. Until then the macOS job is skipped and the
draft release lists macOS as missing.

Pushes to `claude/**` branches that change packaging (the release workflow, `tools/package.sh`, the FFmpeg or cross
scripts, notices) run the release workflow as a dry run: installers are built and smoke-tested, nothing is published.

**Memory for releases.** The Windows release build needs a Linux runner with at least **5 GiB** of memory: compiling
Microsoft's `windows` binding crate alone peaks near 2.7 GB, whatever the optimisation settings. The job checks this
first and stops with a message if the runner is smaller. If the default Linux runners are smaller (the current ones
are containers limited to 3 GiB), raise one container's limit or add a larger runner, give it a label, and set the
repository variable `OVE_RUNNER_PACKAGE`, e.g. `["self-hosted","Linux","X64","ove-big"]`. CI itself (debug builds and
tests) runs fine on the 3 GiB runners.

Runners should keep their work folder between runs (the default), so the FFmpeg build and Rust caches are reused.
