# Design: add-preferences-i18n-and-keymaps

## Context

See proposal.md (Why). Today the UI depends only on React and the Tauri API. Strings are inline English. `ui/index.html`
sets `lang="en"`. The CSS has about 79 left/right properties and about 160 hex colour literals. `ui/src/keys.ts` has 9
single-key actions stored in web storage under `ove.shortcuts`; modifier combinations are hard-coded. Onboarding state
is a native JSON file. Requirements: specs/localization, specs/keymaps.

## Goals / Non-Goals

**Goals:**
- One source of truth for every string, every shortcut and every colour token.
- Language change without restart, in the UI and in the app menu (native on macOS, in-window on Windows).
- Agent-facing contracts stay byte-identical in every locale.

**Non-Goals:**
- Translating agent prompts, tool descriptions, CLI output or `timeline.tsx`.
- A light theme (add-workspace-modes-and-background-access).

## Decisions

### D1. Preferences store: one native JSON file
A `preferences.json` file in the app config folder, beside `onboarding.json`. The native side owns reads and writes
(atomic write: temp file, then rename). The UI reads it at start and subscribes to change events. First start after
this change copies the web-storage keys `ove.shortcuts` and the crash opt-in into the file, then deletes them.
Alternatives: keep web storage (lost when web data is cleared, and native menus cannot read it); a SQLite file
(too heavy for a few dozen keys).

### D2. Message format: ICU MessageFormat behind a typed `t()`
Use `intl-messageformat` (BSD-3, about 10 KB gzip) behind our own `t(key, args)` hook. A build step generates a
TypeScript key union from `locales/en.json`, so an unknown key fails the type check. Alternatives: i18next with
react-i18next (larger, non-ICU plural syntax); Lingui (needs a compiler macro and build plugin); our own ICU parser
(plural rules for many languages are easy to get wrong).

### D3. Native strings: same JSON, simple substitution only
The native shell loads the same locale JSON. It supports only `{name}` substitution. A lint refuses plural or select
syntax in keys used by native code. Alternative: Fluent in Rust (a second message format to maintain).

### D4. Errors translated by code
Native errors already carry an `ErrorCode`. The UI maps the code to a key `error.<code>` and falls back to the English
message from the native side when the key is missing. Alternative: translate in Rust (the native side would need the
UI's plural support).

### D5. Agent-contract boundary
`scripts/i18n-check.mjs` fails when `t(` or a locale key appears in `crates/ove-agent`, `crates/ove-cli`,
`crates/ove-projection` or in MCP tool descriptions. The same script checks placeholder parity, missing keys and unused
keys. Alternative: review only (drifts over time).

### D6. Pseudo-locales
`en-XA`: every string accented and padded by about 35%, wrapped in brackets, so untranslated strings and clipping are
visible. `ar-XB`: mirrored right to left. Both exist only in development builds. Alternative: wait for real
translations (layout bugs appear late and per language).

### D7. Right-to-left
Set `dir` on `<html>` from the locale. Move CSS to logical properties (`margin-inline-start` and similar). The timeline,
ruler, waveform, timecode fields and the viewer transport stay `dir="ltr"`, because time runs left to right in every
editor. Alternative: mirror everything (time reversed, confusing for editors trained on any NLE).

### D8. Keymap registry
`ui/src/keymap/registry.ts` lists each action with id, category, label key and default chord. A chord is
`{key, code, mod, shift, alt}`; `mod` means Command on macOS and Ctrl on Windows. Presets are override maps on top of
Default. Matching uses `KeyboardEvent.key` for Latin layouts and `KeyboardEvent.code` when `key` is not a Latin letter,
so Cyrillic and Greek layouts still trigger letter shortcuts. The shortcut overlay and the app menu accelerators are
both generated from the registry (see D12). Alternative: keep menu accelerators hand-written (they drift from the overlay).

### D9. Presets
Default, Premiere-style, Resolve-style, Final Cut-style, CapCut-style, with the overrides listed in
docs/spec/presets.md (Keyboard shortcuts). All other entries use Default. Preset files are written from our own action
list; we copy no vendor documentation. A reserved-chord table per OS refuses chords that the OS owns (for example
Command+H and Command+M on macOS, Ctrl+Alt+Delete on Windows). Alternative: full vendor-like maps (copy risk, and
actions we do not have yet).

### D10. Theme tokens and clip colours
Replace hex literals with CSS custom properties grouped as surface, text, accent, state and clip kind. Clip colours are
seven tokens, one per kind, editable in Appearance and stored in preferences. A preset palette based on the public
Okabe–Ito set gives a colour-blind-safe option. Label text colour is chosen black or white from WCAG contrast.
Alternative: per-clip custom colours stored in the document (changes the document contract; later if needed).

### D11. Locale choice
Wave 1: es, pt-BR, de, fr, ja, zh-Hans and ar (ar proves right-to-left). The first translation is machine-assisted and
reviewed by a fluent reviewer per locale before release. Alternative: more locales at once (review capacity is the
limit).

### D12. The app menu: native on macOS, in-window on Windows
The app has no native menu bar on Windows; its menus are in the window (`Menu.tsx`, `HelpMenu.tsx`, the clip context
menu). The menu model is built in Rust (`app_menu.rs`) from the native strings and the keymap's accelerators, which
the window sends (`app_menu_sync`), and installed as the menu bar on macOS only. It is rebuilt on a language or
keymap change, with no restart. Only chords with Command become native accelerators: a plain-key accelerator would
take that key from text fields. Edit items are the system's own, so text fields keep native undo, copy and paste. On
Windows the in-window menus show translated labels (`t()`) and the keymap's chords (`shortcutOf`), and the "menu
follows rebind" and "live change" checks run against them. Alternatives: a Win32 menu bar on Windows (changes the
window's look, and the in-window menus would duplicate it); keymap and strings in Rust only (the registry and ICU
formatting live in the window, so the native side would need a second copy).

