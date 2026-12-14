# Design: add-transcript-editing

## Context

See proposal.md (Why). Builds on `captions` (local recognition with word timings, per-bundle transcript cache) and on
`add-edit-planners-and-links` (ripple-delete planner, frame grid). Today the mapping from source words to timeline time
lives in the desktop crate (`captions.rs`), so the CLI and MCP cannot use it. Requirements: specs/transcript-editing.

## Goals / Non-Goals

**Goals:**
- One transcript model and one cut path for the GUI, CLI, MCP and the in-app assistant.
- Cuts that sound clean: no clicks, natural pauses, no lost first or last syllables.
- Every cut is one revision that can be previewed as a `timeline.tsx` diff before it is applied.
- Fully local on both operating systems; no account, no credits.

**Non-Goals:**
- Speaker identity, caption layout, subtitle files, translation (add-speakers-and-caption-tools).
- Re-recognising audio after a cut (cuts reuse the cached source transcript).

## Decisions

### D1. Word ids anchored to the source
Each word gets the id `<mediaId>@<sourceStartMs>`. The id names the media file and the source time of the word, so it
does not change when the timeline changes. Words from overlapping recognition windows that would share an id are
de-duplicated on id plus text. `get_transcript` returns the current `rev` with the words, so an agent can send several
removals against one read.
Alternatives: position in the response (changes after every cut; needs a "transcript changed" heuristic and re-reads);
random ids stored in the document (adds document churn for derived data).

### D2. Shared timeline-transcript module
Move the clip-to-timeline word mapping (trim, speed, reverse) from the desktop crate into a headless module of
`ove-transcribe`. Output rows: word id, text, timeline start and end in seconds, clip id, filler flag. A `segments`
mode groups words into sentences. Results page at 10,000 words.
Alternatives: keep a copy per surface (drift between surfaces, which the spec forbids).

### D3. Cut planning in source time
Selected word runs become source-time ranges per clip. Pause rule: for the gap before and after a run, keep
`min(gap / 2, keep / 2)` on each side, and cap the joined pause at `keep`; `keep` is 60 ms (tight), 150 ms (balanced,
default) or 320 ms (loose). Edges then snap to the quietest 10 ms window within ±40 ms, never crossing into a
neighbouring word. Ranges are converted to timeline time through speed and quantised to the timeline frame grid last.
The ranges go to the ripple-delete planner, which emits ordinary ops; the whole cut is one apply and one revision.
A 10 ms audio fade is set on both sides of each seam.
Alternatives: plan in timeline frames (rounding drift at speeds below 1×); cut at word boundaries with no pause rule
(robotic rhythm); no edge snapping (clicks and clipped consonants).

### D4. Caption items follow cuts
When a cut falls inside a caption item, the planner drops the cut words from its word timings and re-times the rest.
A caption item left with no words is removed. This happens in the same revision as the cut.
Alternative: leave captions stale and lint them (the person must fix every cut by hand).

### D5. Dead air from voice activity, relative to speech level
A voice-activity model produces a speech mask in 32 ms cells, cached in the bundle under the content identity key. The
reference level is the loudness-weighted level of speech cells for that file. A non-speech run counts as dead air when
it is at least `relativeDb` (default 12 dB) below the reference and at least `minPause` long (default 0.5 s, range
0.25–3 s). Padding (default 0.15 s, range 0–0.5 s) is kept on each side, except at file or clip edges.
Alternatives: absolute level threshold (today's `detect_silence`; cuts quiet speakers and keeps loud music beds as
"speech"); recogniser gaps only (misses breaths and noise between words).

### D6. Voice activity runtime
Preferred: the voice-activity support built into the recognition library, if the pinned binding exposes it, because it
adds no runtime. Otherwise run the model through the shared runtime from `add-model-runtime`. Task 1.1 decides by a
test on a fixture.
Alternatives: a second bundled inference runtime only for this model (installer size).

### D7. Fillers
Recognition models tend to leave out disfluencies. A verbatim option seeds the recogniser with disfluent example text;
the option is part of the transcript cache key. Filler candidates are (a) words in a per-language filler list and (b)
voiced gaps: speech cells longer than 0.2 s and at most 1.2 s that no word covers. Context-dependent words ("like",
"you know") are flagged but never selected by default.
Alternatives: cut every listed filler automatically (false cuts of content words).

