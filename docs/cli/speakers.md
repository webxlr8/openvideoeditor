# `ove speakers`: who speaks when

Speaker detection runs on this computer. No audio leaves it. For each media file with sound, the editor finds the
stretches of speech (voice activity), computes a voice fingerprint for every 1.5 s of speech, and groups the
fingerprints into the file's speakers. Then it matches each file's speakers to the project's speakers, so the same
person gets the same speaker in every file. The matching takes the files in a fixed order (most speech first), so the
result does not depend on the order the files were analysed in.

| Command | Does |
|---|---|
| `ove speakers identify <project> [media…] [--threshold <0.2–0.9>] [--match <0.2–0.9>] [--redo]` | Find the speakers of the files (default: every file with sound) and add new ones to the project's speaker list. Files that already have speakers keep them, with any corrections, unless `--redo`. |
| `ove speakers list <project>` | The speakers (id, name, colour) with the seconds each speaks in each file, and the files not identified yet. |
| `ove speakers rename <project> <id> <name>` | Rename a speaker. |
| `ove speakers color <project> <id> <#rrggbb>` | Change a speaker's colour (its waveform tint). |
| `ove speakers merge <project> <from> <into> [--media <file>]` | Give `from`'s words to `into`: in one file with `--media` (other files do not change), else everywhere, and then `from` leaves the list. |
| `ove speakers split <project> <id> --media <file> [--name <name>]` | Split a speaker in one file in two by sound; the second part becomes a new speaker. |

Each command that changes the project is one revision and one undo step. An unknown speaker id is refused with
`speaker.unknown`, which names the id; nothing changes. MCP and the in-app assistant have the same commands as tools:
`identify_speakers`, `list_speakers`, `update_speaker`, `merge_speakers` and `split_speaker`.

`--threshold` sets how alike two stretches of one file must sound to be one speaker (default 0.45; higher finds more
speakers). `--match` sets how alike speakers of two files must sound to be one person (default 0.5). A new threshold
reuses the cached fingerprints, so it needs no model work.

## The model

Detection uses the speaker model `campplus-voxceleb` (29.6 MB, weights licence Apache-2.0; see `ove models list` and
`tools/notices/campplus.md`) and the inference runtime. The download always needs the person's consent: Settings >
Storage in the app, the download button in the Speakers section of the Audio panel, or
`ove models install campplus-voxceleb --yes` typed at a terminal. When the model is not installed, `identify`
returns `status: modelNotInstalled` with the size, the host, the licence and the install command. Nothing is
downloaded and nothing changes. With the model installed, detection works with no network connection.

## Where the data lives

- The speaker list (`id`, `name`, `color`) is project data. A rename or recolour is a revision, so it can be undone,
  and it merges like any other change.
- Each media item's `speakerMap` names the project speaker of each of the file's own speaker groups (`c0`, `c1`, …,
  and `c0a`/`c0b` after a split). Merges and splits change it.
- Fingerprints and groups are cache data in the bundle (`cache/speakers/<content id>.json`), keyed by the file's
  content identity.

## In timeline.tsx

The header lists the speakers:

```text
 * speakers: S1 "Host" #e5484d, S2 "Guest" #3e63dd
```

The header is informational, except `rev` and this line. Change a name (in double quotes) or a colour there and apply
the file: the speakers are renamed or recoloured in one revision. A speaker missing from the line is not removed, and
an id the project does not have is ignored with a warning. A name that equals the printed one keeps the current name,
so a rename made meanwhile in the app stays.

## In the transcript

`ove transcript <project>` and `get_transcript` give each word its `speaker`, and list `speakerRuns`: runs of
consecutive words of one speaker with the speaker's id and name, the start and end in timeline seconds, the first and
last word id and the word count.

```text
rev 1796209344544 · 4 words
[S1 Host] 1.00	2.00	2 words
[S2 Guest] 6.00	6.50	1 words
```
