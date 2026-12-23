# `ove` timeline commands

Working name `ove`. These commands work headless on project bundles in the library (`--library <dir>`, else
`OVE_LIBRARY`, else the platform default). `<project>` is a project name, id or bundle path.

Output: results on stdout, errors on stderr. With `--json`, stdout is exactly one JSON object and errors are
`{"error": {"code", "message", "details"}}` on stderr.

Exit codes: `0` ok, `1` refused (nothing changed), `2` usage error.

While another process has the project open for writing, `source apply` and `undo` are refused (exit 1) with
`project is open in <process> (pid N) on <host>`. While the app has the project open, these commands send the edit
to the app instead (`ove docs app`).

## Commands

| Command | Does |
|---|---|
| `ove source print <project> [--from <line>] [--lines <n>] [--timeline <id>]` | Print the projection of the current revision (`timeline.tsx` content, or `timelines/<id>.tsx` with `--timeline`). |
| `ove source check <project> [file] [--prefer file\|editor] [--timeline <id>]` | Parse, validate and plan an apply without changing anything. `file` defaults to the bundle's `timeline.tsx` (`timelines/<id>.tsx` with `--timeline`); `-` reads stdin. |
| `ove source apply <project> [file] [--prefer file\|editor] [--timeline <id>]` | Merge the file onto the current document as one revision (none if nothing changed). A file changes only the timeline its root `<timeline id>` names (the main timeline without one); `--timeline` must agree with it (`timeline.mismatch`). |
| `ove verify <project>` | Lints: overlaps, gaps on the main track, clips past their source, missing/offline media, pending items, and (warning `text.outsideTitleSafe`) text or captions outside the title-safe area (5 % in from each edge) at a sampled time, naming the item and the time. Exit 1 when any finding is an error. |
| `ove history <project>` | Revisions, oldest first: rev, source, summary, and who made it (actor kind and client name) when recorded. |
| `ove undo <project> [rev]` | Revert the latest revision, whoever made it, or return to revision `rev`, as a new revision (source `undo`). |
| `ove undo <project> --any --session <id> [--turn <id>] [--kind mcp]` | Revert only that agent session's (or turn's) changes as one revision, keeping everyone else's. Refused with `undo.conflict` when a later change touched the same fields. |

## JSON shapes

`source apply --json` (receipt fields `changedItems`, `moreChanged`, `shifted` and `trackOrderChanged` are described
in `ove docs tools`):

```json
{"baseRev": 1762000000000, "added": 1, "updated": 2, "removed": 1,
 "removedItems": [{"id": "i_3", "name": "Old take"}],
 "conflicts": [{"id": "i_1", "field": "endTime", "fileValue": 3, "editorValue": 3.5, "kept": "file", "message": "…"}],
 "warnings": [{"severity": "warning", "line": 31, "column": 22, "code": "object.key.unknown", "message": "…"}],
 "rev": 1762000000123, "changed": true}
```

`source check --json`: the same without `rev`/`changed`, plus `"ok": true`. A refused check or apply exits 1 with
`details.diagnostics` listing every problem with `severity`, `line`, `column`, `code` and `message`.

`verify --json`: `{"rev", "count", "findings": [{"lint", "severity", "itemIds", "message"}]}`.

`history --json`: `{"rev", "revisions": [{"rev", "parent", "time", "source", "summary", "opCount", "actor"?}]}`, where `actor` is
`{"kind", "session"?, "turn"?, "client"?}` (kind: user, assistant, cli, mcp, template or generation). Revisions saved
before actors were recorded have no `actor`.

`undo --json`: `{"rev", "changed", "target"}`.

## Refusal codes

| Code | Meaning |
|---|---|
| `check.failed` | The projection has errors (see `details.diagnostics`) or the result would be invalid. |
| `rev.missing` / `rev.malformed` | The header has no usable `rev:` line. Print the timeline again. |
| `rev.newer` | The header names a revision newer than the project's. |
| `rev.pruned` | The base revision is no longer retained. Print the timeline again. |
| `project.locked` | Another process has the project open for writing. |
| `verify.failed` | Verify found at least one error. |

## Examples

