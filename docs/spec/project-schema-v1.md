# Project schema v1

Generated from the `ove-core` field registry (`cargo run -p ove-core --bin ove-schema`); CI fails if it drifts.
Behaviour contract: docs/spec/document-model.md. Machine-readable form: `docs/spec/project.schema.json`.

Conventions:
- Times are seconds as JSON numbers, stored at microsecond precision (integers when whole).
- Fields equal to their default may be omitted; projections always omit them.
- Unknown fields are preserved on read and write, in their original order. Unknown keys inside known closed objects
  are kept and reported as warnings; open objects (`{…}`) take preset parameters.
- Invariant codes are listed in `crates/ove-core/src/invariants.rs`.

## Document

| field | type | meaning |
|---|---|---|
| `format` | `"ove-project"` | format id |
| `version` | integer | schema version (1) |
| `project` | object | see Project |
| `media` | array of registry entries | where media files live and their last known state |

## Project

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `id` | string |  | yes | Project id. |
| `name` | string |  | yes | Project name (free text; the bundle folder never changes on rename). |
| `createdAt` | integer |  |  | ms since the epoch. |
| `updatedAt` | integer |  |  | ms since the epoch. |
| `stateUpdatedAt` | integer ≥ 0 |  | yes | Current revision (rev), ms-based. |
| `aspectRatio` | `16:9` \| `4:3` \| `3:4` \| `9:16` \| `1:1` \| `4:5` |  | yes | Frame aspect ratio. |
| `fps` | number [1..240] | `30` |  | Timeline frame rate; edits snap to its frame grid. |
| `media` | any |  |  | Media items. |
| `timelineItems` | any |  |  | Items. |
| `tracks` | any |  |  | Tracks. |
| `markers` | any |  |  | Timeline markers (see Marker). |
| `timelines` | any |  |  | Timelines (see Timeline); omitted when the project has only the main timeline. |
| `folders` | array of object {path, query, scope} |  |  | Media panel folders that hold no media yet, and smart folders (saved queries). |
| `speakers` | array of object {id, name, color} |  |  | Project speakers (see Speaker): who speaks, matched across media files. |

Other project fields (`cast`, `temp`, `mediaBaseDirectory`, …) are preserved and changed with `updateProject`.

## Track

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `id` | string |  | yes | Unique track id. |
| `name` | string |  |  | Display name. |
| `order` | integer ≥ 0 |  | yes | Position; 0 is the top layer. Unique and contiguous. |
| `type` | `video` \| `audio` \| `caption` \| `adjustment` \| `layout` |  | yes | Track type. |
| `locked` | boolean | `false` |  | Locked tracks cannot be edited in the GUI. |
| `visible` | boolean | `true` |  | Hidden tracks render nothing. |
| `muted` | boolean | `false` |  | Muted tracks play no audio. |
| `syncLock` | boolean | `true` |  | Ripple edits on other tracks shift this track's items too. |
| `timelineId` | string | `"tl_main"` |  | Id of the timeline the track belongs to. |
| `role` | `angle` \| `mic` \| `both` |  |  | Multicam member role: angle (picture), mic (sound) or both. |
| `label` | string |  |  | Multicam member label shown in the angle grid. |
| `language` | string |  |  | Caption track language (ISO 639-1), set on translated caption tracks. |

## Media item (`project.media[]`)

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `id` | string |  | yes | Unique media id. |
| `createdAt` | integer |  |  | ms since the epoch. |
| `addedAt` | integer |  |  | ms since the epoch. |
| `data` | any |  |  | type, fileName, format, size, duration, width, height, frameRate, hasAudio, statuses, … |
| `name` | string |  |  | Display name set by a rename; absent means the file name without its extension. |
| `folder` | string |  |  | Media panel folder, `/`-separated (`Interviews/Day 1`); absent means the top level. |
| `tags` | array of string |  |  | Tags, in the order they were added. |
| `subclips` | array of object {id, name, in, out} |  |  | Saved source ranges of this media, shown under it and dragged like media. |
| `speakerMap` | object {, …} |  |  | Project speaker id of each local speaker cluster of this file (`c0`, or a split part `c0a`/`c0b`). |

