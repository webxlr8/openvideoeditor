# Tasks: add-preferences-i18n-and-keymaps

## 1. Preferences store

- [x] 1.1 Add the native preferences file (atomic write, change events, invalid-file fallback with a kept copy); verify
      unit tests for write, reload, corrupt input and concurrent writes.
- [x] 1.2 Move web-storage shortcut and crash opt-in keys into the file on first start and delete the old keys; verify a
      migration test with valid, missing and corrupt old values.
- [x] 1.3 Expose preferences to the UI through typed commands and a subscription; verify a UI test that a change made
      in one window appears in another.

## 2. Localization runtime

- [x] 2.1 Add the typed `t()` hook with ICU plural and select support and the generated key union; verify `tsc` fails on
      an unknown key and unit tests cover plural rules for en, pl and ar.
- [x] 2.2a (Windows) Load the same locale files in the native shell with `{name}` substitution, and rebuild the app
      menu (native on macOS, in-window on Windows) on language change; verify a native unit test and a check that the
      menu labels change without restart.
- [ ] 2.2b (macOS) Load the same locale files in the native shell with `{name}` substitution, and rebuild the app
      menu (native on macOS, in-window on Windows) on language change; verify a native unit test and a check that the
      menu labels change without restart.
- [x] 2.3 Translate errors by code with English fallback; verify a test for a translated code and an untranslated code.
- [x] 2.4 Add the "reply in the interface language" hint to assistant requests; verify an agent test with a mock model
      inspects the request.
- [x] 2.5 Document how to add strings and locales in `docs/`; verify the documented commands run in CI.

## 3. String check and pseudo-locales

- [x] 3.1 Write `scripts/i18n-check.mjs` (missing, unused, placeholder parity, plural ban in native keys, ban on
      translation calls in agent crates and MCP descriptions); verify fixture tests for each failure and add it to CI.
      Done (2026-12-13): `pnpm i18n:check` passes on the repo (223 keys); `ui/src/i18n/i18n-check.test.ts` has a clean
      fixture and one per kind of failure (7 tests); CI runs it after `i18n:keys --check`. MCP tool descriptions are
      checked as part of `crates/ove-tools`.
- [x] 3.2 Generate the expanded and mirrored pseudo-locales in development builds only; verify the release build's
      language list has no pseudo-locale.
      Done (2026-12-13): `en-XA` and `ar-XB` are built from en.json under `import.meta.env.DEV` only, keeping ICU
      syntax (every en.json message still formats with the same arguments); `ui/src/i18n/pseudo.test.ts` checks that
      `offeredLanguages(false)` (a release build) lists English only and that `ar-XB` sets `dir="rtl"`.
- [x] 3.3 Add a projection byte-identity test across two interface languages; verify it passes.
      Done (2026-12-13): `crates/ove-cli/tests/projection_language.rs` prints a project holding fractions, non-ASCII
      text and large numbers with the interface language and system locale set to en/en_US, de/de_DE and
      ar-XB/ar_EG; the three outputs are the same bytes. Passes on macOS.

## 4. String extraction and right-to-left