## Risks / Trade-offs

- German and CJK text overflows controls. Mitigation: `en-XA` screenshot runs of the app e2e suite. Detection: the
  screenshot diff and an overflow check on fixed-width controls.
- A missed string stays English. Mitigation: the string check plus the bracketed pseudo-locale. Detection: any
  unbracketed text in an `en-XA` screenshot fails the run.
- Preset chords clash with OS shortcuts. Mitigation: the reserved-chord table. Detection: a test per OS that presses
  each preset chord in the built app.
- Migration of web-storage keys fails on a corrupt value. Mitigation: invalid values fall back to defaults and are
  logged. Detection: a migration test with corrupt input.
- Extracting about 2,000 strings causes regressions. Mitigation: extract one area per task with screenshots before and
  after. Detection: screenshot diff in `en`.

## Migration Plan

First start after the change: read web-storage keys, write them into `preferences.json`, delete the web keys. Running
an older build after that uses default shortcuts; nothing else is lost.

## Open Questions

- Waves proceed in master-plan order; this change is wave 3.
- No telemetry and no accounts: translation quality is checked by reviewers, not by usage data.
- Who reviews each wave-1 locale before release.
- Whether the keymap file format is published as a public contract for agents.

## APIs for later changes

Later changes (add-workspace-modes-and-background-access first) build on these. Keep them stable; add fields, do not
rename them.

### Preferences store

- File: `preferences.json` in the app configuration folder (`app_config_dir`), next to `onboarding.json`, or in
  `OVE_CONFIG_DIR` when that is set (the end-to-end suite). Native owner: `apps/desktop/src-tauri/src/preferences.rs`.
- Shape (`Preferences`, camelCase JSON, every field optional on read): `version` (1), `language` (a tag or `"system"`),
  `notifications`, `crashReports`, `keymap` (`{ preset, overrides: { actionId: Chord | null } }`), `keymapNotice`
  (`notNeeded` / `pending` / `done`), `clipColors` (`{ kind: "#rrggbb" }`), `clipPalette` (`default` / `colorblind`),
  `webStorageMigrated`.
- Adding a preference: add the field to `Preferences` (with its default in `Default`), to `PreferencesPatch` (as
  `Option`) and to `Preferences::apply`; mirror it in `ui/src/prefs/mockPrefs.ts` and `DEFAULT_PREFERENCES` in
  `ui/src/prefs/store.ts`; regenerate `bindings.ts`. Old files without the field read its default.
- Commands: `preferences_get() -> PreferencesView { preferences, recoveredFrom }` (`recoveredFrom` is set once after an
  unreadable file was kept aside); `preferences_update(patch: PreferencesPatch) -> Preferences` (every set field
  replaces the stored one); `preferences_migrate_web(web: WebStorageValues) -> Preferences` (once).
