# Design: add-timelines-nesting-and-multicam

## Context

See proposal.md (Why). Builds on `project-document`, `timeline-projection`, `edit-planners`, `timeline-markers`,
`project-versions`. Requirements: specs/multiple-timelines, specs/multicam.

Current state: the document has one implicit timeline; `<timeline>` contains only `<track>` elements; `aspect` is a
project field. Merge is a keyed 3-way merge per item and field (generalised to keyed entities by
`add-markers-keyframe-lanes-and-versions`).

## Goals / Non-Goals

**Goals:**
- Several timelines with no risk that editing one changes another by accident.
- Nesting and flattening that keep item identity.
- Multicam angle switches that are small, readable diffs.

**Non-Goals:**
- Separate revision logs per timeline. One project, one log.
- A nested timeline with its own media library.

## Decisions

### D1. Timelines as entities, tracks point to them
`project.timelines` is a keyed map `{id, name, aspect, fps, kind}`. Each track has `timelineId`. Items belong to a
timeline through their track. Migration wraps existing tracks into `tl_main` and moves the project `aspect` onto it.
Alternatives: nested arrays of tracks inside timelines (moves track identity under a parent; merge gets an extra
level); one document per timeline (cross-timeline nesting and one history become hard).

### D2. One file per timeline, scoped apply
`timeline.tsx` prints `tl_main`, so every existing caller keeps working. Other timelines print to
`timelines/<id>.tsx` with root `<timeline id name aspect fps kind>`. Applying a file treats only its own timeline's
tracks and items as present or absent. The header `rev` stays global, so there is one merge base.
Alternative: all timelines in one file (large files, and an agent edit could delete another timeline by omission).

### D3. Nest items
New item type `nest`: `<nest id="n1" timeline="tl_intro" start={10} end={18} in={2}/>`. Invariants:
`nest.timeline.exists` and `nest.acyclic` (depth-first check, depth ≤ 8). Deleting a timeline that a nest uses is
refused and lists the nest items. Rendering evaluates the child timeline with a time offset and fits its canvas into
the parent; results are cached per child timeline and the revision of its subtree.
Alternative: flatten at render time with prefixed ids (identity differs between preview and document).

### D4. Nest and flatten keep ids
`nest(selection)` creates a timeline and tracks, moves the selected items by changing their `trackId`, shifts their
times to start at 0, and inserts one `nest` item. Ids do not change. `flatten(nest)` moves items back with remapped
times and trims, and reports properties on the nest item (effects, grade, transform) that cannot be pushed down.
Alternative: copy with new ids (breaks markers, history and agent references).

### D5. Multicam as a timeline kind
A multicam group is a timeline with `kind="multicam"`. Each track is one member with `role` angle, mic or both, and a
label. Sync offsets are the members' item positions, set by `sync_items` from `add-audio-intelligence`. The program is
an item `<multicam id timeline angle audio={[…]} start end in/>`. Switching angle over a range is a split by the
planner plus an `UpdateItem` of `angle`. Joining adjacent program items is done only at seams the planner created and
only when both sides are equal in every field.
Alternatives: switch angles by rewriting media references and trims (large diffs, fragile re-joins); one item per
angle per range on several tracks (cross-track atomicity rules).

### D6. Coverage
An angle switch over a range where the angle has no media is refused with `multicam.noCoverage` and the gap times.