- [ ] 4.1 Extract strings area by area (Home, Editor panels, Inspector, Settings, dialogs, onboarding, menus); verify
      per area an `en` screenshot diff with no change and an `en-XA` screenshot with no plain text.
      Home done (2026-12-14): Home.tsx (sidebar, hero, chips, shelf, projects page, template dialog, project cards),
      the essentials card and the Help entry's label; `Home.i18n.test.tsx` renders Home in en-XA and finds no plain
      English (the product name, the person's project name and key names excepted); the existing UI tests check the
      English text unchanged (a jsdom check in place of the screenshots).
      Settings done (2026-12-16): Settings.tsx and every section it shows (settings/, the spend limit, API key entries,
      the assistant data list, agents and desktop-app connectors, skills, storage with models and derived data);
      sentences holding a command, path or button go through `tRich` (i18n/rich.tsx), cut at the elements, never
      pieced together. `Settings.i18n.test.tsx` renders all 14 sections in en-XA and finds no plain English (product,
      provider, assistant and language names, commands, paths, key names and native data excepted); the existing UI
      tests check the English text unchanged. The pseudo-locale now reads a plain apostrophe ("can't") as text, as ICU
      does. Still English from the native side: provider descriptions, cache row labels, model purposes, skill
      sources, key-check, update and error messages (a follow-up: codes or keys from the native side).
      Editor panels done (2026-12-19): Panels.tsx (Text, Transitions, Effects, Audio, Layout, Exports), Captions with
      its style helpers, Transcript, Motion (with the Code tab and the font picker), FxControls (effect stack, shader,
      transition and colour editors), the denoise chip, Duck, History with Versions, Speakers, word styles, the marker
      lane, keyframe lanes and timeline tabs, plus the panel hints' "Select the first clip" / "Import media", "Ask the
      assistant" and formatWhen ("just now", "5 min ago"). Counts are ICU plurals; labels around an input or a list of
      buttons go through `tRich`. `EditorPanels.i18n.test.tsx` renders each panel, the History panel, the editors and
      lanes in en-XA and finds no plain English (project data, timecodes and the catalogues excepted); the existing UI
      tests check the English text unchanged. Left English on purpose: revision summaries and item names written into
      the project (agents read them). Still English as data: the core's catalogues (effect, transition, LUT, layout and
      caption style names, easing and direction ids, effect parameter names, motion templates), the built-in presets
      of edit.ts (text styles and samples, looks, aspect names), native progress and error text, the Ask-the-assistant
      menu's prepared requests (chat/prompts.ts), and the History panel's full date (system locale format).
      Inspector, timeline and viewer done (2026-12-19): Inspector.tsx (every tab, the caption editor, the AI section),
      the transition editors' titles (the revision summary names the edge in English from the field, whatever the
      title), Timeline.tsx (track tools, badges, clip and lane menus, snap to beats), Meters, Generate (kinds, hints,
      example prompts, prices, estimate, jobs, voice cloning), the viewer (empty state, zoom, context menu, full screen
      controls, guides menu, timeline/source switch, key sampler, angle grid, waveform error) and Editor.tsx (rail,
      project bar, side-panel header, transport bar, range menu). The caption caveat is a whole sentence of its own;
      the English `BEHIND_SUBJECT_NOTE` is gone. `Inspector.i18n.test.tsx` renders each inspector tab for a video, text,
      audio and caption clip, the timeline with a clip selected and its clip and lane menus, the meters, the viewer
      with its guides and zoom menu, the transport bar, the rail and the Generate panel in en-XA and finds no plain
      English (project data, timecodes, catalogues, AI action labels and provider data from the core, fonts, built-in
      guide zone names, key names and the px unit excepted); the existing UI tests check the English text unchanged.
      Left English on purpose: default item text written into the project ("Your text", "New line"), revision
      summaries. Still English: the diagnostics overlay (developer tool), the error card (ErrorBoundary, named regions
      included), `COMING_LATER` (Menu.tsx) and the "Export frame" notice built from it, the core's sync summary and
      waveform error text.
      Dialogs, onboarding, menus, the error card and the templates done (2026-12-19): ExportDialog.tsx (media file,
      timeline for another editor with the carry-over report, package with its report, the queued job), the range
      dialog (save as media, render in place), the AI action card, the background tasks popover, the spend card,
      Help → Feedback, Send feedback and the release notes dialog (Support.tsx), the error card (one message,
      "{region} ran into a problem.", with each region named in the interface language; the `formatIn("en", …)`
      panel name is gone), the welcome, the checklist, the chat's starters answer, the assistant picker, the
      keyboard shortcuts list, the Ask-the-assistant menu entries, the `/` and `@` menu's "No matches", the
      reasoning header, `COMING_LATER` and the "Export frame" notice, and the templates: each template's name,
      description, what to bring, category, field labels and placeholders, and lengths have keys; the cards, Home's
      template dialog and the chat's template dialog look the English up (`shown()` in templates.ts).
      `Dialogs.i18n.test.tsx` renders each of these in en-XA and finds no plain English (data from the core and the
      native side, the project's names, agents' reports, release notes, the requests sent to the assistant and the
      API key icon's letters excepted); it fails when one string is put back as plain English. The existing UI tests
      check the English text unchanged. Left English on purpose: the template briefs and the field labels in the
      assistant's first message (templateMessage), the project name a template gives, the prepared requests of
      chat/prompts.ts and the starter requests (they go to the assistant as written), mention labels ("Marked range"),
      the text of a feedback report (read by the people who fix the app), the export's default file name, and
      `COMING_LATER` itself (its English, from the locale file, for tests that compare against it).
      The chat, the media panel and the rest done (2026-12-19): the React UI's own text is now all in the locale file.
      ChatPanel.tsx (header, history and terminal menus, usage line and its tooltip, the empty state, the installed
      agent's note, the sign-in line, the attach button, the `/` menu's title and its Skill / Template hints with the
      templates named through `shown()`, the @ menu's title, tabs and kinds, the composer, the agent and model picker,
      the turn review, turn usage and footer, the question card and the key form), agents/NoKeyCard.tsx,
      media/MediaPanel.tsx (search, scopes, the index pill, the install offer, result sections, badges, the empty
      hint) and media/StockSearch.tsx, App.tsx (the timeline-import notice as one ICU message, the crash-report
      notice and the toast's Dismiss) and the timeline's agent activity (activity/ActivityLayer.tsx: the band's
      title, "changing 2, reading 3" and "+N more"). `ChatMedia.i18n.test.tsx` renders the chat (empty, through an
      installed agent asking for a sign-in, the no-key card and the key form, a finished turn with a question, the
      history menu, the `/` menu and the @ menu), the media panel (empty, with media, the install offer and search
      results), stock search (without a key, with results, after adding) and the activity badges in en-XA and finds
      no plain English (project data, the assistant's and agents' own words and tool reports, model, agent and skill
      names, the search index and Pexels data, and the starters excepted); it fails when one string is put back as
      plain English. The existing UI tests check the English text unchanged. Left English on purpose: the requests
      sent to the assistant, mention labels, and the name "Untitled Project" a new project gets (written into it).
      Still English (outside the React UI's own text): text from the core and the native side (export presets,
      codecs and summaries, job steps and errors, task and pause labels, the carry-over reasons, provider data, key
      checks, native error messages and `asAppError`'s fallback in notify.ts, item kinds on timeline search hits),
      the catalogue and preset names above, the release notes' own text (releaseNotes.ts, translated separately), and
      the diagnostics overlay (a developer tool, Viewer.tsx).
- [ ] 4.2 Move CSS to logical properties and set `dir` from the locale, with left-to-right islands for timeline, ruler,
      waveforms, timecodes and transport; verify `ar-XB` screenshots and a UI test that dragging right moves a clip later.

## 5. Wave-1 locales

- [ ] 5.1 Add es, pt-BR, de, fr, ja, zh-Hans and ar translations and record the reviewer per locale; verify the string
      check reports zero missing keys and zero placeholder mismatches.
- [ ] 5.2 Fix overflow found in de and ja screenshots; verify the overflow check passes on fixed-width controls.

## 6. Keymaps

- [x] 6.1 Build the action registry with the 27 reference actions and platform `mod` mapping; verify unit tests per
      action default and a test that each default chord triggers its action.
- [x] 6.2 Add the 5 presets, the reserved-chord table per OS and "Reset to preset"; verify unit tests for each preset's
      listed overrides and for refusal of reserved chords.
- [x] 6.3 Build Settings → Shortcuts (search, rebind, conflict swap or cancel, reset per action, import and export);
      verify UI tests for conflict, reserved chord, invalid file and a macOS-to-Windows round trip.
- [x] 6.4a (Windows) Generate the app menu accelerators (native on macOS, in-window on Windows) and the overlay from
      the keymap; verify a test that a rebind updates both.
- [ ] 6.4b (macOS) Generate the app menu accelerators (native on macOS, in-window on Windows) and the overlay from
      the keymap; verify a test that a rebind updates both.
- [x] 6.5 Match letter keys by physical position on non-Latin layouts; verify a unit test with Cyrillic key events.
- [x] 6.6 Document actions and presets in `docs/`; verify the doc list matches the registry in a CI check.

## 7. Theme tokens and clip colours

- [x] 7.1 Replace hex colour literals with tokens; verify a lint that finds no hex literal outside the token file and
      an unchanged dark-theme screenshot.
- [x] 7.2 Add per-kind clip colour tokens, the colour-blind-safe preset and contrast-based label colour; verify an axe
      contrast check passes for every preset and a test that colours persist after restart.
- [x] 7.3 Add Settings → General (language, notifications) and Settings → Appearance (clip colours); verify UI tests.

## 8. Integration checks

- [ ] 8.1 In the built app on macOS and Windows: switch between en, de, ja and ar with a project open; verify panels,
      dialogs, menus and the tray strings change without restart and the timeline stays left to right.
- [x] 8.2a (Windows) In the built app on macOS and Windows: apply each preset and press split, export and fullscreen;
      verify each triggers and no OS shortcut is captured.
- [ ] 8.2b (macOS) In the built app on macOS and Windows: apply each preset and press split, export and fullscreen;
      verify each triggers and no OS shortcut is captured.
- [x] 8.3a (Windows) Measure cold start to Home with the localization runtime loaded on both reference machines;
      verify it stays ≤ 1.5 s and record the number in design.md Results.
- [ ] 8.3b (macOS) Measure cold start to Home with the localization runtime loaded on both reference machines;
      verify it stays ≤ 1.5 s and record the number in design.md Results.