## Registry entry (`media[]`)

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `mediaId` | string |  | yes | Id of the media item. |
| `nativePath` | string |  | yes | Absolute path of the file, or relative to the bundle when owned. |
| `ownedByBundle` | boolean |  | yes | The file lives in the bundle's media/ folder. |
| `probeStatus` | `awaiting-probe` \| `probed` \| `failed` | `"awaiting-probe"` |  | Probe state. |
| `size` | integer ≥ 0 |  |  | Last known file size in bytes. |
| `modifiedAt` | integer |  |  | Last known modification time, ms since the epoch. |
| `contentId` | string |  |  | Content identity: hash of the size and sampled content; derived data is keyed by it. |

## Marker (`project.markers[]`)

Written in time order, then id; omitted when there are none.

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `id` | string |  | yes | Marker id. |
| `at` | seconds ≥ 0 |  | yes | Timeline time of the marker, in seconds. |
| `dur` | seconds ≥ 0 | `0` |  | Duration in seconds; 0 for a point marker. |
| `name` | string |  |  | Short label. |
| `color` | string |  |  | A named colour (red, orange, yellow, green, teal, blue, purple, pink) or #rrggbb. |
| `status` | `open` \| `review` \| `resolved` | `"open"` |  | Review status: open, review or resolved. |
| `assignee` | string |  |  | Who should act on it: `user`, `agent` or a name. |
| `note` | string |  |  | Free text, at most 4,000 characters. |

## Speaker (`project.speakers[]`)

Speaker ids are unique. Each media item's `speakerMap` names the speaker of each of its local speaker clusters.

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `id` | string |  | yes | Speaker id (`S1`, `S2`, …); never changes. |
| `name` | string |  | yes | Display name. |
| `color` | string |  | yes | Tint colour, `#rrggbb`. |

## Timeline (`project.timelines[]`)

