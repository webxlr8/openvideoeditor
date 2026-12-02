# Timeline projection format (format 1)

`timeline.tsx` in a bundle is a literal TSX view of the project document, printed after every revision. People and
agents edit it and apply it back (`ove source apply`); the app merges the edits onto the live document. The file is
parsed, never executed. Behaviour contract: docs/spec/document-model.md (Projection rules, Apply / merge, Verify);
requirements: openspec/changes/add-timeline-projection/specs. Golden examples: `crates/ove-projection/tests/corpus/`.

## 1. File layout

```
/*
 * ove timeline projection, format 1
 * <two lines of guidance>
 *
 * aspect: 16:9
 * duration: 14s
 * tracks: 5 · items: 9
 *
 * media:
 *   name       id       type   duration  resolution  status
 *   interview  m_vid    video  12.5s     3840x2160   awaiting-probe
 * cast: Ana (host), Ben
 * diagnostics: (none)            | or one indented line per warning: "warning L:C code: message"
 * pending: 1
 * rev: 1762000005000
 */
export default (
  <timeline aspect="16:9">
    <track id="t_main" name="Main" kind="video">
      <clip id="i_vid" name="Interview" start={0} end={8} in={1.5} src="interview" volume={80} />
    </track>
  </timeline>
);
```

- LF line endings, UTF-8, two-space indentation, a trailing newline. Same document → byte-identical file on every OS.
- **One file per timeline.** `timeline.tsx` is the main timeline (`tl_main`); every other timeline prints to
  `timelines/<id>.tsx` with root `<timeline id="<id>" name="…" aspect="…" fps={…} kind="multicam">` (`kind` only
  when not `edit`). A project with more than one timeline gets two more header lines before `aspect`:
  `timeline: <id> "<name>" · file: <path>` and `timelines: <id> "<name>" (<kind>), …`. The header `rev` is the
  project's revision in every file. Only the main file holds `<marker>` elements.
- Exactly one statement: `export default ( <timeline> … </timeline> );`. Anything else is `structure.root`.

## 2. Header

A leading block comment. It is informational: edits to it are ignored on apply, **except `rev`**, which names the
revision the file was printed from (the merge base). Lines, in order: format marker, guidance, `aspect`,
`duration` (latest item end), `tracks · items` counts, the media table, `cast`, `diagnostics`, `pending` count, `rev`.

- **Media table:** one row per media item, sorted by id. `name` is the file stem of `data.fileName`, de-duplicated in
  id order with `-2`, `-3`, … (and never equal to another media id); `status` is the registry probe status, or
  `offline` when the file is missing.
- **Diagnostics:** warnings from the last `source apply` (e.g. unknown keys), until the next apply.

## 3. Elements and attributes

| Element | Contains | Attributes |
|---|---|---|
| `<timeline>` | `<marker>` (main file only) and `<track>` elements | `id` (the timeline the file edits; absent means `tl_main`), `name`, `aspect` (16:9, 4:3, 3:4, 9:16, 1:1, 4:5), `fps` (frame rate, 1–240, default 30), `kind` (`edit` or `multicam`); others warn `attr.unknown` and are ignored |
| `<track>` | items only | `id` (omit for a new track), `name`, `kind` (= document `type`: video, audio, caption, adjustment, layout), `locked`, `visible`, `muted`, `syncLock` (default `true`), `role` and `label` (multicam members), unknown fields |
| `<marker>` | nothing (self-closing) | `id` (omit for a new marker), `at` (seconds), `dur` (seconds, default 0: a point marker), `name`, `color` (a named colour or `#rrggbb`), `status` (`open`, `review`, `resolved`; default `open`), `assignee`, `note` (at most 4,000 characters), unknown fields |
| `<clip>` (video), `<image>`, `<audio>`, `<text>`, `<caption>`, `<code>`, `<adjustment>`, `<shader>`, `<lottie>`, `<nest>`, `<multicam>` | nothing (self-closing) | see below; `<nest timeline="tl_intro" in={2} …/>` shows another timeline, `<multicam timeline="tl_cams" angle="cam_b" audio={["lav1"]} …/>` one angle of a multicam group |

