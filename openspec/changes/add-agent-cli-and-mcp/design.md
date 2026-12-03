# Design: add-agent-cli-and-mcp

## Control link

Loopback TCP rather than a Unix socket / named pipe: one implementation for macOS, Windows and Linux. Security comes
from binding to 127.0.0.1, a 192-bit random token compared in constant time, and the endpoint file being readable
only by the user (mode 0600 on Unix; the library folder's ACL on Windows). The token changes every launch and the
file is removed on exit; a stale file is harmless because nothing answers on its port (or a new app wrote a new
token). Protocol: one JSON line request `{token, method, params}`, one JSON line reply `{ok, result | error}`.

Discovery is by library: `ove` reads the endpoint in the library it resolves (`--library`, `OVE_LIBRARY`, platform
default), so the CLI only ever talks to the app serving the same projects.

## Edits through the app

`Writer::open` takes the write lock when it can. When the lock is held and the app reports the same bundle open, the
command reads the bundle read-only (revision records are durable, so the read sees the app's latest revision),
computes its ops exactly as it would locally, and sends `apply {bundle, expectRev, ops, summary, source}`. The app
refuses with `rev.changed` when its revision moved; `edit()` recomputes from a fresh read and retries up to three
times. Undo sends `restore {rev}`. The app emits the usual project-changed event, so the editor, viewer and undo stack
follow. Diagnostics (`set_diagnostics`) are only written locally — the app recomputes its own.

## MCP

Tools are a table mapping JSON arguments to command-line arguments; the server parses them with the same clap
definitions and runs the command in-process with `--json`. One code path means the tools, the CLI and the docs cannot
drift. Text-file arguments (edited timeline source) are written to a temporary file; image outputs go to a temporary
file or folder and come back as `image` content. Progress output is suppressed while serving (stdout carries only
protocol messages). Protocol versions 2025-06-18, 2025-03-26 and 2024-11-05 are accepted.

## Analysis

`ove-analyze` decodes through `ove-media` and renders timeline frames with `ove-render`'s `Renderer`, so a look is
exactly what export produces. Loudness implements BS.1770-4 K-weighting for the actual sample rate, 400 ms blocks with
75 % overlap, absolute (−70 LUFS) and relative (−10 LU) gates, LRA over 3 s windows (−20 LU gate, 10th–95th
percentile), and a 4× oversampled true-peak estimate. Verified against FFmpeg's `ebur128` filter.

## Media feature

Commands that read media need FFmpeg; they are behind the `media` feature (`export` is kept as an alias). Builds
without it refuse those commands with `media.unavailable`; installers build the CLI with it.

## Results

### Agent in a terminal (task 3.5a, Windows 11 x64, 2026-12-03)

Ported from the phase2 branch (83fe482) onto the Agents section and the onboarding Connect code. The command
`open_agent_terminal` starts Windows Terminal (`wt -d <folder> <agent> <args>`, or a console window without it) in the
open project's folder, or in the library when no project is open. Settings is on Home, where no project is open, so
the editor's chat header has a "Terminal" menu for the installed Claude and Codex; Settings → Agents and the chat's
assistants card keep their "Open in a terminal" button. No new setting. The editing guide is installed into the
agent's skills folder first. The app's MCP server is given for that session only:

- Claude: `--mcp-config <app local data>/agent-terminal/claude-mcp.json`.
- Codex: `-c mcp_servers.openvideoeditor.command='''…'''` and `-c mcp_servers.openvideoeditor.args=[…]` (TOML
  literal strings).

No argument holds a double quote, because Windows Terminal re-parses its command line and drops them
(`ove-agents` unit test `terminal_start_gives_the_session_the_server_without_changing_the_agent`).

App e2e flow "agent terminal" (debug build, Claude Code 2.1.332, codex-cli 0.101.0), passed:

| Check | Result |
| --- | --- |
| Chat header → Terminal → Claude | `claude.exe --mcp-config …\agent-terminal\claude-mcp.json` starts; the file names `ove --library <the app's library> mcp` |
| That server, started as Claude starts it | answers `initialize`; `tools/list` gives 104 tools, `print_timeline` and `apply_timeline` among them |
| Chat header → Terminal → Codex | `codex.exe -c mcp_servers.openvideoeditor.command='''…\ove.exe''' -c mcp_servers.openvideoeditor.args=[…]` starts |
| `codex <the same overrides> mcp list` | lists `openvideoeditor`, enabled, for that run only |
| Folder | the app logs `agent started in a terminal` with the project's bundle folder for both agents |

The macOS half (Terminal.app through `osascript`) is task 3.5b.