### D8. Transcript search
Unicode-folded (case and accents) phrase match over word tokens, so hits have word-accurate start and end. Each hit
also lists every timeline use of that source range (clip id, timeline time). Only cached transcripts are searched;
the response says how many media files have no transcript yet.
Alternatives: substring match over segment text (no word times; false hits inside words).

### D9. Dry run and surfaces
Every cutting command takes `apply: false`, which returns the plan summary and the unified diff of `timeline.tsx`
without creating a revision. CLI and MCP contracts follow docs/spec where they exist (`transcribe_media`,
`search_transcript`, `detect_silence`); new tools (`get_transcript`, `remove_words`, `remove_silence`) use the same
naming and JSON style. Stale `rev` values are rebased by the normal merge; a word id that no longer appears on the
timeline is reported, not guessed.

### D10. GPU recognition
Enable the recognition library's Metal build on macOS and its Vulkan build on Windows, with a runtime probe and CPU
fallback. Add an "accurate" model option (large, quantised, about 550 MB) behind the download consent rule.

### D11. Word times aligned to the voice (added 2026-12-03, after R7)
The recogniser's word start times (DTW token times) can lag the voice by 0.2–0.5 s. Each 30 s recognition window's
words are therefore moved by one lag before the windows are merged (`ove_transcribe::align`): the window's audio
gives 10 ms levels; a cell is voice when it is 12 dB above the window's noise floor (10th percentile of the cells);
the words, timed as the transcript will time them (start, then the next start or the natural length), are moved by
every lag from −600 ms to +600 ms in 10 ms steps; the lag that puts the largest share of word time on voice is used
when it gains at least 0.15 over no lag (ties go to the smaller lag). Flat levels, all-voice levels or no words move
nothing. Words keep order, text and length. Because the transcript itself carries the aligned times, cuts, captions,
the timeline transcript and search all use the same times. Transcripts cached before this change keep their old
times until they are made again.

## Risks / Trade-offs

- [Concurrent GUI edits during a cut] → planner ops rebase like any other edit; property tests over random documents;
  detect with the merge-conflict counter in the apply report.
- [Vulkan build fails on some Windows drivers] → runtime probe falls back to CPU; detect with a startup log line and a
  CI job that runs the CPU path.
- [Voice activity misclassifies music with vocals as speech] → relative-level rule plus padding; detect with the music
  bed fixture in tests and precision/recall on a labelled interview.
- [Snapping moves a cut into a breath] → snap window limited to ±40 ms and never past a neighbouring word; detect with
  the seam-level test.
- [Large transcripts make responses heavy for agents] → paging at 10,000 words and a segments mode; detect with a
  response-size test.

## Migration Plan

Additive. Existing transcript caches stay valid; the cache key gains the content identity and the verbatim flag, and
old entries are re-used when the identity matches. No document schema change: cuts are ordinary item ops.

## Open Questions

- Waves proceed in the order of the master plan; this change starts after its dependencies land.
- Models and runtimes download on first use; downloads above 50 MB (the "accurate" model) need explicit consent.
- GPU vendor runtimes that need a licence ruling (DirectML) are off by default; CPU is the fallback.
- Which recognition model is the default on low-end Windows machines: decided by the realtime-factor measurements in
  task 1.2.

## Results

### R1. Voice-activity runtime (task 1.1, Windows 11 x64, Ryzen 9 5950X)

Fixture (made on this machine with the system speech synthesiser and FFmpeg; not committed): 20.9 s at 16 kHz mono,
speech, 2 s of digital silence, speech, 4 s of two sine tones mixed (a stand-in music bed), speech. Model: Silero
VAD 6.x in both forms, one thread, test profile (optimised dependencies).

| Path | Model file | Time for 20.9 s | Real-time factor | Speech runs found |
|---|---|---|---|---|
| Recognition library, built-in voice activity | `ggml-silero-v6.2.0.bin`, 885,098 bytes | 4.8–5.5 s | 0.23–0.26 | 7 |
| Shared runtime (ONNX Runtime 1.32.0, `ove-models`) | `silero_vad.onnx`, 2,204,103 bytes | 129–149 ms (+128–187 ms to load the library and model) | 0.006–0.007 | 6 |

