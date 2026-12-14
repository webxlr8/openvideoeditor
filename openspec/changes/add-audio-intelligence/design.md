# Design: add-audio-intelligence

## Context

See proposal.md (Why). Item times are integer microseconds (`crates/ove-core/src/time.rs`), so placement finer than a
frame is already possible. `playbackSpeed` is a float from 0.01 to 100, so a retime of a few parts per million can be
stored. Probe (`crates/ove-media/src/probe.rs`) reads no timecode and no creation time. The mixer is shared by preview
and export. add-audio-mixing-and-monitoring adds the import analysis cache, which already holds an onset envelope per
media. Requirements: specs/audio-intelligence.

## Goals / Non-Goals

**Goals:**
- Sync accurate to 1 ms at the start and 2 ms at the end of a two-hour recording, with drift corrected.
- Beat results agents can use directly in `timeline.tsx` without unit conversion.
- Denoise that works on both operating systems, for video and audio items, and never ships noisy sound silently.

**Non-Goals:**
- Multicam grouping and angle switching.
- Separation of voice, music and effects into stems.
- Any cloud processing.

## Decisions

### D1. Timecode from container metadata, kept as a rational value
Probe reads the stream or format `timecode` tag (QuickTime timecode track) and, for WAV files, the Broadcast WAV
`time_reference` sample count and iXML `TIMECODE_RATE` and `TIMECODE_FLAG`, through a small chunk reader of our own.
The media entry gains `sourceTimecode {frames, rateNum, rateDen, dropFrame}`. The aligned position of two items is the
difference of their wall-clock start times, divided by the reference item's speed. Alternatives: parse timecode from
file names (unreliable); use file creation dates (device clocks are often wrong by minutes; kept at most as a weak
hint).

### D2. Envelope: band-limited onsets
Sync correlates onset envelopes, not raw samples: mono, band-passed 300 Hz to 4 kHz, spectral flux at a 2 ms hop. The
import analysis cache stores it. Alternatives: RMS envelope (less robust when two microphones colour the sound
differently); raw waveform correlation over the full length (cost grows with the square of the search range).

### D3. Coarse search by FFT, fine search by phase transform
The coarse step is an FFT cross-correlation over all offsets, normalised by running sums over the overlap so that
partial overlaps compare fairly. Cost is O(N log N), so no multi-level pyramid is needed. The fine step runs a
generalised cross-correlation with phase transform on band-passed raw audio within ±20 ms of the coarse peak, then
parabolic interpolation, for sub-millisecond offsets. A match needs at least 3 s of overlap. It is refused when the
ratio of the best to the second-best peak is below a threshold, which guards against repeated music. Alternatives:
brute-force normalised correlation per offset with a pyramid (more code, slower, coarse peaks can be lost between
pyramid levels); onset-time matching (fails on continuous speech).

### D4. Drift: robust line fit, correction on the recorder
For recordings longer than 150 s, offsets are measured in windows every 30 s near the coarse offset and fitted with a
Theil–Sen line, which ignores outlier windows. Slopes between 20 and 500 ppm are accepted; outside that range the
drift is reported but not applied. The residual RMS in ms is reported. The correction changes the playback speed of
the audio-only item (the recorder), never the camera picture, so the picture keeps its frame timing. Alternatives:
least-squares fit (one bad window skews it); retime the camera together with its audio (changes picture timing and
can cause visible frame repeats).

### D5. Placement rules
The most confident match is placed first; placed items become extra anchors for the rest. Matches below the
confidence threshold are skipped and reported. If any item would start before 0, all synced items move right by the
same amount. Moves that would overlap another item on the same track are refused with the item named. The whole plan
is one `apply` batch, so one revision. `--dry-run` returns offsets, confidence, method (timecode or audio), drift and
refusals without editing.