Every project has the main timeline `tl_main`; tracks without a `timelineId` belong to it. Omitted when the project has only the main timeline with its default name. The main timeline's aspect ratio and frame rate are the project's.

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `id` | string |  | yes | Timeline id; `tl_main` is the main timeline. |
| `name` | string |  |  | Display name. |
| `kind` | `edit` \| `multicam` | `"edit"` |  | edit, or multicam for a multicam group. |
| `aspectRatio` | `16:9` \| `4:3` \| `3:4` \| `9:16` \| `1:1` \| `4:5` |  |  | Frame aspect ratio; absent means the project's. |
| `fps` | number [1..240] |  |  | Frame rate; absent means the project's. |
| `forkedFrom` | any |  |  | For a timeline forked from a named version: {timeline, rev, version, idMap} (the source timeline, the version's revision, the version name, and fork id → source id for items and tracks). |
| `trackOrigins` | any |  |  | For a timeline made by nesting: {track id: parent track id}, the parent track each of its tracks took items from; flattening puts them back there. |

## Items

Every item has these head fields:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `id` | string |  | yes | Unique item id. |
| `trackId` | string |  | yes | Id of the track the item is on. |
| `type` | `video` \| `image` \| `audio` \| `text` \| `caption` \| `code` \| `adjustment` \| `shader` \| `lottie` \| `nest` \| `multicam` |  | yes | Item type. |
| `startTime` | seconds ≥ 0 |  | yes | Timeline start, seconds. |
| `endTime` | seconds ≥ 0 |  | yes | Timeline end, seconds (greater than startTime). |

### `video`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |
| `colorGrading` | object {exposure, brightness, contrast, highlights, shadows, temperature, tint, saturation, vibrance, gamma} |  |  | Basic colour adjustments. |
| `colorGrade` | object {wheels, curves, saturation, lut, match} |  |  | Wheels, curves, LUT and match. |
| `volume` | number [0..200] | `100` |  | Volume in percent. |
| `muted` | boolean | `false` |  | Muted. |
| `audioFadeIn` | object {duration, easing} |  |  | Audio fade at the start. |
| `audioFadeOut` | object {duration, easing} |  |  | Audio fade at the end. |
| `playbackSpeed` | number [0.01..100] | `1` |  | Playback speed factor. |
| `playbackDirection` | `forward` \| `reverse` | `"forward"` |  | Playback direction. |
| `denoise` | number [0..100] | `0` |  | Speech clean-up amount in percent: the sound is this blend of a cleaned copy and the original. The cleaned copy is made once per media file in the background; until it is ready playback uses the original sound, and export makes it first. |

### `image`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |
| `colorGrading` | object {exposure, brightness, contrast, highlights, shadows, temperature, tint, saturation, vibrance, gamma} |  |  | Basic colour adjustments. |
| `colorGrade` | object {wheels, curves, saturation, lut, match} |  |  | Wheels, curves, LUT and match. |

### `audio`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |
| `volume` | number [0..200] | `100` |  | Volume in percent. |
| `muted` | boolean | `false` |  | Muted. |
| `audioFadeIn` | object {duration, easing} |  |  | Audio fade at the start. |
| `audioFadeOut` | object {duration, easing} |  |  | Audio fade at the end. |
| `playbackSpeed` | number [0.01..100] | `1` |  | Playback speed factor. |
| `playbackDirection` | `forward` \| `reverse` | `"forward"` |  | Playback direction. |
| `denoise` | number [0..100] | `0` |  | Speech clean-up amount in percent: the sound is this blend of a cleaned copy and the original. The cleaned copy is made once per media file in the background; until it is ready playback uses the original sound, and export makes it first. |

### `text`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `textContent` | string |  |  | The text. |
| `fontFamily` | string |  |  | Font family. |
| `fontSize` | number [0..] |  |  | Font size in pixels. |
| `fontWeight` | any |  |  | Font weight (number or keyword). |
| `fontStyle` | `normal` \| `italic` | `"normal"` |  | Font style. |
| `color` | string |  |  | Text colour. |
| `textAlign` | `left` \| `center` \| `right` \| `justify` | `"center"` |  | Alignment. |
| `lineHeight` | number [0..] |  |  | Line height multiplier. |
| `letterSpacing` | number |  |  | Letter spacing in pixels. |
| `strokeColor` | string |  |  | Outline colour. |
| `strokeWidth` | number [0..] |  |  | Outline width in pixels. |
| `shadowColor` | string |  |  | Shadow colour. |
| `shadowBlur` | number [0..] |  |  | Shadow blur in pixels. |
| `shadowOffsetX` | number |  |  | Shadow x offset in pixels. |
| `shadowOffsetY` | number |  |  | Shadow y offset in pixels. |
| `backgroundColor` | string |  |  | Background box colour. |
| `backgroundOpacity` | number [0..1] |  |  | Background box opacity. |
| `backgroundPadding` | number [0..] |  |  | Background box padding in pixels. |
| `textAnimation` | object {preset, …} |  |  | Text animation preset and parameters. |
| `textFill` | `color` \| `footage` \| `inverted` | `"color"` |  | How the letters are filled: color (the text colour), footage (the composite below shows through the letters; the rest of the box is footageMatteColor) or inverted (the inverse of the composite below). |
| `footageMatteColor` | string |  |  | Colour around the letters of a footage fill (default black). |
| `textSpans` | array of object {from, to, color, fontWeight, fontStyle, backgroundColor, scale} |  |  | Per-word styles by word index; spans past the last word are dropped on apply. |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |

### `caption`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `captionText` | string |  |  | Full caption text. |
| `captionSegments` | array of object {id, text, startTime, endTime, wordTimings} |  |  | Timed segments with word timings. |
| `captionPresetId` | string |  |  | Caption style preset. |
| `captionPosition` | any |  |  | Caption position. |
| `captionFontSize` | number [0..] |  |  | Font size in pixels. |
| `captionFontFamily` | string |  |  | Font family. |
| `captionTextColor` | string |  |  | Text colour. |
| `captionHighlightColor` | string |  |  | Active-word highlight colour. |
| `textSpans` | array of object {from, to, color, fontWeight, fontStyle, backgroundColor, scale} |  |  | Per-word styles by word index of the caption text; spans past the last word are dropped on apply. |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |

### `code`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `codeComposition` | object {source, template, props, width, height, assets} |  |  | Motion-graphics composition (pure JSX of {time, width, height, assets}). |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |

### `adjustment`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `adjustmentKind` | string |  |  | Kind of adjustment layer. |
| `lutPresetId` | string |  |  | LUT preset id. |
| `lutIntensity` | number [0..1] | `1` |  | LUT blend amount. |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |
| `colorGrading` | object {exposure, brightness, contrast, highlights, shadows, temperature, tint, saturation, vibrance, gamma} |  |  | Basic colour adjustments. |
| `colorGrade` | object {wheels, curves, saturation, lut, match} |  |  | Wheels, curves, LUT and match. |

### `shader`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `shaderComposition` | object {source, template, params, controls, amount, fadeIn, fadeOut, region, defaults} |  |  | Shader layer definition. |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |

### `lottie`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `speed` | number [0.01..100] | `1` |  | Animation speed factor. |
| `loop` | boolean | `false` |  | Play the animation again from its start when it ends. |
| `holdLast` | boolean | `true` |  | When the animation ends before the item does (and does not loop), show its last frame; false shows nothing. |
| `colorSlots` | any |  |  | Colour overrides by the animation's colour slot id: {"slotId": "#rrggbb"}. |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |

### `nest`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `timeline` | string |  |  | Id of the nested timeline. |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |
| `colorGrading` | object {exposure, brightness, contrast, highlights, shadows, temperature, tint, saturation, vibrance, gamma} |  |  | Basic colour adjustments. |
| `colorGrade` | object {wheels, curves, saturation, lut, match} |  |  | Wheels, curves, LUT and match. |
| `volume` | number [0..200] | `100` |  | Volume in percent. |
| `muted` | boolean | `false` |  | Muted. |
| `audioFadeIn` | object {duration, easing} |  |  | Audio fade at the start. |
| `audioFadeOut` | object {duration, easing} |  |  | Audio fade at the end. |
| `playbackSpeed` | number [0.01..100] | `1` |  | Playback speed factor. |
| `playbackDirection` | `forward` \| `reverse` | `"forward"` |  | Playback direction. |
| `denoise` | number [0..100] | `0` |  | Speech clean-up amount in percent: the sound is this blend of a cleaned copy and the original. The cleaned copy is made once per media file in the background; until it is ready playback uses the original sound, and export makes it first. |

### `multicam`

Fields in projection attribute order:

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `name` | string | `""` |  | Display name. |
| `trimStart` | seconds ≥ 0 | `0` |  | Seconds trimmed from the start of the source. |
| `trimEnd` | seconds ≥ 0 | `0` |  | Seconds trimmed from the end of the source. |
| `mediaItemId` | string |  |  | Id of the media item the item plays. |
| `pending` | boolean | `false` |  | Placeholder awaiting generated or supplied media. |
| `pendingDescription` | string |  |  | What the pending placeholder should become. |
| `link` | string |  |  | Link group: items with the same value move, trim, slip and delete together. |
| `timeline` | string |  |  | Id of the multicam group (a timeline of kind multicam). |
| `angle` | string |  |  | Track id of the member whose picture is shown. |
| `audio` | array of string |  |  | Track ids of the members whose sound plays; absent means the angle's. |
| `seam` | string |  |  | Id of the program item an angle switch split this one from; a later switch joins them again when they match. |
| `transform` | object {x, y, scale, rotation, flipX, rotationX, rotationY} |  |  | Position, scale, rotation, flip. |
| `crop` | object {top, right, bottom, left} |  |  | Crop in percent per edge. |
| `opacity` | number [0..1] | `1` |  | Opacity. |
| `hidden` | boolean | `false` |  | Hidden items render nothing. |
| `zIndex` | number | `0` |  | Stacking order within the track. |
| `blendMode` | `normal` \| `multiply` \| `screen` \| `overlay` \| `darken` \| `lighten` \| `color-dodge` \| `color-burn` \| `hard-light` \| `soft-light` \| `difference` \| `exclusion` \| `hue` \| `saturation` \| `color` \| `luminosity` | `"normal"` |  | Blend mode. |
| `borderRadius` | number [0..] | `0` |  | Corner radius in pixels. |
| `gaussianBlur` | number [0..] | `0` |  | Blur radius in pixels. |
| `keyframeTracks` | array of object {property, keyframes, easing} |  |  | Animated properties. |
| `transitionIn` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the start. |
| `transitionOut` | object {type, presetId, duration, easing, direction, …} |  |  | Transition at the end. |
| `effects` | array of object {id, type, …} |  |  | Effect stack. |
| `layout` | object {preset, slot} |  |  | Layout slot the item fills (x, y, w, h from the preset). |
| `captionComposition` | object {mode, fallback} |  |  | Caption depth compositing. |
| `autoReframe` | boolean | `true` |  | Fill the frame height with a centred crop when not transformed. |
| `colorGrading` | object {exposure, brightness, contrast, highlights, shadows, temperature, tint, saturation, vibrance, gamma} |  |  | Basic colour adjustments. |
| `colorGrade` | object {wheels, curves, saturation, lut, match} |  |  | Wheels, curves, LUT and match. |
| `volume` | number [0..200] | `100` |  | Volume in percent. |
| `muted` | boolean | `false` |  | Muted. |
| `audioFadeIn` | object {duration, easing} |  |  | Audio fade at the start. |
| `audioFadeOut` | object {duration, easing} |  |  | Audio fade at the end. |
| `playbackSpeed` | number [0.01..100] | `1` |  | Playback speed factor. |
| `playbackDirection` | `forward` \| `reverse` | `"forward"` |  | Playback direction. |
| `denoise` | number [0..100] | `0` |  | Speech clean-up amount in percent: the sound is this blend of a cleaned copy and the original. The cleaned copy is made once per media file in the background; until it is ready playback uses the original sound, and export makes it first. |

### Nested objects

#### `transform`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `x` | number | `0` |  | Horizontal offset in pixels from the frame centre. |
| `y` | number | `0` |  | Vertical offset in pixels from the frame centre. |
| `scale` | number [0..] | `1` |  | Uniform scale factor. |
| `rotation` | number | `0` |  | Rotation in degrees, clockwise. |
| `flipX` | boolean | `false` |  | Mirror horizontally. |
| `rotationX` | number [-80..80] | `0` |  | Perspective tilt about the horizontal axis in degrees, -80 to 80 (text items; top edge away when positive). |
| `rotationY` | number [-80..80] | `0` |  | Perspective tilt about the vertical axis in degrees, -80 to 80 (text items; right edge away when positive). |

#### `crop`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `top` | number [0..100] | `0` |  | Percent of height removed from the top. |
| `right` | number [0..100] | `0` |  | Percent of width removed from the right. |
| `bottom` | number [0..100] | `0` |  | Percent of height removed from the bottom. |
| `left` | number [0..100] | `0` |  | Percent of width removed from the left. |

#### `keyframeTracks`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `property` | `x` \| `y` \| `scale` \| `rotation` \| `opacity` \| `gaussianBlur` \| `borderRadius` \| `volume` \| `crop.top` \| `crop.right` \| `crop.bottom` \| `crop.left` \| `effects.<effect id>.<parameter>` |  |  | Animated property, or an effect parameter as `effects.<effect id>.<parameter>`. |
| `keyframes` | array of object {time, value, easing} |  |  | Keyframes in time order. |
| `easing` | `linear` \| `ease-in` \| `ease-out` \| `ease-in-out` \| `hold` | `"linear"` |  | Interpolation between keyframes. |

#### `keyframes`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `time` | seconds ≥ 0 |  |  | Seconds from the item's start. |
| `value` | number |  |  | Property value at that time. |
| `easing` | `linear` \| `ease-in` \| `ease-out` \| `ease-in-out` \| `hold` |  |  | Easing of the segment that starts here (overrides the track easing). |

#### `transitionIn`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `type` | string |  |  | Built-in transition type. |
| `presetId` | string |  |  | Transition preset id. |
| `duration` | seconds ≥ 0 |  |  | Seconds. |
| `easing` | `linear` \| `ease-in` \| `ease-out` \| `ease-in-out` |  |  | Easing curve. |
| `direction` | `left` \| `right` \| `up` \| `down` |  |  | Direction of travel for wipe, push and fly. |

#### `transitionOut`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `type` | string |  |  | Built-in transition type. |
| `presetId` | string |  |  | Transition preset id. |
| `duration` | seconds ≥ 0 |  |  | Seconds. |
| `easing` | `linear` \| `ease-in` \| `ease-out` \| `ease-in-out` |  |  | Easing curve. |
| `direction` | `left` \| `right` \| `up` \| `down` |  |  | Direction of travel for wipe, push and fly. |

#### `effects`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `id` | string |  |  | Effect instance id. |
| `type` | string |  |  | Effect preset type. |

#### `layout`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `preset` | `split-horizontal` \| `split-vertical` \| `3up-horizontal` \| `3up-vertical` \| `4up-horizontal` \| `4up-vertical` \| `grid-2x2` \| `pip-bottom-right` \| `pip-bottom-left` \| `pip-top-right` \| `pip-top-left` \| `hero-top` \| `hero-bottom` \| `hero-left` \| `hero-right` |  |  | Layout preset. |
| `slot` | number [0..] | `0` |  | Slot index within the preset. |

#### `captionComposition`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `mode` | `front` \| `behind-subject` | `"front"` |  | Draw in front of or behind the subject. |
| `fallback` | `front` \| `hide` | `"front"` |  | When no subject matte is available. |

#### `colorGrading`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `exposure` | number | `0` |  | Exposure adjustment. |
| `brightness` | number | `0` |  | Brightness adjustment. |
| `contrast` | number | `0` |  | Contrast adjustment. |
| `highlights` | number | `0` |  | Highlights adjustment. |
| `shadows` | number | `0` |  | Shadows adjustment. |
| `temperature` | number | `0` |  | White-balance temperature shift. |
| `tint` | number | `0` |  | White-balance tint shift. |
| `saturation` | number | `0` |  | Saturation adjustment. |
| `vibrance` | number | `0` |  | Vibrance adjustment. |
| `gamma` | number | `0` |  | Gamma adjustment. |

#### `colorGrade`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `wheels` | any |  |  | Lift/gamma/gain/offset wheels, each {r,g,b,y}. |
| `curves` | any |  |  | master, red, green, blue, hueVsSat, hueVsHue, hueVsLum, lumVsSat curves. |
| `saturation` | number |  |  | Global saturation. |
| `lut` | object {preset, file, intensity, stage} |  |  | LUT applied in the grade. |
| `match` | any |  |  | Reference match; fitted on apply and replaced by concrete values. |

#### `lut`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `preset` | string |  |  | LUT preset id. |
| `file` | string |  |  | Path to a .cube file (copied into the bundle on apply). |
| `intensity` | number [0..1] | `1` |  | Blend amount. |
| `stage` | `input` \| `look` | `"look"` |  | Where in the grade the LUT applies. |

#### `audioFadeIn`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `duration` | seconds ≥ 0 |  |  | Seconds. |
| `easing` | `linear` \| `ease-in` \| `ease-out` \| `ease-in-out` | `"linear"` |  | Fade curve. |

#### `audioFadeOut`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `duration` | seconds ≥ 0 |  |  | Seconds. |
| `easing` | `linear` \| `ease-in` \| `ease-out` \| `ease-in-out` | `"linear"` |  | Fade curve. |

#### `textAnimation`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `preset` | string |  |  | Text animation preset id. |

#### `textSpans`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `from` | integer ≥ 0 |  |  | First word index (0-based). |
| `to` | integer ≥ 0 |  |  | Last word index, inclusive. |
| `color` | string |  |  | Text colour of these words. |
| `fontWeight` | any |  |  | Font weight of these words (number or keyword). |
| `fontStyle` | `normal` \| `italic` |  |  | Font style of these words. |
| `backgroundColor` | string |  |  | Background colour behind these words. |
| `scale` | number [0.1..10] |  |  | Size of these words relative to the item's font size. |

#### `captionSegments`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `id` | string |  |  | Segment id. |
| `text` | string |  |  | Segment text. |
| `startTime` | seconds ≥ 0 |  |  | Seconds, item-relative. |
| `endTime` | seconds ≥ 0 |  |  | Seconds, item-relative. |
| `wordTimings` | array of object {word, start, end} |  |  | Per-word timings. |

#### `wordTimings`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `word` | string |  |  | The word. |
| `start` | seconds ≥ 0 |  |  | Seconds. |
| `end` | seconds ≥ 0 |  |  | Seconds. |

#### `codeComposition`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `source` | string |  |  | JSX source: a pure function of {time, width, height, assets}. |
| `template` | string |  |  | Template id (instead of source). |
| `props` | any |  |  | Template props. |
| `width` | number [1..] |  |  | Composition width in pixels. |
| `height` | number [1..] |  |  | Composition height in pixels. |
| `assets` | any |  |  | Named assets: name → src or {src, in, loop}. |

#### `shaderComposition`

| field | type / range | default | required | meaning |
|---|---|---|---|---|
| `source` | string |  |  | Shader source. |
| `template` | string |  |  | Shader template id (instead of source). |
| `params` | any |  |  | Parameter values. |
| `controls` | any |  |  | Control definitions {label, min, max, step, format, toggle}. |
| `amount` | number |  |  | Overall amount. |
| `fadeIn` | seconds ≥ 0 |  |  | Seconds. |
| `fadeOut` | seconds ≥ 0 |  |  | Seconds. |
| `region` | `all` \| `subject` \| `background` |  |  | Where the shader applies. |
| `defaults` | any |  |  | Template defaults. |