Track order is element order (first = top layer); the document's `order` is never written. An item's track is the
`<track>` it is inside; its type is its tag. Within a track, items print by start time, then id.

Item attribute renames: `start`↔`startTime`, `end`↔`endTime`, `in`↔`trimStart`, `out`↔`trimEnd`,
`src`↔`mediaItemId` (printed as the media name). Writing a document name (`startTime`, `trackId`, `type`, …) is
`attr.reserved`.

**Frame rate, sync lock and links.** `fps` on `<timeline>` sets the timeline's frame grid; edit commands snap to it.
A file may place items off the grid: apply accepts them and verify reports `time.offFrame`. Removing `fps` returns
to 30, and `fps={30}` is the same as no `fps`. `syncLock={false}` on a track keeps its items in place when a ripple
edit on another track shifts later items. `link` on an item names a link group: items with the same `link` value
move, trim, slip and delete together in the editor and in edit commands. Example:

```tsx
<timeline aspect="16:9" fps={25}>
  <track id="t_v1" name="V1" kind="video">
    <clip id="i_v" start={0} end={4} src="camera" link="L1" muted={true} />
  </track>
  <track id="t_a1" name="A1" kind="audio">
    <audio id="i_a" start={0} end={4} src="camera" link="L1" />
  </track>
  <track id="t_music" name="Music" kind="audio" syncLock={false}>
    <audio id="i_m" start={0} end={8} in={2.04} src="camera" />
  </track>
</timeline>
```

**Text fills, tilt and per-word styles.** `textFill` on `<text>` is `color` (the default, not printed), `footage`
(the composite below shows through the letters and the rest of the box is `footageMatteColor`, black by default) or
`inverted` (the inverse of the composite below). `transform` takes `rotationX` and `rotationY`, a perspective tilt of
-80 to 80 degrees (text items; positive takes the top or the right edge away); a value outside the range is
`value.range`. `textSpans` on `<text>` and `<caption>` lists per-word styles by word index (0-based; line breaks are
not words; on captions the words of the caption text, across its segments): `from`, `to` (inclusive), and any of
`color`, `fontWeight`, `fontStyle`, `backgroundColor`, `scale`. When an apply changes an item's text or spans,
spans that no longer fit its words are dropped and reported as the warning `textSpans.dropped`.

```tsx
<text id="i_t" start={0} end={4} textContent="Big sale today" textFill="footage"
  transform={{rotationY: 25}} textSpans={[{from: 1, to: 1, color: "#ffdd00", scale: 1.4}]} />
```