### D6. Beats: a small beat-tracking model through the shared runtime
We export the Beat This "small" checkpoint to ONNX ourselves, with the log-mel frontend in the graph, and run it
through the runtime from add-model-runtime. Audio is resampled to 22,050 Hz mono and processed in 30 s chunks with
overlap; border frames are discarded. A frame is a beat when its probability is at least 0.5 and a local maximum.
Downbeats come from the second output. Bars and the time signature come from downbeat spacing. Tempo is reported as a
curve (median inter-beat interval per 8 s window) and as one median value. Results are cached in
`cache/beats/<key>.json` and never written to the document. Alternatives: classic onset and tempo tracking without a
model (weak on downbeats and on music without strong percussion); a larger model (more accurate on some genres, but
several times the size and run time).

### D7. Beats in timeline time, and as snap targets
`ove audio beats` on an item returns beat times in source seconds and in timeline seconds, mapped through trim, speed
and reverse, so agents can paste them into `timeline.tsx`. The snap engine in `ove-edit` (add-edit-planners-and-links)
receives beat targets from this change; downbeats rank above beats. The timeline draws beat ticks on music clips when
"Snap to beats" is on. Alternative: return source seconds only (agents then convert by hand, which is wrong for
trimmed or retimed clips).

### D8. Denoise: native enhancement library, cached render, aligned blend
The `denoise` field (0–100, default 0, printed as `denoise={70}`) is added to video and audio items. A background task
renders the cleaned sound of the media once with the DeepFilterNet3 model through its native Rust library at 48 kHz
and writes `cache/audio/<key>_dfn3.flac`. The model's look-ahead delay is removed when writing, so clean and original
are aligned to the sample. The mixer opens the clean file as a second source and mixes original × (1 − a) + clean × a.
Until the render is ready the item plays the original sound and shows a progress chip. Alternatives: real-time
denoise in the mixer (risk of audio dropouts on slow machines and during scrub); bake into a new media file (loses the
blend amount and doubles library entries); a cloud provider (costs money, needs the network, stays in
add-ai-generation as an option).

### D9. Export rule for denoise
Export renders any missing clean copy first, with progress. If a render fails, export is refused and names the item,
unless the person passes "allow unprocessed sound" (`--allow-unprocessed`). Alternative: fall back to the original
sound silently (a deliverable would ship with noise the person removed in preview).

### D10. Surfaces
- CLI: `ove audio sync <project> --ref <item> --targets <items> --mode auto|timecode|audio --window <s>
  --min-confidence <0..1> --drift auto|off [--dry-run]`; `ove audio beats <project> <media|item> [--from --to]`;
  `ove audio denoise <project> <items> --amount <0..100>|--off`.
- MCP: `sync_items`, `detect_beats`, `denoise_audio`.
- UI: timeline context command "Synchronise selection" with a result summary; "Snap to beats" toggle; Inspector
  denoise slider with a progress chip.

## Risks / Trade-offs

- [Multichannel recorder files have one microphone per channel] → correlate the sum of channels by default, with an
  option to choose one channel. Detect: a polyphonic WAV fixture in the sync tests.
- [Repeated content gives several similar peaks] → consensus over windows and the best-to-second-best peak ratio
  check; refuse when ambiguous. Detect: a looped-music fixture must be refused, not misplaced.
- [Inspector rounds the speed and loses the drift correction] → the Inspector shows "drift +42 ppm" and keeps the
  exact value unless the person changes speed. Detect: a UI test opens a drift-corrected item and checks the stored
  speed is unchanged after closing the Inspector.
- [Our mel frontend differs from the training frontend] → parity gate on fixtures: logits within 1e-3, beat
  positions identical within one frame. Detect: the parity test in CI.
- [Denoise cache size] → FLAC storage and eviction of entries unused for 30 days; Settings → Storage shows the size.
  Detect: a size assertion on a one-hour fixture.
- [Inference crate versions conflict with other crates] → pin versions and run cargo-deny duplicate checks. Detect:
  cargo-deny in CI.

## Migration Plan

