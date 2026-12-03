# Design: improve-interchange-and-packaging

## Context

See proposal.md (Why). `ove-interchange` exports and imports FCPXML 1.11, FCP7 XML, CMX3600 EDL and OTIO through a
small model of tracks and clips (media, timing, speed). `report.rs` lists what will not carry over before writing; it
lists transform, crop, opacity, keyframes, volume and fades as not carried in every format. Import adds new tracks as one
revision. Bundles already mark media as `ownedByBundle`, and `relink_media` exists as an op. Requirements:
specs/interchange-fidelity, specs/project-packaging.

## Goals / Non-Goals

**Goals:**
- A finishing editor opens our export with the framing, opacity and audio levels the person set.
- OTIO round trip without loss, so OTIO is a safe archive format.
- A project folder that opens on another computer with no offline media.

**Non-Goals:**
- Pixel-exact colour or effect matching across editors.
- Writing editor-native project files.

## Decisions

### D1. Extended interchange model
`model::Clip` gains `transform {x, y, scale, rotation, flip_x}`, `crop {l, t, r, b}`, `opacity`, `volume_db`, `fades`,
`keyframes: [{property, points}]`, `enabled`, and `source_timecode` (rational frames and rate, from the media probe).
All values use our document units; each writer converts. The model stays format-neutral.
Alternative: convert per format directly from the document (duplicated logic, harder to test).

### D2. FCPXML target and version
`fcpxml.rs` takes `Target { Resolve, FinalCutPro }` and `Version { 1.10 ..= 1.14 }`; default target Resolve, default
version 1.10 (the widest accepted). The writer keeps one code path and switches value encodings per target, based on
our own round-trip measurements:
- Position: Final Cut uses the published units; Resolve reads position relative to frame height and to the conform-fit
  scale, so the writer converts and records the conversion in a comment.
- Scale: relative to the conform fit for Resolve.
- Rotation sign and crop representation per target.
- Audio-only or video-only use of a source with both: written as a compound reference for the target that ignores
  per-clip enable flags.
- Retimes: a time map over the whole media for the target that needs it.
- Keyframe times offset by the clip start where the target expects clip-relative times.
- Volume in dB.
The exact factors are fixed by round-trip tests in Resolve 19/20 and Final Cut Pro 11 (task 2.3) and recorded in
`docs/cli/interchange.md`.
Alternatives: one encoding following the published format only (wrong framing in Resolve); a separate writer per target
(duplicated code for the 90 % that is shared).

### D3. FCP7 XML motion and opacity
`xmeml.rs` writes the Basic Motion filter (centre, scale, rotation), Crop filter, Opacity filter and Audio Levels
keyframes. Import reads the same filters.

### D4. Lossless OTIO
Each OTIO clip carries the full document item (all fields, including unknown ones) under `metadata.ove`, plus a format
version. Import prefers `metadata.ove` when present and its version is supported, and falls back to the OTIO-native
fields otherwise. Other tools keep unknown metadata, so a round trip through them keeps our data unless they drop it,
which the import report then shows.

### D5. Import of extended properties
Each reader maps the target-specific encodings back through the same conversion tables as the writer, so export then
import returns the same values within stated tolerances (position ±0.5 px, scale ±0.1 %, rotation ±0.01°, volume ±0.1
dB). Import stays one revision that adds tracks.

### D6. Fidelity report per target
`report.rs` lists, for the chosen format, target and version, every property used in the timeline that will not carry,
with counts and example item names. The export dialog shows it before writing; the CLI prints it, and `--json`
returns it; the report is part of the MCP result.

### D7. Packaging pipeline
`ove-store::package` runs as a job in the export queue:
1. Check free space on the destination against the estimated size (media bytes plus 10 %); refuse when short.
2. Copy the bundle, including the revision log, to `<dest>.partial`.
3. Copy each media file once, deduplicated by content id (size plus hashes of three 1 MiB samples, then a full hash on
   a match), into `media/`, with unique names.
4. In the copy, apply one `RelinkMedia` batch that points every media entry at its packaged file and marks it
   `ownedByBundle`. Nothing writes `project.json` directly.
5. Optional `--trim-to-used --handles <s>`: transcode only the used ranges plus handles (ProRes 422 HQ or H.264 via the
   export pipeline) and adjust item in-points in the same batch.
6. Optional `--include-proxies`, optional `--zip`.
7. Rename `<dest>.partial` to `<dest>` and write `package-report.json` (files collected, missing, deduplicated, bytes,
   fonts used but not included).
Missing media stays referenced and is listed in the report; packaging does not fail because of it unless `--strict`.
Alternative: copy files and rewrite paths in `project.json` (breaks the document pipeline rule and the revision log).

