# Design: add-speakers-and-caption-tools

## Context

See proposal.md (Why). Builds on `captions` (21 styles, caption items with word timings), `add-transcript-editing`
(timeline transcript, speech masks) and `add-model-runtime`. Today segmentation uses fixed limits (42 characters,
3.5 s, 0.6 s pause) in `ove-transcribe/src/segment.rs`, and the gallery previews are drawn in CSS, which can differ from
the export. Requirements: specs/speaker-identity, specs/caption-tools.

## Goals / Non-Goals

**Goals:**
- The same person gets the same speaker in every file of a project, fully offline.
- Speaker names and colours are document data, so renames are revisions and agents can change them.
- Caption layout limits that match what export draws.
- Subtitle files in both directions.

**Non-Goals:**
- Separating overlapping speakers; machine translation without an agent; profanity masking.

## Decisions

### D1. Speaker detection: embeddings and clustering on this computer
Over speech cells from the voice-activity mask, compute a speaker embedding for 1.5 s windows with a 0.75 s hop.
Cluster each file's windows by agglomerative clustering with a cosine threshold. Each word gets the majority label of
the windows it overlaps. Model candidates: a CAM++-class or ResNet34-class speaker model in ONNX form, about 26–28 MB,
run through the shared runtime. The weight licence is checked before pinning (Open Questions).
Alternatives: speaker labels from a cloud recogniser (not offline, costs money); pitch heuristics (fail for similar
voices).

### D2. Cross-file matching: assignment, not first-come
Each file's clusters are matched to the project registry centroids with an optimal one-to-one assignment (Hungarian
method) above a similarity threshold. Unmatched clusters become new speakers. Centroids are updated as a weighted mean.
Alternative: greedy matching in processing order (results depend on the order files were analysed).

### D3. Where speaker data lives
- Analysis results (embeddings, clusters, centroids) are cache data in the bundle, keyed by content identity.
- The project speaker list (`id`, `name`, `color`) is document data, changed with the existing project update op.
- Per-media corrections (merge two speakers, split one) are a per-media `speakerMap`, changed with the media update op.
- The `timeline.tsx` header prints the speaker list, so an agent renames "S2" to "Host" through apply.
Alternatives: store everything in the cache (renames would not be revisions and would not merge); new op kinds (more
schema surface for no gain).

### D4. Caption building
Segmentation gains `maxWords`, `maxChars`, `maxLines`, `maxGap` (0–2 s, default 0.5 s), and `case` (as written, upper,
lower, sentence). Splitting order: sentence end, clause boundary, then the word nearest the middle, until a chunk
passes all limits. The line-fit check measures the chunk with the renderer's text layout for the chosen preset and
canvas size; glyph advances are cached per preset. A gap pass extends a caption to the next one when the gap is at most
`maxGap`; on overlap, the shorter caption gives up the overlap.
Alternatives: character count only (wrong for proportional fonts and CJK); a separate layout estimate in the UI
(differs from export).

### D5. Subtitle files
Own parser and writer. Parser: blank-line separated blocks, optional index or cue id, times as `HH:MM:SS.mmm` or
`MM:SS.mmm` with `.` or `,`, markup tags removed, HTML entities decoded. Encoding: BOM sniffing, then UTF-8, then a
Windows-1252 fallback. Import keeps the file's timing and creates caption items without word timings on a new caption
track, as one revision. Export writes SRT or WebVTT from a caption track, optionally with word timestamps in WebVTT.
Alternatives: a third-party subtitle crate (licence and maintenance risk for a small format).

### D6. Gallery previews from the renderer
The Captions panel shows each preset as a short looping preview rendered by `ove-render` and cached per preset and
canvas aspect. CSS previews are removed.
Alternative: keep CSS previews (they drift from the export).