No document migration. `denoise` is an added sound field with default 0. `sourceTimecode` is added to media entries
when they are next probed; missing values mean "no timecode".

## Open Questions

- Waves proceed in master-plan order (default); confirm priority against the open R1 and R2 performance gates.
- Runtimes and models download on first use, with explicit consent above 50 MB. The beat model (about 7 MB) and the
  denoise model (a few MB) are below that limit but are listed in Settings → Storage.
- DirectML stays off by default with a CPU fallback, pending a licence ruling.
- SVT-AV1 stays excluded pending a licence ruling (not used by this change).
- Verified 2026-11-27: the Beat This README says "The code and the published model weights are released under the MIT
  license" (https://github.com/CPJKU/beat_this). Recorded with the pins in tools/notices/beat-this.md.
- Verified 2026-11-27: the DeepFilterNet README says "All code and model weights in this repository are
  dual-licensed under either: MIT License … Apache License, Version 2.0" (https://github.com/Rikorose/DeepFilterNet).
- Open: the exported beat model files have no immutable download location yet. The owner publishes them at a pinned
  URL (a versioned release or a commit-pinned model repository) and adds them to the model catalog; until then they
  are placed in `<models>/beat-this-small/` and checked against their pinned sizes and SHA-256.

## Results

To be filled during apply: sync accuracy at head and tail and drift error on fixtures, sync run time for a 2 h
reference against 10 targets, beat accuracy on fixtures, denoise noise reduction and real-time factor, on the macOS
and Windows reference machines.

### Source timecode (group 1, Windows 11 x64)

- `crates/ove-media/tests/timecode.rs` probes fixtures made by the fixture FFmpeg: a 23.976 video at 10:00:00:00
  (864,000 frames, start exactly 864,000 × 1001 / 24,000 s), a 29.97 drop-frame video at 10:00:00;00
  (1,078,920 frames), a 25 fps MP4 at 01:02:03:04, a phone-style MP4 without timecode (no `sourceTimecode`), and
  Broadcast WAV files written chunk by chunk (`bext` with iXML rate, `bext` only, iXML only, zero reference, none).
- A video at 10:00:00:00 (23.976) and a WAV whose `time_reference` is 4 s later are 192,000 samples apart at
  48 kHz, exactly; one more sample in the WAV gives 192,001.