Queue integration (decided with the CTO during apply): package jobs use the single existing export queue. The job
file gains a typed `package: Option<PackageSpec>` (dest, trim to used, handles, proxies, zip, strict; absent for
renders, so older job files still load). `run_worker` takes a package runner closure (job, cancel flag, progress);
its only caller, the `ove-tools` wrapper behind `ove export --worker`, passes `ove_store::package` with the export
pipeline as the trimmer, so nothing is registered globally. Error codes are `package.*`. A restarted attempt deletes a
stale `<dest>.partial` first. The job pins and releases its revision like an export. The job's `out` is
`<dest>.partial`, created when the job is queued: a worker from an older build, which drops the unknown field and
renders instead, cannot rename its file over that folder, so it writes no video there. Builds without media support
refuse with `export.unavailable`.
Alternatives: a `OnceLock` runner registered at start-up (hidden global state); a second queue in `ove-store` (two
queues for the Exports panel to merge, two workers).

### D8. Surfaces
- CLI: `ove timeline export <project> <out> --format fcpxml --target resolve --version 1.10`; `ove timeline import` reads
  extended properties automatically; `ove project package <project> <dest> [--trim-to-used --handles 2] [--include-proxies]
  [--zip] [--strict]`.
- MCP: `export_timeline` and `import_timeline` gain `target` and `version`; `package_project` returns a job id.
- UI: target and version pickers in the timeline-export dialog with the fidelity report; File → Package Project with
  options, progress in the Exports panel and the report at the end.

## Risks / Trade-offs

- [Editors change their FCPXML reading between releases] → target and version are explicit, conversion tables are
  versioned, and a manual round-trip checklist per editor release lives in `docs/cli/interchange.md`. Detection: the
  integration task compares re-rendered frames with SSIM.
- [OTIO tools drop custom metadata] → import report shows when `metadata.ove` is missing and falls back to native
  fields. Detection: round-trip test through the OTIO reference library's adapters.
- [Packaging a large project fills the disk] → free-space check before copying and `.partial` staging. Detection: test
  with a destination too small.
- [Content-id collision on edited files of identical size] → confirm with a full hash before deduplicating. Detection:
  unit test with two files that differ outside the sampled regions.
- [Trim-to-used re-encodes lose quality] → ProRes 422 HQ default, handles configurable, originals untouched.

## Migration Plan

No document migration. Existing FCPXML exports default to target Resolve, version 1.10; `--version 1.11` keeps today's
output version.

## Open Questions

- Wave order: this change proceeds in the master-plan order (wave 4) unless the owner reprioritises.
- Default FCPXML target: Resolve (proposed, the most common cross-platform finishing tool) or Final Cut Pro.
- Trim-to-used intermediate on Windows: DNxHR HQ or ProRes through the FFmpeg encoder; follows the decision in
  `extend-export-formats-and-queue`.

## Results

### Group 1: interchange model and OTIO (Windows 11 x64)

- The model's extended properties live in `crates/ove-interchange/src/props.rs` in document units. Volume is a
  linear-amplitude percent in the document, so `volume_db = 20·log10(volume / 100)`; silence is written as −96 dB.
- Source timecode reuses the media record's `sourceTimecode` written by the probe from `add-audio-intelligence`. The
  interchange crate reads the JSON and does not depend on the media crate.
- Hidden items are now written as disabled clips instead of being left out. Only the EDL leaves them out and reports
  it.
- OTIO export keeps every item, including captions, motion graphics, adjustment layers and placeholders. Each clip
  carries `metadata.ove = {version, item, media}`, and each track carries `metadata.ove = {version, track}`. Import
  rebuilds each document track once, however many lanes it was spread over. Non-audio tracks go above the existing
  tracks and audio tracks go below them, both in the original order.
- Media fields that point into the source bundle (`thumbnailIds`, `waveformId`, `albumArtId`) are left out on import.
  The new project makes its own.
- `tests/fidelity.rs` checks the lossless round trip: 9 items (effects, colour grades, keyframes, a caption, a title,
  an adjustment layer, a placeholder, a hidden clip, an unknown field) come back equal field by field, apart from
  ids. It also checks a stripped file (cuts, media and the hidden state come back, and one note lists what was not
  restored) and a file from a newer `metadata.ove` version (native fallback with a note).

### Group 2: FCPXML and FCP7 XML (Windows 11 x64)

- Accepted FCPXML versions (provisional until task 2.3): Resolve 1.10–1.12, Final Cut Pro 1.10–1.14. Default:
  Resolve 1.10. Asking Resolve for 1.14 is refused with "DaVinci Resolve does not open FCPXML 1.14; use 1.10, 1.11,
  1.12".
- Deviation from D2: one-sided use for Resolve is a `clip` that holds only the used `audio` or `video` component, not
  a compound clip. A compound would still hold an asset clip whose enable flag Resolve ignores. This is noted in
  `docs/cli/interchange.md`.
