# Tasks: improve-interchange-and-packaging

## 1. Interchange model and OTIO

- [x] 1.1 Extend the interchange model with transform, crop, opacity, volume in dB, fades, keyframes, enabled and source
      timecode; add source timecode to the media probe if `add-audio-intelligence` has not; verify unit tests for the
      document-to-model conversion of each property.
- [x] 1.2 Write the full item under `metadata.ove` in OTIO and prefer it on import, with native fallback and report;
      verify the round-trip and extra-data-stripped scenarios.

## 2. FCPXML and FCP7 XML

- [x] 2.1 Add target and version to the FCPXML writer with per-target conversion tables (position, scale, rotation,
      crop, compound references for one-sided use, retime maps, keyframe offsets, volume dB); verify golden XML tests per
      target and version and the unsupported-version refusal.
- [x] 2.2 Add Basic Motion, Crop, Opacity and Audio Levels to the FCP7 XML writer; verify golden XML tests.
- [ ] 2.3a (Windows) Measure the conversion factors by round trips in DaVinci Resolve 19/20 and Final Cut Pro 11 and record them in
      `docs/cli/interchange.md` with a manual checklist per editor release; verify the Resolve framing scenario with
      SSIM ≥ 0.95.
      Open (2026-12-03): needs DaVinci Resolve 19/20 (not installed on the Windows machine) and Final Cut Pro 11
      (macOS).
- [ ] 2.3b (macOS) Measure the conversion factors by round trips in DaVinci Resolve 19/20 and Final Cut Pro 11 and record them in
      `docs/cli/interchange.md` with a manual checklist per editor release; verify the Resolve framing scenario with
      SSIM ≥ 0.95.
- [x] 2.4 Read the extended properties back in the FCPXML, FCP7 XML and OTIO importers; verify round-trip tests within
      the stated tolerances for each format.

## 3. Fidelity report

- [x] 3.1 Make the report aware of format, target and version, with counts and example names; verify the
      report-lists-effects and nothing-lost scenarios.
- [x] 3.2 Add `--target` and `--version` to `ove timeline export`, `target` and `version` to MCP `export_timeline` /
      `import_timeline`, and the pickers plus report to the export dialog; verify CLI, MCP contract and UI tests; update
      `docs/cli/interchange.md` with executed examples.

## 4. Packaging

- [x] 4.1 Implement the packaging job (space check, `.partial` staging, bundle copy, content deduplication with full-hash
      confirmation, one relink batch in the copy, rename); verify the opens-elsewhere (on a second user account),
      source-unchanged, interrupted, same-file-twice and not-enough-space scenarios.
- [x] 4.2 Implement trim to used with handles through the export pipeline, proxies and zip options; verify the trimmed
      package scenario.
- [x] 4.3 Implement the package report, missing-media handling and strict mode; verify the missing-file and strict
      scenarios.
- [x] 4.4 Add `ove project package`, MCP `package_project`, File → Package Project with progress in the Exports panel;
      verify CLI, MCP and UI tests including the destination-exists refusal; document in `docs/cli/project.md`.

## 5. Integration checks

- [ ] 5.1a (Windows) In the built app on macOS and Windows: export the sample project for Resolve and open it in DaVinci Resolve;
      on macOS also export for Final Cut Pro and open it there; verify framing, levels and fades by eye and by SSIM.
      Open (2026-12-03): DaVinci Resolve is not installed on the Windows machine; it was not installed for this check
      (it needs an account and a licence acceptance by the owner).
- [ ] 5.1b (macOS) In the built app on macOS and Windows: export the sample project for Resolve and open it in DaVinci Resolve;
      on macOS also export for Final Cut Pro and open it there; verify framing, levels and fades by eye and by SSIM.
- [x] 5.2a (Windows) On both OSes: package a project with external media, copy it to the other OS, open it; verify no offline
      media and record packaging speed (MB/s) in design.md Results.
      Done (2026-12-03, Windows half, release build): app e2e flow "package"; 119 MB of external media packaged at 82.5
      MB/s (folder) and 75.8 MB/s (zip); the copy, opened elsewhere with the originals gone, has no offline media.
      Opening on the other OS is 5.2b; design.md Results.
- [ ] 5.2b (macOS) On both OSes: package a project with external media, copy it to the other OS, open it; verify no offline
      media and record packaging speed (MB/s) in design.md Results.
