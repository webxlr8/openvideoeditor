# Design: add-settings-and-templates

## Context

See proposal.md. Settings → Library chooses the folder projects are kept in (`set_library`, `choose_library_folder`;
the choice is kept in the settings file the app and `ove` share, `OVE_SETTINGS_DIR` in tests). Settings → Agents &
command line puts the folder of `ove` on the user's `Path` on Windows (`cli_install.rs`, `HKEY_CURRENT_USER`, no
administrator) and shows the one command to run on macOS.

## Results

### 1.3a and 1.4a on Windows (2026-12-03, Windows 11, debug build)

Checked in the built app with `apps/desktop/e2e-app/settings-check.mjs` (the flow suite sets `OVE_LIBRARY`, which
locks the library choice, so this check runs on its own):

- 1.3a: Settings → Library → Choose folder moved the library to a new folder; the note said projects in the old
  folder stay where they are; the choice was in the settings file; a new blank project was created in the chosen
  folder; "Use the default" went back to `C:\Users\…\Videos\OpenVideoEditor`.
- 1.4a: "Add to PATH" added the app's folder to the user's `Path`; a new PowerShell process with the `Path` from the
  registry found `ove.exe` there; "Remove from PATH" took it out, and the user's `Path` was the same text and the
  same registry type (REG_SZ) as before.
- Found and fixed while checking: Add then Remove dropped a trailing `;` from the user's `Path` and rewrote a REG_SZ
  value as REG_EXPAND_SZ, so a literal `%USERPROFILE%` entry started to expand. `path_with` now keeps the list as
  written, and the value keeps its type (`kind_for`); `cargo test -p ove-desktop --lib cli_install` covers both,
  the second against a test key in the real registry.
- 1.3b and 1.4b (macOS) are open: not run on a Mac.
