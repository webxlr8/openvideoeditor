# `ove project`

```sh
ove project list [--search <text>]
ove project create <name> [--aspect 16:9|9:16|1:1|4:5|4:3|3:4] [--open]
ove project show <project>
ove project rename <project> <name>
ove project duplicate <project> [--name <name>]
ove project remove <project> --yes
ove project open <project>
ove project reveal <project>
ove project package <project> <dest> [--trim-to-used] [--handles <s>] [--include-proxies] [--zip] [--strict] [--detach]
```

`<project>` is a name (exact, then case-insensitive), an id or a bundle path. New projects start with the tracks
Text, Captions, Overlay, Main and Audio. `remove` moves the bundle to the Trash and is refused while the project is
open anywhere. `open` needs the running app. Renames are revisions; the bundle folder keeps its name.

## Packages

`package` copies the project, with its history, and every media file it uses into `<dest>`, a folder that opens on
another computer with no offline media. The source project does not change.

- Each file is copied once into `<dest>/media/`, even when the project uses it through several paths or names (same
  content: a sampled content id, confirmed on every byte). Names are made unique.
- In the copy, one revision points every media entry at its packaged file. The project keeps the same id and its
  history.
- Free space is checked first, against the bundle and media bytes plus 10 %. When it is short, the package is refused
  with the space needed and the space free (`package.space`), and nothing is copied.
- The package is staged in `<dest>.partial` and appears at `<dest>` only when it is complete. A cancelled or failed
  package leaves nothing at `<dest>`. A destination that exists is refused (`package.destinationExists`) and left as
  it was.
- Offline media stays referenced and is listed under `missing` in the report. `--strict` refuses the package
  instead, naming each offline file (`package.missingMedia`).
- `--trim-to-used` copies only the used ranges of each video and audio file, plus `--handles` seconds (default 2) on
  each side, through the export pipeline: ProRes 422 HQ with 24-bit PCM sound in a MOV, or 24-bit WAV for sound only.
  Ranges far apart become separate files. The items' in-points move so each shows the same frames. Images are copied
  whole.
- `--include-proxies` copies the project's proxies too. `--zip` writes `<dest>.zip` (media stored, text compressed)
  instead of a folder.
- Fonts are not copied. The report lists the fonts the project's text uses.

The package runs as a job in the export queue (the Exports panel and `ove export list` show it). By default the
command waits and prints the report. `--detach` returns the job id at once; `ove export status <id> --wait` waits for
it, and `ove export cancel <id>` cancels it. MCP: `package_project` (`wait` to return the report). Builds without
media support refuse with `export.unavailable`.

The report, also written as `<dest>/package-report.json`: `{"package", "source", "rev", "filesCollected", "collected":
[{"mediaId", "from", "to", "bytes"}], "deduplicated": [{"mediaId", "from", "to"}], "missing": [{"mediaId", "name",
"path"}], "trimmed": [{"mediaId", "from", "to", "start", "duration", "bytes"}], "bytesCopied", "bytesEstimated",
"fontsNotIncluded", "proxiesIncluded", "seconds", "mbPerSecond"}`.
Errors: `package.destinationExists`, `package.space`, `package.missingMedia`, `package.cancelled`, `package.trim`,
`package.source`, `package.io`, `export.unavailable`.

Examples (exit codes as documented):

```sh
ove project create Promo --aspect 9:16 # exit 0
ove project list --json # exit 0
ove project show Promo # exit 0
ove project rename Promo PromoV2 # exit 0
ove project duplicate PromoV2 --name Draft # exit 0
ove project remove Draft # exit 1
ove project create Bad --aspect 2:1 # exit 1
ove project package PromoV2 lib # exit 1
```