- Event: `PreferencesChanged(Preferences)` goes to every window after each change that changed something.
- Native readers: `app.state::<preferences::PreferencesStore>().get()`; writers call `update(patch)` and then emit
  `PreferencesChanged` (see `preferences_update`).
- UI: `ui/src/prefs/store.ts`: `initPreferences()` (once, in `App`), `usePreferences()` (hook),
  `getPreferences()`, `subscribePreferences(cb)`, `updatePreferences(patch)` (applies at once, then the native answer
  replaces it), `takeRecoveredNotice()`.
- Writes are atomic (a temporary file unique per process and write, then a rename) and serialised by one lock. A file
  that does not parse is renamed to `preferences.invalid-<seconds>.json`.

### Keymap

- Registry: `ui/src/keymap/registry.ts`, `ACTIONS: ActionDef[]` (`id`, `category`, `label` key, Default `chord`,
  optional `aliases`, `reference` for the 27 spec actions). A chord is `{ key, code?, mod?, shift?, alt? }`; `mod` is
  Command on macOS and Ctrl on Windows. Add an action here, give it a label in `locales/en.json`, map it in
  `actionFromId` (`ui/src/keys.ts`), handle it, and add its row to `docs/keymaps.md` (a test compares the two).
- Pure functions (`ui/src/keymap/keymap.ts`): `PRESETS`, `presetChords(preset, platform)`,
  `effectiveChords(prefs, platform)`, `matches(event, chord)`, `actionFor(event, chords)`, `chordFromEvent(event)`,
  `chordLabel(chord, platform)`, `accelerator(chord)` (native menu syntax, Command chords only),
  `reservedReason(chord, platform)`, `rebind(prefs, id, chord, { swap })` (`ok`, `conflict` naming the other action,
  or `reserved` with a reason key), `resetAction`, `choosePreset(prefs, preset, reset)`, `keepOldKeys`,
  `exportKeymap(prefs)` and `importKeymap(text, platform)` (format `openvideoeditor-keymap`, version 1).
- Live keymap (`ui/src/keymap/live.ts`): `currentChords()`, `chordOf(id)`, `shortcutOf(id)` (label for menus),
  `useKeymap()` (hook), `menuAccelerators()`, `rebindAction(id, chord, { swap })`, `setKeymap(prefs)`,
  `keymapPatch(prefs)`.
- Running actions without a key press (`ui/src/keymap/actions.ts`): `runMenuAction(id)` and `onMenuAction(cb)` (the
  app menu and in-window menus); `requestAction(id)` and the hook `useActionRequest(id, cb)` for actions one component
  owns (full screen, focus chat, remove silences, keyframe lanes, search projects), which run now or when the owner
  mounts. Workspace modes add their layout actions the same way: a registry entry, an `actionFromId` case and a
  `useActionRequest` in the component that owns the state.
- Key events: `keyToAction(event)` (`ui/src/keys.ts`) is the only entry; it returns a `KeyAction` for the keymap's
  chord, then for the fixed keys.
- Native app menu (`app_menu.rs`): `app_menu_sync(accelerators, systemLanguage)` from the window; `MenuAction { action }`
  event to the window; `build_model(strings, accelerators, app_name)` for tests.

### Theme tokens

- `ui/src/theme/tokens.css` (imported first in `main.tsx`) holds every colour of the interface on `:root`: the named
  tokens (`--bg-0` to `--bg-4`, `--viewer-bg`, `--line`, `--text`, `--muted`, `--accent`, `--clip`, `--danger`), then
  the groups `--surface-N`, `--line-N`, `--text-N`, `--accent-N`, `--state-ok-N`, `--state-warn-N`,
  `--state-danger-N`, `--clip-N` (timeline decoration) and `--decor-N` (gradients and illustrations), numbered from
  dark to light. A theme (the light theme of add-workspace-modes-and-background-access) redefines them, for example
  under `:root[data-theme="light"]`; no other style sheet may contain a hex colour (`theme/tokens.test.ts`).
- Clip kinds: `--clip-<kind>`, `--clip-<kind>-label` and `--clip-<kind>-shadow` for `video`, `audio`, `image`,
  `text`, `caption`, `motion` and `generated`. `ui/src/theme/clipColors.ts`: `CLIP_KINDS`, `PALETTES` (`default`,
  `colorblind`), `clipColors(prefs)`, `labelColor(bg)`, `contrast(a, b)`, `applyClipColors(prefs)` (called by the
  preferences store on every change), `clipKindOf(item, media)`. Timeline clips carry `data-clip-kind`.