These run in the integration tests (`crates/ove-cli/tests/docs.rs`) against a library holding a project `Demo`
with one pending placeholder, and a file `edited.tsx` that renames one clip.

```sh
ove source print Demo --from 1 --lines 5            # exit 0
ove source print Demo --json                        # exit 0
ove source check Demo                               # exit 0
ove source check Demo edited.tsx --json             # exit 0
ove source apply Demo edited.tsx                    # exit 0
ove source apply Demo edited.tsx --json             # exit 0
ove verify Demo                                     # exit 1
ove history Demo --json                             # exit 0
ove undo Demo                                       # exit 0
ove source apply Demo broken.tsx                    # exit 1
ove source apply Demo edited.tsx --prefer editor    # exit 0
ove frobnicate                                      # exit 2
```

## Volume keyframes

`volume` is a keyframe property, like `opacity` or `scale`. Values are percent, the same unit as the static
`volume` attribute (100 is unchanged, 0 is silent, 200 is the limit), at times in seconds from the item's start.
What you hear is the static `volume` × the keyframe value × any fades. Between keyframes the level changes evenly in
decibels, so a fade from 100 to 0 sounds even all the way down; values at or below 0.1 % are silent. A value outside
0–200 is refused with `value.range`, naming the item and the keyframe.

```tsx
<audio id="i_music" start={0} end={30} src="score"
  keyframeTracks={[{property: "volume", keyframes: [{time: 0, value: 100}, {time: 4, value: 25}, {time: 9, value: 100}]}]} />
```

These run in the same tests: `fade.tsx` fades the placeholder clip `a` from 100 % to 0 % over its first second, and
`loud.tsx` uses 250 %.

```sh
ove source apply Demo fade.tsx                      # exit 0
ove source apply Demo loud.tsx                      # exit 1
```

## Effect keyframes

Any numeric effect parameter can be animated with a keyframe track whose property is
`effects.<effect id>.<parameter>`: the effect entry's `id` in the item's `effects`, then the parameter name from
`ove docs` / docs/spec/presets.md. The values follow the same easing as transform keyframes; a parameter without a track
keeps its static value. A track on an effect id the item does not have, or on a parameter the effect does not have,
is refused (`keyframe.effect.exists` / `keyframe.effect.param`), naming the effect and the parameter.

```tsx
<clip id="i_clip" start={0} end={4} src="clip" effects={[{id: "b", type: "zoom-blur", intensity: 0}]}
  keyframeTracks={[{property: "effects.b.intensity", keyframes: [{time: 0, value: 0}, {time: 1, value: 20}]}]} />
```

## Text fills, tilt and per-word styles

- `textFill` on a title: `color` (default), `footage` (the picture below shows through the letters; the rest of the
  box is `footageMatteColor`, black by default) or `inverted` (the inverse of the picture below).
- `transform.rotationX` / `rotationY` tilt a title in perspective, -80 to 80 degrees (positive takes the top or the
  right edge away). `ove geometry` reports the tilted corners.
- `textSpans` on titles and captions style words by index (0-based; captions count the words of the caption text):
  `{from, to, color, fontWeight, fontStyle, backgroundColor, scale}`. Text and caption animations still apply. When an
  edit changes the words, spans past the last word are dropped and `source check` / `apply` warn
  `textSpans.dropped`, naming the item.

```tsx
<text id="i_t" start={0} end={4} textContent="Big sale today" textFill="footage" footageMatteColor="#101820"
  transform={{rotationY: 25}} textSpans={[{from: 1, to: 1, color: "#ffdd00", scale: 1.4}]} />
```

## Lottie items

`<lottie>` plays a Lottie animation (a `.json` or `.lottie` file added as media) drawn from its vectors at the output
size: `speed` (default 1), `loop` (default false), `holdLast` (default true: the last frame stays when the animation
ends before the item) and `colorSlots` (colour overrides by the animation's slot id). `ove source check` warns about
features the renderer does not support (such as expressions); the rest of the animation still plays.

```tsx
<lottie id="i_l" start={2} end={5} src="badge" loop={true} colorSlots={{accent: "#ff3366"}} />
```