- Deviation from the task text: FFmpeg refuses drop-frame at 23.976 ("drop frame is only allowed with multiples of
  30000/1001"), and drop-frame timecode is not defined for 24-frame rates. The drop-frame path is therefore checked
  at 29.97; the 23.976 fixture is non-drop. A 23.976 label written with `;` is accepted and keeps `dropFrame`, but
  drops no frame numbers.
- A 23.976 recorder 4 real seconds after 10:00:00:00 is labelled 10:00:03:23, not 10:00:04:00: 4 s at 24000/1001 is
  95.9 frames. Sync uses the exact start, not the label.

### Audio sync (group 2, Windows 11 x64, test profile: opt-level 1)

Fixtures are synthetic recordings (`ove_analyze::synth`): speech-like bursts of three partials (300 Hz – 3.5 kHz) in
phrases with pauses, pink noise per microphone, a one-pole low-pass at 4 kHz on the recorder, and a clock rate per
recording. The envelopes go through the same onset code as the import analysis cache (10 ms hops).

| Check | Target | Measured |
| --- | --- | --- |
| Coarse offset, recorder 12.345 s late, 10 dB SNR, low-passed | within 10 ms | 12.3439 s (1.09 ms), confidence 0.64, peak ratio 4.1 |
| Fine offset (GCC-PHAT, 2 s window) on the same fixture | ≤ 1 ms | 0.029 ms |
| Looped music (4 s loop) | refused | refused as ambiguous |
| Two-hour recorder, +50 ppm, 10 dB SNR | drift within 3 ppm | 50.000 ppm (237 of 237 windows, residual 0.167 ms) |
| Same, offset at head / tail of the overlap | ≤ 1 ms / ≤ 2 ms | 0.027 ms / 0.024 ms |
| 10-minute recorder at +2,000 ppm | reported, not applied | 1,985.4 ppm reported, not applied |
| 2 h reference against 10 targets of 10 min, cached envelopes | under 10 s | 4.14 s |
| CLI `ove audio sync --dry-run` on WAV files (7.25 s offset) | ≤ 1 ms | within 1 ms; no revision; apply is one revision |

Notes:
- The coarse search matches the 20 s most active part of each fifth of a long target, not the whole target: with
  2,000 ppm of drift a 60 s probe smeared by 120 ms (12 envelope hops) and no longer correlated. 20 s probes smear by
  at most 40 ms at that rate.
- The import cache keeps a 10 ms onset envelope, not the 2 ms one in D2, and sync reuses it as the task asks. The
  fine step makes up the precision: the 10 ms coarse step lands within ±1 hop and GCC-PHAT searches ±20 ms.
- The fine step and the drift windows read short stretches of raw audio (2 s at the head, 1 s per drift window),
  not the whole file. The 2 h timing uses synthesised audio for those reads, so file decoding time is not in the
  4.14 s; a WAV or AAC read of one second is a few milliseconds.
- The 2 h timing test asserts the 10 s budget with a 2.4× margin at opt-level 1. If it fails under load, it belongs
  in the serial timing lane (docs/flaky-tests.md).

### Beats (group 3, Windows 11 x64)

Export and parity (task 3.1), with `tools/model-spike/export_beat_this.py` in the dev venv (`OVE_PYTHON`, packages
pinned with hashes in `tools/model-spike/requirements.txt`: torch 2.15.0+cpu, torchaudio 2.11.1+cpu, beat_this
1.1.0, onnx 1.23.2, onnxruntime 1.32.0). The checkpoint was downloaded into its own folder, hashed before loading
and loaded with `weights_only=True`.

| Item | Value |
| --- | --- |
| `small0.ckpt` | 8,451,101 bytes, SHA-256 `6074be2c…7d47b` |
| `beat_this_frontend.onnx` (our log-mel frontend) | 4,467,329 bytes, SHA-256 `3372aaf1…1fb01` |
| `beat_this_small0.onnx` (network) | 10,555,597 bytes, SHA-256 `71793320…c727` |
| Frontend against the upstream log-mel frontend, 30 s | max difference 8.5e-6 |
| Parity, 120 BPM 4/4 click track (75 s) | max logit difference 1.44e-5; 229/229 beats and 29/29 downbeats within one frame |
| Parity, 100 BPM 3/4 clicks (70 s) | max logit difference 7.63e-6; beats and downbeats identical |
| Parity, 96 BPM 4/4 clicks (20 s) | max logit difference 9.89e-6; beats and downbeats identical |
| Gate (logits within 1e-3, beats within one frame) | PASS, worst 1.44e-5 |

Decision change from D6: the frontend is a separate graph, not inside the network graph. The network attends over a
whole 30 s chunk, so its logits depend on where chunks start. A first export with chunks cut on the samples differed
from the reference by up to 2.8 in logits. The app now cuts the spectrogram exactly as the network was trained and
evaluated (1,500-frame chunks from −6 frames, 1,488 apart, the last one moved to the end, borders dropped, earlier
chunks win), which needs the whole spectrogram first. The frontend graph runs on any stretch of the reflect-padded
piece and gives the same frames.

Detection (task 3.2) through ove-models ONNX Runtime 1.32 (`crates/ove-cli/tests/beats.rs`, model run when
`OVE_BEAT_MODEL_DIR` and `OVE_ONNXRUNTIME_LIB` are set):

| Check | Target | Measured |
| --- | --- | --- |
| 120 BPM click track, 40 s | beats every 500 ms ± 20 ms, 120 ± 0.5 BPM | all within one 20 ms frame of the grid, all intervals 500 ± 20 ms, 120.0 BPM, meter 4 |
| Waltz at 150 BPM (bass on 1, chords on 2 and 3), 40 s | a downbeat every third beat | meter 3, 34 downbeats |
| No model files | "model not installed" with size, no download | `modelNotInstalled`, 15.0 MB, nothing created |

A click track whose three beats sound alike is read as one downbeat per beat by the model; the 3/4 fixture is a
waltz with harmony, as music has it. Timeline mapping (task 3.3) is checked by a property test against the
renderer's own source-time mapping under trim, speed (0.25–4×) and reverse.

Snap to beats (task 3.4): the `ove-edit` snap engine takes downbeat targets, and a beat in reach gives way to a
downbeat in reach (unit test). The timeline's "Snap to beats" toggle fetches the music items' beats in timeline
seconds (`timeline_beats`: cached, else the local model, never a download), draws beat and downbeat marks and snaps
moves and trims with the same rule. UI tests: an edge dragged to 56.35 s lands on the downbeat at 56 s although the
beat at 56.5 s is closer; with the option off there are no marks and the edge does not land on either.

### Denoise bake (task 4.2, Windows 11 x64, test profile)

- Model: DeepFilterNet3 (MIT OR Apache-2.0, code and weights), the three ONNX graphs from the project's release
  archive at commit 84d57ec, pinned by size and SHA-256 and recorded in tools/notices/deepfilternet3.md. ove-models
  now extracts members of .tar.gz archives with the same checks as zip members.
- The signal processing around the graphs is ours (`crates/ove-analyze/src/denoise.rs`): 960/480 sine-window STFT,
  32 ERB band features and 96 complex low-bin features with 1 s running normalisation, the encoder fed two frames
  ahead, band gains on every bin, a 5-tap deep filter on the low bins over frames t − 2 … t + 2, overlap-add moved
  earlier by 480 samples. An identity model gives the input back within 1e-4 (unit test). Long files run in 10 s
  chunks that also see 2 s before them.
- The app's LGPL FFmpeg build decodes FLAC but has no FLAC encoder, so the cleaned copy is written by our own small
  FLAC writer (`crates/ove-analyze/src/flac.rs`: 24-bit, fixed predictors, Rice coding); FFmpeg reads it back.
- The bake is a background scheduler task (kind `denoise`, analysis priority, inference class), queued by the app's
  media check for online media used by an item with `denoise` above 0 and no cached copy; it writes
  `cache/audio/<contentId>_dfn3.flac` through a part file.

| Check (`crates/ove-tools/tests/denoise_bake.rs`, recorded speech in pink noise at 5 dB SNR, 17.4 s) | Target | Measured |
| --- | --- | --- |
| Noise-only parts | ≥ 20 dB quieter | 29.9 dB and 29.0 dB quieter |
| Speech level | within 1 dB | −0.57 dB and −0.86 dB |
| Alignment of clean and original (cross-correlation peak) | lag 0 ± 1 sample | lag 0 |
| Real-time factor (model and signal processing, Windows 11 x64) | under 0.2 | 0.032 (0.56 s for 17.4 s) |
| Real-time factor on the macOS reference machine | under 0.2 | not measured: needs the macOS machine |

No parity run against the upstream Python implementation: its package needs numpy < 2 and a native extension
built from source, which the shared dev venv cannot take. The objective checks above stand in for it.

Task 4.2 is split: 4.2a (Windows) is done with the numbers above; 4.2b (the real-time factor on the macOS reference
machine) stays open. Re-run on 2026-12-03 (Windows 11 x64, test profile, after the merge into dev): noise parts
29.9 dB and 29.0 dB quieter, speech −0.57 dB and −0.86 dB, lag 0, real-time factor 0.021 (0.37 s for 17.4 s).

### Denoise blend and export rule (tasks 4.3 and 4.4, Windows 11 x64, test profile)

- The mixer (`crates/ove-render/src/audio.rs`) opens the cleaned copy as a second source of the item, read at the same
  source time and speed, and mixes original × (1 − a) + cleaned × a. While the copy is missing the item plays its
  original sound unchanged, and the mixer records the item as unprocessed. The mono copy is decoded to stereo the same
  way as a mono original (−3 dB per channel), so a centred voice keeps its level.
- The Inspector's Audio tab has a Denoise slider (0–100, Off at 0, one revision per release) and a chip: "Cleaning
  sound N%: original sound until ready", "Waiting to clean the sound", "Cleaned sound ready", or "Could not clean the
  sound: …" with Try again. The chip asks the core again when background tasks change (`denoise_status`,
  `retry_denoise`); it does not poll. A bake that failed is not queued again until Try again.