- A theme that changes the surface behind labels changes `LABEL_LIGHT` and `LABEL_DARK` with it.

## Results

### Group 1: preferences store (2026-12-03, Windows 11)

- `cargo test -p ove-desktop --lib preferences`: 12 passed (write, reload, corrupt input in 5 shapes with the kept
  copy and a one-time notice, missing and unknown fields, 8 threads writing different preferences, two stores writing
  one file, migration with valid, missing and corrupt old values, the changed-keys notice once with an onboarding file
  and with an existing preferences file).
- `ui/src/prefs/store.test.tsx`: 3 passed (a change in another window appears in two components at once; the web
  storage keys move in once and are deleted; the unreadable-file notice shows once).
- Decision: "older install" for the changed-keys notice means old shortcut keys in web storage, or an
  `onboarding.json` (every install since the welcome shipped has one). A new install sees no notice.
- Decision: only `ove.shortcuts` and `ove.crashReports` move (D1). Per-window conveniences (chat panel open, reasoning
  open, speaker tint, overlay guides) stay in web storage.

### Group 2: localization runtime, English only (2026-12-03, Windows 11)

- Runtime: `intl-messageformat` 12.1.5 (BSD-3-Clause; JS licence gate: `licences ok: 235 packages (8 runtime)`).
  `locales/en.json` is the only shipped catalog; translated locales wait for reviewers (group 5).
- `ui/src/i18n/i18n.test.tsx`: 8 passed: English plural and placeholders; Polish forms for 1, 2, 5, 22, 25 and 1.5;
  Arabic forms for 0, 1, 2, 3, 11 and 100 (fixture catalogs); fallback to English, never the key; an unknown key is a
  type error (`@ts-expect-error`, so `tsc` fails if it ever type-checks); "Same as system" resolution; errors by code
  (a translated code, and an untranslated code shown in English with the code); the in-window Help menu relabels at
  once when the language preference changes.
- Native (`cargo test -p ove-desktop --lib -- i18n app_menu`): 9 passed: English parses, `{name}` substitution,
  English fallback, language resolution, native keys use no plural or select forms, the menu model has the English
  labels and the keymap accelerators (Command chords only), a rebind changes the next build, and a language change
  relabels the model without a restart (German fixture).
- The macOS menu bar install (`app_menu::install`) is compiled only on macOS and was not built or run here: 2.2b.
- Assistant hint (`ove-agent` test `the_request_asks_for_the_interface_language`, mock Messages API): with
  `reply_language: French` the request ends its system blocks with "The person's interface language is French. Reply
  in French unless the person asks for another language."; the fixed prompt and the tools are byte-identical to the
  English request. English sends no hint. The desktop passes the resolved interface language; local agents (Claude
  Code, Codex) get no hint yet.
- Docs: `docs/i18n.md`. CI runs `pnpm run i18n:keys --check`, `pnpm run typecheck` and `pnpm run test` (UI step of
  `.github/workflows/ci.yml`) and the workspace Rust tests.

### Group 6: keymaps (2026-12-03, Windows 11)