- Agreement: each of the 6 runs of the runtime path has a run of the built-in path with both ends within one 32 ms
  cell. The built-in path also marks 96 ms (3 cells) inside the tone bed as speech; the runtime path does not.
  Counted over all cells, boundaries moved at most 2 cells because of that extra run.
- Decision (D6): the shared runtime. The built-in path needs no download, but at a real-time factor of about 0.25 it
  would spend about 15 minutes on a one-hour interview, against about 25 s with the runtime; it also marked part of
  the tone bed as speech. Costs of the decision: the runtime library (16.7 MB download on Windows, 22.5 MB on macOS)
  must be installed with consent before dead-air removal works, and the feature reports "runtime not installed"
  until then.
- Pinned model: `silero-vad` in the model catalog, `silero_vad.onnx` from the Silero repository at commit
  `446da2ad95fc90d67a3b12e12ea3f5410b9b3ec4`, SHA-256 `f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31`;
  it runs in the editor process (2.2 MB, under the 10 MB in-process limit).
- Weights licence: MIT. Evidence at that commit: `LICENSE` ("MIT License, Copyright (c) 2020-present Silero Team");
  README: "Published under permissive license (MIT)". One README badge has the alt text "CC BY-NC 4.0", but the
  badge image reads MIT and links to the MIT `LICENSE` (same finding as add-model-runtime R1). The ggml conversion
  used for the comparison declares `license: mit` on its model card.

### R2. Timeline transcript (tasks 1.3–1.5)

- The mapping moved from the desktop crate to `ove_transcribe::timeline`; captions, `get_transcript` and
  `ove transcript` use it. `ove-transcribe` now builds without the recognition library (feature `recognize`, on by
  default), so the command line and the tool registry read transcripts without linking whisper.cpp.
- Word ids `<mediaId>@<sourceMs>`; words repeated by overlapping recognition windows (same media, start in ms and
  text) are listed once. Property test: 500 random move/trim/length/speed edits of another clip leave every id of
  the first clip unchanged, and the edited clip's ids stay source ids.
- Cache keys: `<contentId>-<model>-<language>`, plus `-verbatim` for verbatim transcripts; existing keys are
  unchanged, so caches made before this change are used as they are.

### R3. Remove words (group 2, Windows)

- Pause rule as implemented: each side of a cut keeps `min(gap / 2, keep / 2)` of the pause next to the neighbouring
  word; the rest of the gap goes with the word. Measured joined pauses at 30 fps (gaps of 0.4 s): tight 60 ms,
  balanced 150 ms, loose 320 ms, each within one frame of rounding.
- Edges move to the middle of the quietest 10 ms cell within ±40 ms of the computed edge, never into a neighbouring
  word; the levels (10 ms RMS of 16 kHz mono) are cached per media under its content identity
  (`cache/levels/<contentId>.json`). Ranges are then quantised to the frame grid by the ripple-delete planner, so the
  final edges land within half a frame of the quiet point.
- Cuts remove each range from every track holding a cut clip, plus sync-locked tracks and link partners (the
  planner's ripple rule); the planner's time map is recorded with the revision. Caption items are rebuilt from the
  items before the cut, so a sync-locked captions track is not split.
- Property test: 10,000 cases (3–24 words, word lengths 0.12–0.8 s, gaps 0–0.9 s, speeds 0.5–2×, forward and
  reverse, all pause settings) in about 2 s.

### R4. Dead air and fillers (group 3, Windows)

- Rule as implemented: the speech level is the mean power of all speech cells (32 ms, probability ≥ 0.5); a
  non-speech run counts as dead air when it lasts at least the minimum pause and its mean power is at least
  `relativeDb` below the speech level; padding is kept on both sides except at the start and end of the file, and at
  a clip's own edges when cutting the timeline.
- Real-audio fixture (system speech synthesiser; speech, 2 s of digital silence, speech, 4 s of two tones at
  −20.8 LUFS, speech): speech level −19.4 dBFS. Removed: the silence (5.01–7.59 s after padding), the tail before the
  tones (0.47 s of quiet), a 0.6 s pause inside the first sentence and the quiet end; the tones were kept. With the
  tones at −43 dBFS (24 dB below the speech) they are cut, as the rule says.
- Speech mask cost: about 130 ms for 20.9 s of audio (see R1); masks and levels are cached per content identity, so
  a second detection or removal reads only the cache.
- Fillers: the system speech synthesiser read a sentence with 10 hesitations; the base model with the verbatim
  option transcribed all 10 ("hmm" came out as "um"), and only those 10 were selected. Without a labelled interview,
  precision and recall on real conversation are not measured (task 3.1 stays open).

### R5. Surfaces (group 5, Windows)

- Registry tools on the in-app, MCP and pinned surfaces: `get_transcript`, `search_transcript`, `transcribe_media`,
  `remove_words`, `remove_silence`, `find_fillers`, and `detect_silence` with `mode: "speech"`.
- `transcribe_media` links the recognition library only in builds with the `speech` feature (`ove-tools`,
  `ove-cli`); the desktop app enables it. Whether the installer's `ove` command line should include it (it adds
  whisper.cpp to that binary) is an open packaging decision; without it the tool answers `speech.unavailable`.