### D7. Per-word styles
Per-word styles use the item's `textSpans` list, which add-viewer-interaction-and-text-fills added for text and caption
items: a word index range with `color`, `scale` and `fontWeight` (emphasis is bold, weight 700), plus `fontStyle` and
`backgroundColor`. It is in the schema, prints in `timeline.tsx`, is typed in `timeline.d.ts`, merges like any field,
and apply drops spans past the last word with a warning naming the item (`textSpans.dropped`). The caption renderer
already draws it, and word animations still apply on top. This change adds the Inspector part: click a word of the
caption, then set its colour, size and emphasis; each change is one revision.
Alternatives: a `style` inside each word timing (a second way to say the same thing, which print, merge and the
renderer would all have to learn); split a caption into several text items per styled word (breaks timing and
editing).

### D8. Translation through the agent
`translate_captions {track, language}` asks the connected agent (in-app or external) for the text of each caption id
as strict JSON. The editor checks that the id set matches, retries once on a mismatch, then writes a new caption track
with `language` set and the same item timings. Word timings are spread by character share so word animations still
run. All of it is one revision.
Alternatives: a bundled translation model (permissive high-quality models are large; common ones are non-commercial).

## Risks / Trade-offs

- [Speakers merged or split wrongly] → threshold setting, manual merge and split, and corrections stored per media;
  detect with a diarization error rate (DER) fixture in CI.
- [Embedding speed on CPU] → measured; target at most 5% of real time; detect with a benchmark in Results.
- [Weight licence not permissive] → licence check before pinning; the alternative model is kept as a fallback; detect
  with the licence review recorded in this file.
- [Layout cost of the fit check] → cache glyph advances per preset; detect with a 1-hour transcript segmentation
  benchmark.
- [Agent translation drops or changes ids] → id-set validation and one retry, otherwise a named error and no
  revision; detect with a mock-agent test.
- [Schema growth] → all new fields are optional with migration entries; detect with round-trip and migration tests.

## Migration Plan

Additive. New document fields are optional and default to absent; older documents open unchanged. A document saved
with the new fields keeps them through the existing unknown-field round trip in older builds.

## Open Questions

- Waves proceed in the order of the master plan.
- Models download on first use; downloads above 50 MB need explicit consent (the speaker model is below that).
- Diarization model weight licences must be verified before a model is pinned; if neither candidate is permissive,
  this capability waits.
- GPU vendor runtimes that need a licence ruling (DirectML) are off by default; CPU is the fallback.

## Speaker model licence review (task 1.1, gate 3)

Checked 2026-12-02. The gate asks for permissive weights, not only permissive code.

| Candidate | Code | Weights | Result |
| --- | --- | --- | --- |
| CAM++ VoxCeleb (`iic/speech_campplus_sv_en_voxceleb_16k`, ModelScope) | Apache-2.0 (3D-Speaker) | Apache-2.0: the model card front matter at commit `032b8131…` and the ModelScope `License` field | Chosen |
| WeSpeaker ResNet34 VoxCeleb | Apache-2.0 | WeSpeaker's own docs say pretrained models follow their dataset's licence (VoxCeleb: CC BY 4.0); some Hugging Face copies say Apache-2.0. The sources disagree. | Not chosen: unclear weights licence, and CC BY 4.0 is not on our list |

CAM++ was trained on VoxCeleb2 (CC BY 4.0 data). The dataset licence covers the data; the weights' publisher releases
the weights under Apache-2.0. This is recorded in `tools/notices/campplus.md`.

Files: the app uses the sherpa-onnx project's ONNX conversion (Apache-2.0), a GitHub release asset pinned by SHA-256
and size. The upstream checkpoint is PyTorch, so the conversion is what makes the upstream model usable as published;
no export of our own and no hosting is needed, and nothing was published. The conversion was checked against the
checkpoint with `OVE_PYTHON -I` (checkpoint in its own folder, SHA-256 recorded, loaded with `weights_only=True`):
cosine 1.000000 on the three example recordings of the model repository. The release asset was uploaded again on
2026-11-19; a changed upload fails the SHA-256 check and does not install. If that happens, the model moves under the
owner's single hosting decision.