- Export: `ove-render` refuses an export whose audible items in range have an amount and no cleaned copy, naming the
  item, unless the settings allow unprocessed sound (`allowUnprocessed`); the result then lists the items in
  `unprocessed`. The export worker makes the missing copies before it renders, with the job's `step` ("Cleaning the
  sound of talk.wav") shown in the Exports panel and in the progress lines; a copy that cannot be made fails the job
  with `export.denoise` and leaves no file. `ove export --allow-unprocessed` and MCP `export_video`
  `allowUnprocessed` allow it. The warning `denoise.notApplied` is gone, and `ove audio denoise` / `denoise_audio`
  receipts say `applied: true`.

| Check | Target | Measured |
| --- | --- | --- |
| Amount 50 against the average of amounts 0 and 100, a tone in pink noise with a stand-in cleaned copy (`crates/ove-tools/tests/denoise_bake.rs`) | equal | largest sample difference 0 |
| Cross-correlation peak of the cleaned against the original item sound in the mixer, stand-in copy | lag 0 ± 1 sample | lag 0 |
| The same with the copy the model baked (speech in pink noise) | lag 0 ± 1 sample; amount 50 = average | lag 0; largest difference 0; noise 24.6 dB lower at amount 100 |
| Missing copy (CLI export of a WAV, `crates/ove-cli/tests/denoise.rs`) | made first, export cleaned | copy made; noise-only part −30.8 dB without denoise, −69.5 dB with denoise 100 |
| Failed copy (unreadable sound) | export fails naming the item, no file | `export.denoise`, "item v (“talk.wav”)", no output and no partial file |
| Allowed (`--allow-unprocessed`) | export completes, item listed | done, `"unprocessed": ["v"]` |
| Export preparation step and cancel (`clean_for_export`) | step shown; cancel writes nothing | one step "Cleaning the sound of talk.wav"; cancel gives `export.cancelled` and no copy |
| MCP contract (`denoise_audio`, `export_video` `allowUnprocessed`) | schema and receipts | `applied: true`, `item.noSound` refusal, `allowUnprocessed` boolean in the schema |
| UI (`AudioIntel.test.tsx`) | slider, chip, undo | one revision per release, chip states, Try again, undo clears the amount |