- Task 5.4 (the Transcript panel) was not started in this session.

- With the app open (task 5.1, Windows 11, 2026-12-03): the debug app held a project with a 7.8 s synthesised talk,
  transcribed by `ove transcript transcribe --model tiny` (16 words). With the app running and the project open in
  it: `ove transcript` printed the 16 words; `ove transcript search river` found one hit at 3.30–3.66 s;
  `ove edit remove-words --match "the sea" --dry-run` planned "remove 2 words (1 cut)" and added no revision; the
  same without `--dry-run` added one revision ("remove 2 words (1 cut)"); `--words m_nope@100` exited 1 with
  `transcript.wordMissing` naming the id and added nothing; `ove edit remove-silence --dry-run` planned 2 cuts
  (1.4 s). History afterwards: new project, add 1 file, remove 2 words.

### R6. Transcript panel (task 5.4)

- The panel runs the registry tools through two app commands: `transcript_query` (read tools, and cutting tools
  forced to `apply: false`) and `transcript_cut` (cutting tools, one revision with source `gui`, undone as one
  step). The panel reads the transcript again after every revision.
- Words are grouped into sentences as in `segments` mode; the word under the playhead is highlighted and kept in
  view. Click selects one word and seeks to it; Shift-click selects a run; Ctrl-click (Cmd on macOS) toggles single
  words; Delete or Backspace previews the cut (summary, ranges, the `timeline.tsx` diff, and red bands over the
  clips on the timeline); Cut applies it; Escape clears.
- Remove pauses previews `remove_silence`; Remove fillers lists `find_fillers` candidates with hesitations checked
  and context words unchecked, each with its time to play from; the checked ones go to the same preview.
- The bands are drawn over the timeline's clip area rather than on each clip's waveform.

### R7. Export and transcribe again (task 2.4, Windows 11, 2026-12-03): failed, then fixed by D11

Test `crates/ove-tools/tests/transcript_audio.rs` (`--features speech`, `--ignored`, `OVE_WHISPER_MODEL`): the
Windows speech synthesiser says "Today this video shows how captions are made" with 350 ms breaks between words, over
white room noise at −60 dBFS RMS (peak −55.2 dBFS per 5 ms); "shows" is removed with `remove_words` (balanced
pauses), the project is exported to WAV and transcribed again.
- Result with the base model: after "Today, this video, out, captions, are made." "shows" is gone, but the start of
  "how" went with it (heard as "out"). The seam peak is −41.3 dBFS: below −40 dBFS, but 14 dB above the room noise,
  because the seam lands in the onset of "how".
- Cause: the recogniser's word times lag this speech. From the audio levels: "video" 2.36–2.60 s, "shows"
  2.98–3.41 s, "how" 3.80–4.10 s; the base model gives 2.54–2.92, 3.48–3.86 and 4.02–4.25 (0.2–0.5 s late); the tiny
  model is later still. The cut planner keeps part of the pause by those times and snaps each edge to the quietest
  10 ms within ±40 ms, so with times 0.2–0.5 s late the end edge (3.925 s) lands inside "how".