Download: 29.6 MB, below the 50 MB line, but it always needs the person's consent (`manifest::ALWAYS_ASK`), shows its
size, host and licence, and agents never start it.

The model takes 80-band Kaldi-style filter-bank frames with the mean over time removed (`feature_normalize_type:
global-mean`), computed from samples in -1..1, and gives a 512-value embedding. The app computes the filter bank
itself (`ove-analyze/src/speakers/fbank.rs`); the parity test compares it to the reference's frames.

## Results

### Speakers (tasks 1.2, 1.3), Windows 11 x64, CPU, 2026-12-02

Fixtures: `tools/speaker-fixture/make-fixture.ps1` builds them with the speech voices built into Windows (nothing is
downloaded or committed). The reference marks each sentence where the voice is audible. Test:
`crates/ove-cli/tests/speakers_model.rs` (ignored by default; it needs the fixtures, the model files and ONNX Runtime).

| Measure | Result |
| --- | --- |
| DER, 2 voices, 10.3 min (`two-speakers`, 145 sentences), collar 0.25 s | 0.00% (missed 0.0 s, false alarm 0.0 s, confusion 0.0 s); 2 speakers found |
| DER, same fixture, no collar | 1.96% |
| DER, two real voices (the model repository's three example recordings joined, 25 s), collar 0.25 s | 5.06%; 2 speakers found |
| Cross-file: voice A in 3 files (`file-a` with B, `file-b` with C, `file-c` alone) | one speaker (S1) in all three; 3 speakers in total |
| Two analysis orders (a, b, c and c, b, a; each file analysed alone, then identified together) | identical `speakerMap`s |
| Speed: identify on the 10.3 min file, first run (voice activity, filter bank, embeddings in the model worker, clustering; worker start included) | 7.7 s = 1.25% of real time (target at most 5%) |
| Identify again from the cache | 0.11 s |
| Filter bank against the reference implementation | largest difference below 2e-3 (log energy) |

Limits of these numbers: synthetic voices are easier to tell apart than real people, and the real-voice sample is
short. A labelled real interview is on the owner checklist, with the macOS speed.

### Captions (tasks 2.1, 3.1), Windows 11 x64, 2026-12-02

| Measure | Result |
| --- | --- |
| Segmentation of a 1-hour transcript (10,800 words, about 3,000 different words), 2-line limit measured with the renderer's caption layout, release build, cold measurement cache | 9:16: 3.98 s (2,609 captions); 16:9: 2.83 s (1,380 captions) |
| Same, debug build | 9:16: 4.77 s; 16:9: 3.33 s |
| 2-line limit at 9:16 and 16:9 (`crates/ove-cli/tests/captions.rs`) | no caption above 2 lines at the reference size or at twice it; texts pinned in `tests/golden/captions-*.txt` |
| Gallery previews (`crates/ove-render/tests/caption_preview.rs`) | all 21 styles: every preview frame equals the export frame at the same caption time, at 9:16 and 16:9 |

The measurement cache keeps the size of every word it has drawn (layout needs only sizes), so each different word is
rasterised once. Before that change the same 1-hour run took 13.1 s (debug), because the 600-image cache was cleared
over and over.

### Integration checks in the app (tasks 4.1a, 4.2a, 4.3), Windows 11 x64, 2026-12-03 (batch B8c)

App e2e flows in `apps/desktop/e2e-app/flows-verify.mjs`, debug build of `dev` (1424f8e and later), fixtures from
`tools/speaker-fixture/make-fixture.ps1`, model store of the e2e run (speaker model and ONNX Runtime installed through
the app's install command).

- 4.1a "speakers: a 3-file podcast …": Speakers panel → Find speakers on `file-a`, `file-b`, `file-c` in one
  project: one revision ("identify speakers: 3 new speakers in 3 files"). Voice A (David) is S1 in all three files
  (by overlap with the reference sentences), B is S2 and C is S3. Rename S1 to "Host" in the panel (Enter) and
  recolour it to #00ff00 with the colour input: one revision each ("rename speaker S1 \"S1\" to \"Host\"",
  "recolour speaker S1 to #00ff00"), both listed in the History panel. With Tint on, the clip waveforms show 8,353
  green pixels. Three Undo presses take back the recolour, the rename and the identification, in that order.
- 4.3 "speakers over MCP …": an `ove mcp --project` session edits the printed header line
  (` * speakers: S1 "S1" …` to `S1 "Narrator"`) with `apply_timeline`; the receipt says "changed 1 speaker" and
  `viaApp: true`; the Speakers panel shows "Narrator" 56 ms after the call was sent. The agent then adds
  `textSpans={[{from: 1, to: 1, color: "#ffdd00", scale: 1.4}]}` to the first caption (a styled keyword); the item
  in the app has the span 55 ms after the call. `export_subtitles` with word timestamps wrote a WebVTT file of 27 cues.
- 4.2a "captions tools …", the parts without the assistant: auto-captions on `file-a` with at most 32 characters and
  2 lines: one revision, 30 captions, the longest 31 characters. `export_subtitles_file` wrote SRT and WebVTT; full
  FFmpeg (the subtitle readers that mpv, VLC and other common players are built on) read each back with 30 cues whose
  text and times match the caption items to the millisecond. An SRT file imported as a new caption track: one
  revision, two captions at 1–2.5 s and 3–4.25 s. Opening the files in a player's window was not done (shared PC).

- 4.2a, the translation (release build, installed Claude Code as the chat assistant, `OVE_E2E_REAL_AGENTS=1`):
  Captions panel → Ask the assistant → Translate the captions; the chat opens with the request and the caption track
  as a chip, Send; after 22 s "Changed 14 items": a second caption track with 14 captions at the same times, first
  "Este proyecto tiene un final". `export_subtitles` wrote it as SRT and FFmpeg read it back.
- 4.2a, a common player: VLC 3.0.24 (installed on the machine) opened a black 60 s video with the exported
  `captions.srt` and `captions.vtt` as subtitle files and burnt them in (`--sout transcode{soverlay}`). Frames
  at each cue's middle show text for 30 of 30 cues (SRT) and 29 of 30 (WebVTT; the 0.5 s cue at 13.96 s missed);
  in 11 of 13 gaps between cues no text shows; in the 0.7 s and 0.9 s gaps after the cues ending at 4.44 s and 8.62 s
  VLC kept the previous caption on screen (both formats; the files end those cues at those times, as FFmpeg reads
  them).
- 4.2a, burnt in with libass (2026-12-04, batch B9b): the same flow now renders each exported file with FFmpeg's
  `subtitles` filter (libass, the renderer that mpv and many other players use) on a black 54 s video at 25 fps,
  256x144, and reads every frame back. Cue times are the same as in the run above (gaps after 4.44 s and 8.62 s
  included). SRT and WebVTT alike: 1,350 frames; each of the 30 cues shows text at its middle frame; all 311 gap
  frames (before the first cue, the 12 gaps between cues and after the last, more than 10 ms from a cue edge, since
  libass keeps centisecond times) are empty. So the files end their cues correctly; VLC's held captions were VLC's
  own. FFmpeg 9.1 full build (gyan.dev, with libass); flow "captions tools" in `apps/desktop/e2e-app/flows-verify.mjs`.

### macOS verification (Apple M4, macOS 26.6.2, 2026-12-13)

- macOS fixtures from `tools/speaker-fixture/make-fixture.py` (voices Daniel, Samantha, Karen): two-speakers 508.7 s,
  2 speakers found, DER 0.00% with the 0.25 s collar (5.32% without); identify in 6.8 s (1.33% of real time), model
  worker start included. `one_voice_in_three_files_is_one_speaker_in_any_analysis_order`: with Karen as voice C, Samantha and Karen
  (both female) merged into one speaker; with Moira (Irish English, as the Windows set uses a UK voice) or Tessa, both
  analysis orders find 3 speakers and voice A is one speaker in all three files. The fixture script uses Moira.
