# Captions: building, subtitle files and translation

## Build captions from the transcript

`ove audio captions <project>` builds caption items from the timeline transcript (run `ove transcript transcribe`
first). Without `--apply` it only shows the captions it would add; with `--apply` they are added as one revision.

| Flag | Does |
|---|---|
| `--words <n>` | Most words per caption. |
| `--max-chars <n>` | Most characters per caption, spaces included (default 42). |
| `--lines <n>` | Most lines a caption may draw on with its style, at the project's canvas size. |
| `--gap <seconds>` | Close gaps between captions up to this long, 0–2 (default 0.5). |
| `--case <case>` | `asWritten` (default), `upper`, `lower` or `sentence`. |
| `--preset <id>` | Caption style. |
| `--language <code>` | Use the transcripts in this language. |
| `--name <track>` | Put the captions on a new caption track with this name. |
| `--replace` | Replace the captions the new ones overlap on the caption track (else a new track is made when they overlap). |
| `--apply` | Add the captions. |

Rules:

- A caption always ends at a sentence end and at a pause of 0.6 s or more, and lasts at most 3.5 s.
- A caption that breaks a limit splits at the clause boundary (`,` `;` `:` `—`) nearest its middle, else at the word
  nearest its middle, until every part passes.
- The line limit is measured with the caption style's real text layout, the same layout the export draws. So a
  caption that passes `--lines 2` never draws on more than 2 lines in the export, at 9:16 or 16:9.
- A word that breaks a limit on its own (for example a word longer than `--max-chars`) gets its own caption, and the
  result lists a warning that names the word.
- Gaps up to `--gap` are closed: the earlier caption runs until the next one starts. Where two captions overlap, the
  shorter one gives up the overlap.

```sh
ove audio captions "Interview" --lines 2 --gap 0.3 --case sentence --preset word-pop --apply
```

The MCP and in-app tool is `caption_from_transcript` with the arguments `wordsPerCaption`, `maxChars`, `maxLines`,
`maxGap`, `case`, `preset`, `language`, `trackName`, `clips`, `replace` and `apply`. The Captions panel has the same
limits next to Generate captions.

## Subtitle files

| Command | Does |
|---|---|
| `ove captions import <project> <file> [--name <track>] [--offset <s>] [--preset <id>]` | Import an SRT or WebVTT file as caption items on a new caption track, keeping the file's timing, as one revision. |
| `ove captions export <project> <out> [--format srt\|vtt] [--track <track>] [--words]` | Write a caption track as SRT or WebVTT (format from the extension). `--words` adds WebVTT word timestamps. |

Import reads cue numbers or WebVTT cue ids, times as `HH:MM:SS,mmm` or `MM:SS.mmm` (hours may pass 99), and skips
WebVTT `NOTE`, `STYLE` and `REGION` blocks and cue settings. Markup tags (`<i>`, `<b>`, `<font>`, `<v Name>`,
`{\an8}`) are removed and HTML entities decoded. The file may be UTF-8 with or without a byte-order mark, UTF-16 with a
byte-order mark, or Windows-1252. A cue whose time line cannot be read fails the import with code `subtitles.badTime`
and its line number (`details.line`), and nothing is imported.

Export refuses with `captions.none` ("there are no captions to export") when the project has no caption track with
captions. An exported SRT file imports again with the same texts and times to the millisecond.

The tools are `import_subtitles` and `export_subtitles`. The Captions panel has Import SRT/VTT and Export SRT and
Export VTT buttons.

## Translation

A caption track is translated by an agent, never by a bundled model. The result is a new caption track with the same
caption times and its `language` set, as one revision. Word highlights still move through the translated words: the
word times are spread over each caption by the share of characters.

- An agent (MCP or the in-app assistant) calls `translate_captions` with `language` (and `track`). The first call
  returns each caption's id and text and changes nothing. The agent then calls again with `translations`, an object
  of caption id to translated text for every id.
- An answer with missing or unknown ids is refused with `captions.translationIds`, which names them, and nothing
  changes. When the editor asks the assistant itself, it asks once more before it refuses.
- From the command line there is no agent to ask: `ove captions translate <project> <language>` refuses with
  `agent.none` and explains how to connect an agent. `--from <file.json>` applies translations from a file instead.

```sh
ove captions translate "Interview" es --from es.json
```