**Lottie.** `<lottie>` places a Lottie animation (`src`: its media, a JSON or `.lottie` file) with `speed` (default 1),
`loop` (default `false`), `holdLast` (default `true`: the last frame stays when the animation ends before the item)
and `colorSlots` (colour overrides by the animation's slot id), plus the usual look fields.

```tsx
<lottie id="i_l" start={2} end={5} src="badge" loop={true} colorSlots={{accent: "#ff3366"}} />
```

**Markers.** Markers print inside `<timeline>`, before the tracks, ordered by `at`, then id, with attributes in the
order `id`, `at`, `dur`, `name`, `color`, `status`, `assignee`, `note`, then unknown fields sorted by key. `dur={0}`
and `status="open"` are omitted. A note longer than 200 characters prints as a braced string, so the element wraps
and the note sits on its own line. Markers merge one marker at a time and one field at a time (rule 4 below), so
edits to different markers, or to different fields of one marker, never conflict.

```tsx
<timeline aspect="16:9">
  <marker id="m1" at={12.4} dur={3} name="Tighten" color="#e5484d" status="review" assignee="agent" />
  <track id="t_v1" name="V1" kind="video">…</track>
</timeline>
```

**Attribute order** (printer): `id`, `name`, `start`, `end`, `in`, `out`, `src`, `pending`, `pendingDescription`, `link`, then
content fields of the type, look fields (transform, crop, opacity, …, effects), grade, sound fields — the order of the
field registry (`docs/spec/project-schema-v1.md`, per type) — then unknown fields sorted by key.

**Default omission:** fields equal to their default are not printed (e.g. `opacity={1}`, `volume={100}`,
`blendMode="normal"`); inside known objects, keys at their default are dropped and an object left empty is omitted.
Absent on apply means "default".

**Unknown fields** print as attributes when the name is a valid JSX attribute name (`[A-Za-z_$][A-Za-z0-9_$-]*`)
and not reserved (`id start end in out src trackId type startTime endTime trimStart trimEnd mediaItemId extraFields`
for items; `id name kind order type extraFields` for tracks). Others are grouped in one attribute:
`extraFields={{"z weird key": 1}}`. Unknown attributes round-trip unchanged without warnings.

## 4. Values

Attribute values are literals only: strings, numbers, booleans, `null`, arrays and objects of literals. A leading
`-`/`+` on a number is allowed. Expressions, identifiers, calls, spreads, computed keys, shorthand properties and
template literals with substitutions are `literal.only` errors. Comments are dropped. Boolean shorthand (`muted`)
means `true`.

- **Strings:** printed quoted (`name="Intro"`) unless they contain `"`, `\` or a control character; then as a braced
  JSON string (`textContent={"C:\\new\nline"}`). Quoted attribute text is taken literally: no escapes, no
  character references (`textContent="C:\new"` stores backslash + `n`).
- **Numbers:** plain decimals, never exponent notation. Times are seconds at microsecond precision printed with the
  fewest digits (`2`, `2.5`, `0.000001`). Integral values print as integers.
- **Objects:** `{{key: value, …}}` with bare keys when they are identifiers, otherwise JSON-quoted keys; inside
  objects and arrays strings are JSON strings.
- **Layout:** an element prints on one line when it fits in 120 columns, otherwise one attribute per line with the
  closing `/>` (or `>`) on its own line. A single long value is never split.

## 5. `src`

Resolution order: media name from the base revision's header table, then the current one; media id; file path —
absolute, `./`, `../`, `~/`, or relative to the bundle. A path already in the registry (compared canonically,
case-insensitively on macOS and Windows) reuses that media item. A new existing file is registered on apply as a
media item awaiting probe, with a stable id derived from its path (so applying the same file twice registers it once);
the next projection shows its name. A path that does not exist is `src.unresolved`.

## 6. Pending placeholders

`pending={true}` with an optional `pendingDescription`; start/end give its duration. Counted in the header and by
verify (error). Filling = setting `src` and removing `pending`: the id, position and duration stay unless edited.

## 7. Apply semantics (summary)

1. Parse → diagnostics. Errors refuse the whole apply; warnings apply and are listed in the next header.
2. The base is the revision named by `rev:`. Missing/malformed → `rev.missing`/`rev.malformed`; newer than the
   project → `rev.newer`; no longer retained → `rev.pruned`.
3. Items with an `id` present in the base are edits of that item; items without `id`, or with an id not in the base,
   are new (they keep a given id if it is free, else get a new one); base items missing from the file are removed
   ("removed N items" with ids and names); a changed id is a removal plus an addition.
4. Field-level 3-way merge (known objects one key deeper, `keyframeTracks` one property deeper, other arrays
   whole): base B, file F, current C. C = B → F;
   C = F → nothing; otherwise a conflict, file wins by default, `--prefer editor` keeps C; every conflict is reported
   with id, field, both values and the side kept. Removal vs edit is a conflict resolved the same way. Track order,
   aspect and fps are single values under the same rule. When the apply removes every other member of a link
   group, the plan lists the item left alone (`orphanedLinks`).
5. A new item identical to one the editor gained since the base (the same file applied twice) is already applied.
   Ripple edits made since the base (ripple delete, ripple trim, insert, extract, close gap, and their undo and
   redo) are replayed onto the file first: for every item the file changed that is also in the base, the base's
   start and end pass through each ripple's time map, and the file's start and end keep their distance from them.
   So a file that moves item B 1 s later lands B 1 s after where the ripple put it. Items the file did not change,
   and items the file adds, are not mapped. Conflicts on items a ripple touched carry `group: "ripple <rev>"`.
6. The result is one batch through the document pipeline (invariants enforced, one revision, one undo step); an empty
   change set creates no revision.
7. **Scoped apply.** A file changes only its own timeline: the merge runs on that timeline's tracks and items (base
   and current alike), and the result replaces only them, so content of other timelines can never change, even by
   omission. A new item or track whose id belongs to another timeline gets a new id; an item or track the editor
   moved to another timeline since the base stays there (a conflict says so). An unknown root `id` refuses the apply
   (`timeline.missing`); `<marker>` in another timeline's file is `structure.element`.

Text-edit apply takes `{oldText, newText}` edits against the projection printed at the current revision: each
`oldText` must occur exactly once (`edit.ambiguous` lists every match), edits must not overlap (`edit.overlap`),
`newText: ""` deletes, insertion anchors on existing text; the result is applied as above with that revision as base.

## 8. Diagnostic codes

| Code | Severity | Meaning |
|---|---|---|
| `syntax` | error | Not valid TSX (after an error inside an item, that item is skipped and checking continues) |
| `structure.root` | error | Not exactly `export default (<timeline>…</timeline>);` |
| `structure.element` | error | Unknown tag, item outside a track, element inside an item, fragment |
| `structure.text` | error | Text between elements |
| `structure.attribute` | error | Namespaced attribute (`a:b`) |
| `literal.only` | error | A non-literal value |
| `attr.duplicate` | error | Attribute (or object key) given twice |
| `attr.required` | error | Item without `start`/`end`, track without `kind` |
| `attr.reserved` | error | Document field name used instead of its projection form |
| `attr.unknown` | warning | Unknown `<timeline>` attribute (ignored) |
| `enum.known`, `value.type`, `value.range`, `value.nonNegative`, `value.finite` | error | Value invalid for a known field (field registry) |
| `object.key.unknown` | warning | Unknown key inside a known object (kept) |
| `textSpans.dropped` | warning | An apply changed an item's text or spans and dropped spans past its last word (named in the message) |
| `src.unresolved` | error | `src` is not a media name or id and no file exists at the path |
| `item.id.unique`, `track.id.unique`, `marker.id.unique` | error | An id appears twice in the file |
| `marker.note.length` | error | A marker note is longer than 4,000 characters |
| `item.time.order` | error | `end` is not after `start` |
| `timeline.missing` | refusal | The root `id` names no timeline of the project |
| any document invariant code | error | The merged result would violate a document invariant (reported at the item) |

## 9. Verify lints (this change)

| Lint | Severity | Finding |
|---|---|---|
| `overlap` | error | Two items on one track overlap in time |
| `gap` | warning | Uncovered time on the main track — the bottom-most video track, the base layer — between 0 and its last item (≥ 1 ms) |
| `past-source` | warning | A clip/audio item uses more source than the media has (`in + (end − start) × speed > duration`): video holds its last frame |
| `missing-media` | error | Referenced media is not in the project, offline, or failed to probe |
| `pending` | error | A pending placeholder |
| `time.offFrame` | warning | An item's start or end is not on the timeline's frame grid (`fps`) |
| `link.single` | warning | A link group has only one member |
| `link.offset` | warning | Members of a link group show different source offsets (`start − in ÷ speed`); the message gives the drift in frames |
| `keyframe.notRendered` | warning | An item has keyframes for a property that preview and export do not draw yet (`gaussianBlur`). `edit_keyframes` and `apply_timeline` return the same finding when they write such keyframes |

Verify exits 1 when any finding is an error. Later changes register more lints (off-screen text, invalid
compositions) in the same registry.

## 10. Typings

`timeline.d.ts` is generated from the field registry (committed copy: `docs/spec/timeline.d.ts`, CI drift check) and
written next to `timeline.tsx`. It declares `JSX.IntrinsicElements` for every tag. Attribute and object types include
`[key: string]: unknown` because `check` accepts unknown attributes and keys; `tools/check-projection-types.sh`
type-checks the golden corpus against it with `tsc --strict`.