### D7. Fork and port
`ove version fork <v> --as-timeline` creates a timeline from the version's main timeline with `forkedFrom {timeline,
rev, idMap}` and pins the base revision. `ove version port <fork>` prints the fork, maps ids back through `idMap`, and
runs the 3-way merge with base = the pinned revision onto the source timeline. Conflicts follow the existing policy.

### D8. Save range as media
The export side (render a range to `media/rendered/`, register it) belongs to `extend-export-formats-and-queue`. This
change adds the timeline action and the optional replace: remove the covered items in the range on the chosen tracks
and insert the rendered clip, in one revision.

### D9. Surfaces
CLI: `ove timeline new|rename|rm|list|nest|flatten`, `ove source print|apply --timeline <id>`, `ove multicam
create|switch|show`. MCP: `timeline` parameter on print and apply; multicam tools. GUI: a tab bar, double-click to
open a nest, angle switching from a multicam viewer grid and number keys.

## Risks / Trade-offs

- [An agent applies a stale per-timeline file] → each file's header `rev` is checked as today. Detected by a scoped
  apply property test.
- [Recursive render cost] → cache per child timeline and subtree revision; depth limit 8. Detected by a render
  benchmark with 3 levels of nesting.
- [Track id rename leaves a dangling angle] → track ids are stable; invariant `multicam.angle.exists` refuses it.
  Detected by an invariant unit test.
- [Migration of existing bundles] → migration is idempotent and runs on open; the old projection path is unchanged.
  Detected by opening the existing corpus bundles in a migration test.

## Migration Plan

On open, documents without `timelines` gain `tl_main`, every track gets `timelineId = tl_main`, and the project
`aspect` is copied onto `tl_main`. The project `aspect` stays as a read alias for one release.

As implemented, the migration is implicit and needs no schema version bump: reading a document without
`timelines` gives it the main timeline `tl_main` in memory, a track without `timelineId` belongs to `tl_main`, and
`tl_main` takes its aspect ratio and frame rate from the project (`aspectRatio`, `fps`), so there is one value, not
a copy to keep in step. `timelines` is written only when the project has more than the plain main timeline, so a
project that uses none of this change writes byte-identical `project.json` and `timeline.tsx` (the corpus round-trip
and golden tests are unchanged). Risk: a build from before this change opens a project with several timelines as one
timeline holding every track and refuses nest items (`enum.known`); it never writes a project it cannot validate.

## Open Questions

- Owner decisions still open across the plan, with the defaults this change assumes: waves proceed in master-plan
  order; models and runtimes download on first use with explicit consent above 50 MB; DirectML off by default pending
  a licence ruling; SVT-AV1 excluded pending a ruling; remote model catalog is an embedded copy plus an optional signed
  remote URL (host to be decided); community skill catalog URL is configurable and 3 original starter skills ship.
  None of these block this change.
- Whether nests can have a different frame rate from the parent (assumed yes, with frame-accurate resampling of time).

## Results

Measured on the Windows 11 x64 development machine (debug build unless noted), 2026-12-02.

- **Migration (1.1).** Every projection corpus bundle and the core fixtures open with one timeline `tl_main` holding
  every track, print to the same golden `timeline.tsx` and write byte-identical `project.json`
  (`ove-core/tests/timelines.rs`, `ove-projection/tests/corpus.rs`). All render golden tests of `ove-render` pass
  unchanged (18 test binaries), so existing projects render identical frames.
- **Scoped apply (1.2).** Property `a_scoped_apply_never_changes_another_timeline`: 10,000 cases, with random files
  for one of three timelines applied over random concurrent edits, both conflict preferences; no case changed another
  timeline (tracks, track order, items, timeline entity, effective aspect and frame rate, markers). 10,000 cases run in
  5.5 s. A companion check shows the property is not vacuous: of 300 generated files at least 70 % apply and at least
  50 % change their timeline.
- **Nested render (2.2).** Frames inside a nest match the child timeline rendered alone within 2 levels of 255 (CPU
  backend); a 9:16 nest in a 16:9 frame is pillarboxed; nested frames are cached per child timeline, time, size and
  subtree fingerprint (a repeat frame is reused; an edit inside the child redraws; an edit outside it does not).
  Benchmark, 3 levels of nesting against the same titles flat, 1080 lines, CPU backend, release build: 27.11 ms per frame
  nested against 6.17 ms flat (30 frames; 93 nested frames drawn, each level a CPU read-back of a 1920×1080 canvas).
  Static nested content at a new time is drawn again (the cache key holds the child time); the cost is the per-level
  read-back, which the GPU backend can avoid later by keeping the nested canvas on the device.
- **Nest and flatten (2.3).** Property: flatten after nest gives back the original document (content-equal, so it
  renders the same), 1,000 cases by default; a ripple or a split without named tracks stays inside one timeline.
- **Multicam (3.1–3.4).** Three synthetic cameras of one scene recorded 0 s, 2.5 s and 6 s late sync to within 2 ms
  with confidence above 0.2; an unrelated recording stays at 0 marked low confidence; the whole group is one revision.
  Properties (1,000 cases each): any sequence of switches keeps program timing (pieces tile the range and stay in
  sync); a switch followed by the switch back gives back the original items. A switch to an angle without footage is
  refused with `multicam.noCoverage` and the uncovered times.
- **Fork and port (4.1).** Property: a port with no fork edits creates no revision whatever the source did since the
  version (1,000 cases); conflicts keep the file side with `file` and the source side with `editor`.
- **Save range as media (4.2).** Render in place over a nest of another timeline: SSIM of the frame at 8 s against the
  timeline before the replace 0.9976; the other timelines are untouched; one undo restores the replaced items.

Not measured here: the integration checks of group 5 need the built app on macOS and Windows (5.1) and a 10-minute
live agent session against the running app (5.2).

### Integration check in the app (task 5.1a), Windows 11 x64, 2026-12-03 (batch B8c)

App e2e flow "timelines: a second timeline, nest and flatten, …" (`apps/desktop/e2e-app/flows-verify.mjs`, debug
build). Each step is checked to add exactly one entry to History, then undone and redone with the app's buttons:

- Nest two Main clips from the clip menu (Nest 2 items): one revision; this makes the second timeline.
- A third timeline from the tab bar's "+": one revision. Finding: the tab bar, and with it "+", shows only once a
  project has two timelines, so a person cannot start a second empty timeline from the GUI of a one-timeline project
  (only by nesting, or through `new_timeline` / `ove timeline new`).
- Flatten the nest from the clip menu: one revision.
- Multicam from three 20 s camera files whose sound starts 0, 0.8 and 1.6 s apart: `create_multicam` (an MCP tool;
  the GUI has no create command) is one revision; the angle grid shows three angles while the playhead is on the
  program item; clicking angles 2 and 3 at two playhead positions is one revision each, and `show_multicam` then
  lists the program cut split at the switch points with angles cam-0, cam-1, cam-2.
- Fork a saved version ("cut one") with `fork_version`: one revision, a timeline "Alt cut" (6 tracks, 11 items); an
  item moved 0.5 s in the fork with `apply_timeline --timeline`; `port_version` brings it back: one revision.
- Save range as media (X marks the first clip, then the range menu): one revision, one new media entry; Undo removes
  it.

### Agent round trip (task 5.2), Windows 11 x64, release build, 2026-12-03 (batch B8c)

App e2e flow "timelines round trip: …" (10 minutes). A second timeline "Agent timeline"; an `ove mcp --project`
session prints it (`print_timeline --timeline`, the `timelines/<id>.tsx` file), adds a track with ten titles, then
keeps changing one title's `textContent` every 0.4–1 s with `apply_timeline` against the rev it printed. At the
same time the person changes ten titles on Main through the app every 0.3–0.8 s.

| Measure | Result |
| --- | --- |
| Agent edits applied | 814 (0 refused) |
| Person edits | 1,014 |
| Revisions in History at the end | 500 (the list shows the last 500) |
| Lost edits (final text of every title equals the last value written for it) | 0 |
| Items on the other timeline's tracks (cross-timeline changes) | 0 |
