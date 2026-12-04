# Tasks: add-agent-cli-and-mcp

## 1. Control link

- [x] 1.1 `ove-control`: loopback server, token, private endpoint file, client; verify request/reply, wrong token,
      cleanup on drop (tests/link.rs).
- [x] 1.2 Desktop: serve context, open, seek, play, pause, apply, restore; UI reports selection and viewer mode and
      follows `RemoteOpened`; verify in the running app (Linux) that a CLI edit appears in the editor and undoes.
- [x] 1.3a (Windows) Verify the link on macOS and Windows builds (endpoint file permissions on Windows: library ACL).
      Done (2026-12-03, Windows 11, debug app): app e2e flow "control link": `.ove-control.json` in the library is
      readable only by NT AUTHORITY\SYSTEM, BUILTIN\Administrators and the signed-in user (inherited from the
      user's folder), and `ove app context` reaches the running app with it. The MCP flows use the same link.
- [ ] 1.3b (macOS) Verify the link on macOS and Windows builds (endpoint file permissions on Windows: library ACL).

## 2. Command tree

- [x] 2.1 Restructure `ove-cli` into modules with a shared `Ctx` and `Writer` (local or through the app) and retry on
      `rev.changed`; verify with a stand-in app holding the lock (tests/agent.rs).
- [x] 2.2 `project`, `media`, `app`, `docs`, `doctor`, `skills install`; docs pages with executed examples.
- [x] 2.3 `ove-analyze` and `media grab|filmstrip|scenes`, `audio levels|waveform|silence|loudness`, `look`,
      `screenshot`; verify on synthetic media (tests/media.rs) and loudness against FFmpeg `ebur128`.

## 3. MCP and agent setup

- [x] 3.1 `ove mcp` with the tool table; verify initialize, tools/list, edits, refusals and image results.
- [x] 3.2 `ove skills install` (Claude Code / Codex skills folders) and the agents guide (`ove docs agents`).
- [x] 3.3 Ship `ove` as an installer sidecar (tools/package.sh).
- [x] 3.4a (Windows) "Install command line tool" in Settings (symlink into PATH on macOS; PATH entry on Windows) —
      change 13. Settings adds `ove` to the user's PATH on Windows (registry, then a settings-changed broadcast) and
      shows the one command on macOS; ported from phase2.
      Windows: `cli_install` tests (registry round trip, PATH lists) pass on Windows, run again 2026-12-04. Split then:
      the macOS half has no recorded check on a Mac.
- [ ] 3.4b (macOS) "Install command line tool" in Settings (symlink into PATH on macOS; PATH entry on Windows) —
      change 13. Settings adds `ove` to the user's PATH on Windows (registry, then a settings-changed broadcast) and
      shows the one command on macOS; ported from phase2.
      Open: the macOS behaviour (the one command shown in Settings) is not checked in the built app on a Mac. The
      platform-neutral PATH-list test passed on macOS CI (CI run 47306694559 (`claude/integrate-dev` at ae11926, 2026-12-04), job "workspace + desktop (macos)" on `macos-15`).
- [x] 3.5a (Windows) Launch Claude Code / Codex from the app in the project folder with the skill and MCP preconfigured —
      change 9. Ported from phase2 (83fe482): the editor's chat header ("Terminal") and Settings → Agents start the
      installed Claude or Codex in Windows Terminal; results in design.md (Results, task 3.5).
- [ ] 3.5b (macOS) Launch Claude Code / Codex from the app in the project folder with the skill and MCP preconfigured —
      change 9.