### Integration checks in the built app (tasks 5.1 and 5.2, Windows 11 x64, 2026-12-03)

The app e2e flow "audio intelligence" (`apps/desktop/e2e-app/flows.mjs`) drives the debug build of the app through
WebDriver. Its recordings are made by the flow (`e2e-app/lib/audio.mjs`): one 8-minute talk heard by a camera that
started 3.25 s late and by a recorder whose clock runs 100 ppm fast. The beat and denoise steps use the models in
`OVE_MODELS_DIR`. Run: `pnpm e2e:app -- --only "audio intelligence"` with `OVE_MODELS_DIR` holding
`deepfilternet3` and `beat-this-small` and `OVE_ONNXRUNTIME_LIB` set; passed.

| Check (5.1) | Measured |
| --- | --- |
| Synchronise selection (camera sound as reference, recorder on its own track) | 24.0 s; summary "Synchronised 1 of 1 item · …: drift +100 ppm corrected" |
| Drift applied to the recorder | speed 1.000100005 (+100.0 ppm; true +100 ppm) |
| Offset error at the head and the tail (from the placed items against the known talk) | 0.00 ms and 0.00 ms |
| Echo in the mix, first and last 20 s (exported WAV of the synced timeline, cross-correlated with the talk) | peak at lag 0 samples at both ends; the strongest other peak 1–50 ms away is −6.3 dB / −6.1 dB, the same as the talk's own (its voiced bursts), so no echo |
| Playback across the start and the end | first run: the playback position stopped after 0–5 frames in this debug build, for every clip. Rerun after the player fix below (2026-12-03): 160 frames in 6 s from the start and 178 in 6 s from 8 s before the end (30 fps), audio output on |