- Footage whose size differs from the sequence gets its own `format` resource with its width and height. Editors and
  our reader then know its conform fit. Example: 4K footage in a 608×1080 (9:16) sequence at our scale 1.2 is written
  as scale 3.7895.
- Our files name their target in a leading XML comment, so the reader uses the same table. Files from other tools are
  read with the Final Cut Pro encodings. The reader also tells a clip-length time map (start = in-point) from a
  whole-media one.
- FCP7 XML: Basic Motion, Crop, Opacity and Audio Levels. Audio fades are `start-black` / `end-black` transitions,
  so level keyframes stay as they were. The linked A1 sound folds its level and fades back into the V1 clip on
  import. A muted video clip is written without its linked sound and comes back as picture-only use.
- Round trips within the spec tolerances (position ±0.5 px, scale ±0.1 %, rotation ±0.01°, volume ±0.1 dB,
  keyframes ±1 frame) pass for FCPXML (both targets), FCP7 XML and OTIO, for 6 clips including a retimed clip, a
  hidden clip and audio-only use of a video file (`tests/fcpxml_targets.rs`, `tests/xmeml_filters.rs`). FCP7 XML has
  no flip and no keyframe easing.
- Task 2.3 is open. It needs DaVinci Resolve 19/20 and Final Cut Pro 11 round trips with SSIM, on the owner's
  machines. The table and the manual checklist are in `docs/cli/interchange.md`.

### Group 3: fidelity report and surfaces (Windows 11 x64)

- The report now works per format and FCPXML target. It lists each lost property with the item count and up to three
  item names (`lost`), and `lines()` says "nothing will be lost" when nothing is lost. Checked scenarios: two blur
  effects in FCP7 XML give "effects: 2 items (Street, Market)"; cuts, scale and volume for Final Cut Pro (and for
  Resolve) give an empty report.
- FCPXML and FCP7 XML now write the fill-height placement of footage whose size differs from the frame, even when
  nobody moved it. A vertical project's fill-the-frame crop therefore carries when the footage size is known.
- Surfaces: `ove timeline export|import --target --version`; `target` and `version` on `export_timeline_file` and
  `import_timeline_file` (existing tool names kept; the registry goldens were regenerated); export dialog pickers
  fed by a new `fcpxml_targets` command. A refused version returns `format.unsupported` with the accepted versions.
  Import checks `--version` with `import.version`.

### Group 4: packaging (Windows 11 x64, debug build)

- Packaging speed (`packaging_speed`, an ignored test that writes 3 × 300 MB of external media, plus the fixture, to a
  folder on the same NVMe drive while other workers were building): 24.8 MB/s cold, then 126.5 MB/s and 192.5 MB/s
  in two warm runs, for 944.3 MB in 6 files. The speed includes content ids, the bundle copy and the relink revision.
  The macOS figure belongs to task 5.2.
- Deduplication: the same footage through two paths is copied once. Two 5 MiB files of the same size that differ only
  between the sampled regions have the same sampled id, but the full hash keeps them apart.
- Interrupted packaging: cancelling at 50 % progress leaves neither `<dest>` nor `<dest>.partial`. A stale
  `.partial` from an earlier attempt is replaced. "Not enough space" is checked before copying, against the bundle
  plus media plus 10 %, and says "needs about … and … is free".
- Opens elsewhere: the package is moved to another folder and the original media folders are renamed. All media
  that was online stays online, and the offline file stays referenced. The relink is one revision on top of the
  copied history. Not done: the check on a second user account (task 4.1 text). The cross-computer check in task 5.2
  covers it.
- Trim to used (`crates/ove-cli/tests/package.rs`, real media): 6 s used of a 60 s H.264 file with 2 s handles gives
  a 10.0 s ProRes MOV. The item's in-point moves from 30 s to 2 s into a file that starts at 28 s, which is the same
  source frame. Uses far apart become separate media entries (`<id>_p2`, …).
- Deviation from the task text: the app has no File menu. Packaging is a third tab, "Package project", in the export
  dialog. Its job shows in the Exports panel, and the dialog shows the report when the job is done. The same project
  keeps its id in the package, because the history is copied (a duplicate would get a new id and lose the history).

### Packaging in the built app (task 5.2a, Windows half), 2026-12-03 (batch B8c)

App e2e flow "package: …", release build. A project with 32 external media files (a 62 s 4K 10-bit HEVC clip, 30
small H.264 clips, one WAV; 119 MB) is packaged with `queue_package` (strict, no trim):

| Package | Time | Speed |
| --- | --- | --- |
| Folder | 1.4 s | 82.5 MB/s |
| Zip | 1.6 s | 75.8 MB/s |

The report lists no missing media. With the original folder renamed away, the package folder copied into another
folder and opened in the app (`open_project`, as Open with does): 32 media, none offline, all inside the package.
Copying to the other OS (the macOS half) is 5.2b. Same flow on the debug build: 42–59 MB/s (folder), 37–43 MB/s (zip).