- Decisions (CTO and CEO reviewers, through the coordinator): Default follows the reference chords exactly; the
  editor's own actions keep their keys except Blade tool (B to C) and Add marker (M to Alt+M). An older install (old
  web-storage shortcuts or an existing `onboarding.json`) sees a one-time notice with "Keep my old keys" (split S,
  blade B, marker M, duplicate D, snapping N, mute Shift+M as the person's own rebinds); no sixth preset. Shift+S runs
  Remove Silences only. Home and End are bindable (Premiere-style). Physical-key matching is for letters only, so ?
  (help) and / (focus chat) stay apart. The four changed keys are in `docs/releases/next.md`.
- `ui/src/keymap/keymap.test.ts`: 21 passed: the 27 actions and their chords against the table in
  docs/spec/presets.md; unique defaults; every action (45) fires from its default chord with Ctrl and with Command;
  Ctrl+Z undoes; Shift+S, S, B, C; ? and /; each preset's overrides and Default elsewhere; Resolve-style N and P;
  reserved chords per OS and the app's own; Premiere-style keeps Export on ⌘E on macOS; own rebinds kept across
  presets until Reset to preset; Keep my old keys; macOS-to-Windows keymap file round trip; invalid file and unknown
  version refused; unknown ids and reserved chords reported, not applied; native accelerators follow a rebind;
  Russian layout (S, B, Ctrl+Z, Shift+S by physical key); Option+M typing µ adds a marker; AZERTY follows the typed
  letter; `docs/keymaps.md` actions and presets tables equal the registry.
- `ui/src/keymap/ShortcutsSettings.test.tsx`: 10 passed: conflict names the other action, Cancel changes nothing,
  Swap swaps; reserved chords refused with the reason; preset choice keeps own rebinds, Reset to preset clears them;
  search by name and by chord; invalid file refused with the keymap unchanged; export then import of a file with an
  unknown action; a rebind updates the overlay, the Help menu chord and the app menu accelerators at once; an app
  menu click runs the action; the notice shows once to an older install, Keep my old keys restores S, B, M and D; no
  notice on a new install.
- Existing tests moved to the new keys (Editing, Fx, Markers, Tools, Controls, Generate, keys). UI suite: 58 files,
  357 tests passed.
- Export frame is in the registry and the menus, and its chord shows "Export frame: coming in a later version": the
  still-frame export does not exist yet.
- The macOS menu bar was not built or run here: 6.4b.
- The app e2e flows "settings" and "resilience: close and reopen" now bind split to G, check the conflict prompt, and
  check after a relaunch on Windows too (the keymap is in `preferences.json`, not in the web profile the driver
  replaces). `preferences.json` follows `OVE_CONFIG_DIR`, so a run does not touch the person's profile.

### Group 7: theme tokens and clip colours (2026-12-03, Windows 11)

- 7.1: 121 hex colours in 22 style sheets became tokens in `ui/src/theme/tokens.css` (same values). Two old
  fallbacks named an undefined variable that a new token now defines (`var(--surface-2, …)` in media.css,
  `var(--text-2, inherit)` in skills.css); they were rewritten to their fallback so nothing changes colour.
  `ui/src/theme/tokens.test.ts` (2 passed): no hex colour outside the token file; every token used is defined.
- 7.1 screenshot check (`e2e-app/shots.mjs`, debug builds of b014341 before and d52ae0f after, 1440×900 window,
  compared with FFmpeg PSNR): Home, Settings → Shortcuts and Settings → Privacy are byte-identical PNGs. The editor,
  the clip menu and the shortcut list are identical (PSNR inf) outside the viewer frame and the "Saved · rev N"
  counter; inside the viewer the two runs caught the first video frame at different moments, which no colour token
  touches.
- 7.2: `ui/src/theme/clipColors.test.tsx` (8 passed with 7.3): WCAG contrast arithmetic; every label in both
  palettes and on very light custom colours meets AA (4.5:1); a very light colour gets dark text; tokens.css holds
  the default palette; clip kinds (generated media first, code and Lottie items are motion); an audio colour applies
  at once and is back after a restart of the store. The Okabe–Ito blue is darkened from #0072b2 to #006aa6, because
  its light label reached only 4.40:1.
- 7.2 axe check in the built app (app e2e flow "appearance", axe-core 4.14.1 run in the app's WebView2, rule
  `color-contrast`): no violations in the default palette, the colour-blind palette, and with very light custom
  colours. Timeline labels: 3 pass, 2 not decidable per palette (labels over video thumbnails, whose colours axe
  cannot read). Settings → Appearance swatches (each kind's label on its plain colour): 7 of 7 pass in each case.
- 7.3: General offers "Same as system" and English only (the e2e flow checks the built app too); the notifications
  choice is stored and shown disabled ("Coming in a later version") until background work can notify.

### Group 8: integration checks, Windows (2026-12-03, Windows 11, RTX 4070 desktop)

- 8.2a: app e2e flow "shortcuts": for Default, Premiere-style, Resolve-style, Final Cut-style and CapCut-style,
  the preset's split chord splits the clip under the playhead (one undo restores it), the export chord opens the
  Export dialog, and the fullscreen chord fills the window with the viewer (Esc leaves); after each chord the window
  is still visible and has the keyboard. Passed.
- 8.3a: cold start of the release build (90d44ca, which loads the localization runtime at start), process start to
  the app's "ui ready" log line (Home mounted), warm file cache, 7 runs: 471, 471, 484, 486, 499, 500 and 608 ms;
  median 486 ms (budget 1.5 s).
- 8.1 waits for reviewed translations (group 5).
