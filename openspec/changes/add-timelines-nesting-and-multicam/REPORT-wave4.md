# Wave 4 report: add-timelines-nesting-and-multicam

Branch `azharudh33n/w4-timelines`, head `1024103` (base `352dbfc`; `azharudh33n/hydroid` has not moved, so no merge
and 0 conflicts).

## Groups

| Group | Done | Commits | Verification |
|---|---|---|---|
| 1 Timelines in the document | 1.1–1.3 yes | c45e2ba, a0630a8, a1f9f58 | ove-core `tests/timelines.rs` (migration of every corpus bundle and fixture to `tl_main`, byte-identical output; ove-render goldens unchanged); ove-projection `tests/timelines.rs` golden multi-file print, scoped-apply scenarios, property 10,000 cases (5.5 s) plus a non-vacuity check; ove-cli `tests/timelines.rs` runs docs/cli/timelines.md examples |
| 2 Nesting | 2.1–2.4 yes | c45e2ba, 42ec6a4, a1f9f58, 58d6565, 734268c | invariant refusals (`nest.timeline.exists`, `nest.acyclic`, `nest.depth`, `timeline.inUse`); ove-render `tests/nest.rs` (nested frames match child within 2/255, pillarbox, cache, nested and multicam sound); flatten-after-nest property; UI `Timelines.test.tsx` (tabs create no revision) |
| 3 Multicam | 3.1–3.4 yes | d35699c, 734268c | ove-edit `tests/multicam.rs` (timing and switch-back properties, coverage refusal); ove-cli `tests/multicam.rs` (3 synced cameras + 1 unrelated file, one revision; MCP contract of show/switch); UI angle grid and number keys |
| 4 Fork, port, save range | 4.1–4.2 yes | acac36c | ove-projection `tests/fork.rs` (no-edit port = no revision property, preference); ove-cli fork/port test; `tests/timelines_range.rs` SSIM 0.9976 and undo |
| 5 Integration | 5.1, 5.2 open | — | need the built app on macOS and Windows, and a 10-minute live agent session |

Measured numbers are in design.md, Results. Release benchmark, 3 nest levels at 1080 lines on the CPU backend:
27.11 ms/frame nested against 6.17 ms/frame flat.

## Final full-count checks (OVE_PROPTEST_CASES unset)

- `cargo fmt --check`: clean. `cargo clippy -D warnings` on ove-core, ove-projection, ove-render, ove-edit, ove-tools,
  ove-cli, ove-store, ove-desktop (all targets, all features): clean.
- `cargo test`: ove-core, ove-projection, ove-render, ove-edit, ove-store (all features), ove-tools (all features),
  ove-cli (`--features media`), ove-desktop: 121 test binaries `ok`, 0 failed.
- `cargo deny check`: advisories ok, bans ok, licenses ok, sources ok.
- `openspec validate --strict`: valid.
- UI: typecheck 0 errors, lint clean, vitest 51 files / 293 tests passed.

## Decisions to review

- The migration is implicit (no schema version bump): `tl_main` is synthesised on read, tracks without `timelineId`
  belong to it, `tl_main` takes aspect and fps from the project, and `timelines` is written only when there is more
  than the plain main timeline. Older builds open a multi-timeline project as one timeline and refuse nest items.
- Scoped apply merges on per-timeline views and splices the result back, so other timelines cannot change by
  construction; foreign ids in a file are renamed or reported as conflicts.
- Rendering and the mix render the main timeline only; nest and multicam items draw their timelines recursively.
- Ripples and requests without named tracks stay inside one timeline (change in ove-edit `work.rs` and `verbs.rs`).

## Gaps

- The viewer shows the main timeline only; a non-main tab edits its tracks but the preview stays on the main program.
- The angle grid uses media thumbnails, not live frames per angle.
- Nest and program items with `playbackSpeed` other than 1 map time for the picture but not for nested sound.

## Edits outside owned files

`crates/ove-store/src/undo.rs` (new op arms), `crates/ove-store/src/project.rs` (writes `timelines/<id>.tsx`),
`crates/ove-tools/src/lib.rs` (suggestion tie-break), `crates/ove-tools/src/tools/audio_intel.rs` (re-export
`bundle_audio`), `crates/ove-tools/src/tools/export_range.rs` (main-timeline tracks, keep nested items),
`crates/ove-edit/src/work.rs` and `verbs.rs` (ripple scope), `crates/ove-cli/src/main.rs` and `versions.rs` (new
subcommands), `crates/ove-core/tests/document.rs`, `crates/ove-projection/tests/kind_change.rs`,
`apps/desktop/src-tauri/src/projects.rs` and `lib.rs`, `apps/desktop/ui/src/Editor.tsx`, `bridge.ts`, `keys.ts`,
`Shortcuts.tsx`, `styles.css`, docs (`docs/spec/document-model.md`, `projection-format.md`, `docs/cli/timeline.md`,
`versions.md`, new `timelines.md`), regenerated `bindings.ts`, tool goldens, `docs/cli/tools.md`,
`docs/spec/project.schema.json`, `project-schema-v1.md`, `timeline.d.ts`.