- With the earlier fixture (espeak-ng, words run together) the cut removed "how captions are" and left "shows".
- 2.4 stayed open then. A fix needs word times that follow the audio.
- Fixed by D11 (2026-12-03, batch B8c). The same test passes on Windows 11 with both models: base: the window lag
  was −260 ms, "video" 2.28–2.655, "shows" 3.22–3.595, "how" 3.76–3.985; cut 2.765–3.705 s; after the export the
  recogniser hears "Today, this video, how captions are made."; seam peak −64.8 dBFS (room-noise peak −55.2 dBFS).
  tiny: cut 2.695–3.775 s; "Today, this video how captions are made."; seam peak −57.4 dBFS. Unit tests:
  `align::tests` (lagging and leading words move onto the voice; words on the voice, small offsets, flat or missing
  levels move nothing; lengths are kept).

### R8. Transcription for the shipped command line (task 5.6, Windows 11, 2026-12-03)

- `transcribe_media` (and `ove transcript transcribe`) in a build without the `speech` feature sends the control
  method `transcribe` (`{bundle, media, model, language, verbatim}`) to the running app; the app looks the media up in
  that project's registry, recognises it with its own recognition library and model store, and caches the transcript
  in the project; the command line then answers from the cache. With no app running the tool fails with
  `speech.unavailable`, the message starts "Open OpenVideoEditor to transcribe", and `details.hint` holds that text.
  A cached transcript is answered without the app.
- Tests: `without_speech_the_command_line_asks_the_running_app_to_transcribe` (`crates/ove-cli/tests/mcp_transcript.rs`):
  the not-running refusal over MCP, then a stand-in app on the control link that caches a transcript; the tool
  answers with it and the app received the bundle and media id. Through the real app: the app e2e flow "transcript
  agent" (below) transcribed 17 words through the debug app in 0.9–1.1 s (tiny model).
- Release size of `ove.exe` (Windows x64, `cargo build --release -p ove-cli`): with `media` 47,469,568 bytes
  (gzip -9: 19,242,135); with `speech` 50,189,312 bytes (gzip -9: 19,805,175). Difference: 2.7 MB, 0.56 MB
  compressed. That is under the 1 MB threshold, so by the task's own rule the decision to ship `ove` without speech
  should be revisited (an owner decision; the routing stays useful either way, since the app holds the model store).

### R9. An external agent over MCP (task 6.2, Windows 11, debug app, 2026-12-03)

App e2e flow "transcript agent": a talk made with the Windows speech synthesiser (two parts with 3 s of silence,
hesitations in the first part) is imported; an MCP client (`ove mcp`, built without speech) calls
`transcribe_media` (through the app), `get_transcript` (17 words), `find_fillers` ("Ah" selected; "Um" was heard as
"I'm"), `remove_words` with `apply: false` (no revision) and then applied, `remove_silence` with `apply: false` (no
revision) and then applied (4 cuts, 5.1 s). The app showed the edits at once (12.09 s to 5.87 s), and two Undo steps
in the app gave back the 12.09 s talk. `remove_silence` needed the ONNX Runtime library (`OVE_ONNXRUNTIME_LIB`,
from the developer Python environment); without it the tool refuses with `model.runtimeMissing`.
- Gap found: `find_fillers` and `get_transcript` read only normal transcripts, so a transcript made with `verbatim`
  (which keeps "um" and "uh") is not used for filler candidates. The flow transcribes without `verbatim`.

### R10. Cut planning performance (task 6.3a, Windows 11, Ryzen 9 5950X)

`two_hundred_removals_on_a_one_hour_interview_plan_in_under_a_second` (`crates/ove-transcribe/tests/cuts.rs`):
9,000 words over one hour with 10 ms levels for edge snapping, 200 separate words selected; selection, cut ranges and
the ripple-delete plan take 57 ms (test profile, optimised). Under the 1 s limit.

### macOS verification (Apple M4, macOS 26.6.2, 2026-12-13)

- Speech recognition on the M4 (`cargo test --release -p ove-transcribe --test speech -- --ignored`, whisper base): 9 s
  of speech in 179 ms on Metal (50.3x real time) and 374 ms on the CPU with `OVE_WHISPER_GPU=0` (24.0x), the same text.
  `long_audio_is_recognised_across_windows` fails on both backends here (2 of the 3 expected sentences found), so it is
  not the GPU: see the note in task 1.2.
- Cut planning (6.3b): 200 removals on a 1-hour interview (9,000 words) in 17.7 ms.