On the camera's own Audio track, sync refuses the recorder ("the synced position overlaps … on the same track"),
as task 2.4 specifies; the flow moves the recorder to a track of its own first. Task 5.1 is split: 5.1a (Windows)
is done; 5.1b (macOS) is open.

Why the playhead stopped (found 2026-12-03, batch B8a). It was not WebDriver: the debug app driven with `ove app play`
stopped at frame 9 too. The timeline preview renders frames one after another, and the debug build's compositor
needs about 41 ms for a 30 fps frame. Each frame therefore arrived more than one frame interval late, the player
dropped every late frame, nothing was shown again, and the playhead (the last frame shown) stayed put while the
transport said "playing". The player now shows the newest frame that is due even when it is late, and sends the
source ahead to the clock when it falls more than 250 ms behind (`ove-playback` `player.rs`; tests
`late_frames_are_dropped_and_counted`, `a_source_slightly_slower_than_real_time_keeps_playing`). The flow now asserts
that the playhead moves more than 90 frames in 6 s at both ends.

"No audible echo" is checked on the mix as export writes it (the mixer playback uses), by cross-correlation in the
table above, not by listening to the playback.

| Check (5.2) | Measured |
| --- | --- |
| Beats on a 120 BPM 4/4 click track (accented first beat) | 20 downbeats every 2.000 s, at 0.520, 2.520, … s: the beats are 20 ms late and the downbeats are put one beat after the accented clicks |
| Three cuts dragged to 0.12 s past a downbeat with Snap to beats on | ends 8.533, 18.533, 28.533 s: the frame of each downbeat (30 fps), 13 ms from it |
| Denoise 70 in the Inspector on a voice in steady noise | chip "Cleaning sound …" then "Cleaned sound ready" 2.4 s after the slider |
| Export (WAV 24-bit) of that item | noise-only part −35.3 → −48.8 dB (13.6 dB quieter; 10.5 dB is the least at amount 70); speech part −24.0 dB against −20.5 dB for the mono voice alone (−3 dB of that is the mono-to-stereo pan) |

5.2a (Windows) is done; 5.2b (macOS) is open.

### Checks on Windows (task 5.3, Windows 11 x64, 2026-12-03, branch at 895453a)

`cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets --all-features -- -D warnings` clean;
`cargo test --workspace --all-features --no-fail-fast` with full property-test counts: 1409 passed, 0 failed, 36
ignored (model tests ran with `OVE_MODELS_DIR` and `OVE_ONNXRUNTIME_LIB` set); `cargo deny check`: advisories,
bans, licenses and sources ok; UI typecheck clean, lint clean, `vitest`: 54 files, 317 tests passed. The macOS
and Linux CI targets are not run here (5.3b).

### macOS verification (Apple M4, macOS 26.6.2, 2026-12-13)

- Speech clean-up (4.2b) through `ove model-worker` with ONNX Runtime 1.32.0 on the M4: noise reduction 29.9 / 29.0 dB,
  speech level change -0.57 / -0.86 dB, lag 0 samples, real-time factor 0.012 (0.22 s for 17.4 s); baked copy in the
  mixer: lag 0, amount 50 equal to the average, noise 24.6 dB lower. Test programs must be told where `ove` is
  (`OVE_MODEL_WORKER`); the app ships it beside itself.
