# `ove timeline export` / `ove timeline import`

Exchange a project's timeline with other editors.

| Format | Extension | Opens in |
|---|---|---|
| FCPXML 1.10–1.14 | `.fcpxml` | Final Cut Pro, DaVinci Resolve |
| Final Cut Pro 7 XML (xmeml v5) | `.xml` | Premiere Pro, DaVinci Resolve, Final Cut Pro 7 |
| CMX3600 EDL | `.edl` | Most editors and finishing tools (one video track, one audio track) |
| OpenTimelineIO | `.otio` | OpenTimelineIO tools and adapters |

```sh
ove timeline export <project> <file> [--format fcpxml|xml|edl|otio] [--fps <n>] [--target resolve|fcp] [--version 1.10..1.14] [--json]
ove timeline import <project> <file> [--format fcpxml|xml|edl|otio] [--fps <n>] [--target resolve|fcp] [--version 1.10..1.14] [--json]
```

The format comes from `--format`, else from the file's extension. `--fps` (default 30; 29.97 and 23.976 are allowed)
sets the frame rate of an exported file and of an imported EDL (the other formats carry their own rate).

For FCPXML, `--target` picks the editor the file is written for (`resolve`, the default, or `fcp`) and `--version` the
format version (`1.10`, the default, to `1.14`). The values are encoded the way that editor reads them (see the
conversion tables below). A version the editor does not open is refused with the versions it does open
(`format.unsupported`). On import, `--target` reads a file as written for that editor (by default, as the file
says), and `--version` refuses a file of another version (`import.version`). Other formats refuse both options.

**Export** writes the video, image, audio and text items. Overlapping items on one track are spread over extra
lanes. Trims and constant speed changes are kept; titles become FCPXML Basic Title / FCP7 Text generators (EDLs carry
only the main video track and the first audio track, with media paths in `* SOURCE FILE:` comments). Hidden items are
written as disabled clips (an EDL leaves them out). FCPXML and FCP7 XML carry each clip's position, scale, rotation,
crop, opacity, volume, audio fades, keyframes of these properties and the source timecode of its file; FCPXML also
carries the horizontal flip. OpenTimelineIO carries every item whole (see below). Every export reports what it left
out (with how many and why) and which properties of the written clips the file does not carry; the text output lists
them under the `wrote …` line.

**Import** adds the file's tracks and clips to the project as one revision: video tracks above the existing tracks,
audio tracks at the bottom, named "Imported …" (OpenTimelineIO files from OpenVideoEditor keep their track names and
order). Media already in the project is reused by path; other files are
added and probed when the project is next opened in the app. EDL events without a path are matched by clip name
against the project's media. Clips whose media is not found become pending placeholders (reported under `missing`).
The extended properties above are read back. Undo removes the whole import.

Examples (exit codes as documented):

```sh
ove timeline export Demo cut.otio # exit 0
ove timeline export Demo cut.fcpxml --fps 29.97 --json # exit 0
ove timeline export Demo cut-fcp.fcpxml --target fcp --version 1.13 # exit 0
ove timeline export Demo cut-resolve.fcpxml --target resolve --version 1.14 # exit 1
ove timeline export Demo cut.xml # exit 0
ove timeline export Demo cut.edl # exit 0
ove timeline export Demo cut.mov # exit 1
ove timeline import Demo cut.otio --json # exit 0
ove timeline import Demo cut.otio --version 1.13 # exit 1
ove timeline import Demo missing.edl # exit 1
```

JSON output: export `{"path", "format", "target", "version", "bytes", "report": {"omitted": [{"kind", "count", "reason"}],
"notCarried", "lost": [{"property", "count", "items"}]}}` (`target` and `version` for FCPXML only);
import `{"rev", "tracks", "clips", "mediaAdded", "missing", "notRestored"}`.
Errors: `format.unknown`, `format.unsupported` (a target or version the format or editor does not take),
`import.version`, `file.unreadable`, `file.unwritable`, `import.invalid` (the file does not parse),
`import.empty` (no clips), `project.locked`.

## Lossless OpenTimelineIO

Each OTIO clip keeps its whole project item and media record under `metadata.ove` (with `version: 1`), and each OTIO
track keeps its project track. This includes captions, motion graphics, adjustment layers and placeholders, which
other tools see as clips without media. Import rebuilds the items field by field, with new ids. When another tool has
removed `metadata.ove`, or it is from a newer version, import uses the OTIO fields (cuts, media, speed, `enabled`) and
`notRestored` lists what was not restored.

## Conversion tables

Our units: position in pixels from the frame centre in the project's reference frame (1920×1080 for 16:9, 1080×1920
for 9:16), y down; scale over the default placement, which fills the frame height; rotation in degrees clockwise; crop
in percent of the source width or height; opacity 0–1; volume in percent of the source level (linear amplitude).

### FCPXML

Every file starts with a comment that names its target (`<!-- ove-target: resolve; … -->`), so our importer reads it
with the same table. Files without the comment are read with the Final Cut Pro column.

| Property | DaVinci Resolve | Final Cut Pro |
|---|---|---|
| Versions opened | 1.10, 1.11, 1.12 | 1.10, 1.11, 1.12, 1.13, 1.14 |
| Position (`adjust-transform position`) | percent of the frame height, y up | percent of the frame height, y up |
| Scale (`adjust-transform scale`) | over the conform fit; a negative x is a flip | over the conform fit; a negative x is a flip |
| Rotation | degrees, counter-clockwise | degrees, counter-clockwise |
| Crop | `adjust-crop mode="crop"` with `crop-rect` | `adjust-crop mode="trim"` with `trim-rect` |
| Crop units | percent of the frame height | percent of the frame height |
| Opacity | `adjust-blend amount`, 0–1 | `adjust-blend amount`, 0–1 |
| Volume | `adjust-volume amount` in dB; `fadeIn` / `fadeOut` | `adjust-volume amount` in dB; `fadeIn` / `fadeOut` |
| Sound or picture of a file alone | a `clip` holding only the `audio` or `video` component | `asset-clip srcEnable="audio"` / `"video"` |
| Retime | `timeMap` over the clip, `start` = in-point | `timeMap` over the whole media, `start` = in-point ÷ speed |
| Keyframe times | from the clip start | from the clip's local `start` |
| Keyframe easing | `interp` (`easeIn`, `easeOut`, `ease`) | `interp` (`easeIn`, `easeOut`, `ease`) |
| Source timecode | `asset start` | `asset start` |
| Footage of another size | its own `format` with its width and height | its own `format` with its width and height |

"Over the conform fit": the scale is multiplied by the ratio of our fill-height placement to a fit inside the frame,
which is 1 when the source is at least as wide as the frame, and more for narrower sources. Silence is −96 dB.

The Resolve values are provisional. They follow the published format until the round trips in the checklist below
are measured; measured factors replace them here and in `Target::encoding`.

### Final Cut Pro 7 XML

| Property | Encoding |
|---|---|
| Position | Basic Motion `center`: `horiz` = x ÷ reference width, `vert` = y ÷ reference height (y down) |
| Scale | Basic Motion `scale`: percent of the source's own size |
| Rotation | Basic Motion `rotation`: degrees, clockwise |
| Crop | Crop filter `left`, `right`, `top`, `bottom`: percent |
| Opacity | Opacity filter `opacity`: percent |
| Volume | Audio Levels `level` on the clip's sound: linear gain (1 = 0 dB) |
| Fades | `transitionitem` with `start-black` / `end-black` alignment at the clip edge |
| Keyframes | `keyframe` with `when` = the in-point plus the frames from the clip start |
| Disabled clip | `<enabled>FALSE</enabled>` |
| Source timecode | the file's `timecode` (`string`, `frame`, `displayformat`) |
| Not carried | horizontal flip, keyframe easing |

## Manual round-trip checklist (each editor release)

Run with the sample project (a 4K clip scaled 120 %, moved 200 px right and 40 px up, rotated 10°, cropped 5 % top
and 10 % right, at 80 % opacity, −6 dB with a 1 s fade-in, scale keyframes, a retimed clip at 200 %, the sound of a
video file used alone, and a 9:16 copy of the project):

1. DaVinci Resolve 19 and 20 (macOS and Windows): export for Resolve at 1.10 and 1.12; import; render frame 1 s of
   each clip; compare with our export of the same frame (SSIM ≥ 0.95). Check the level and fade in the mixer, the
   audio-only clip plays without picture, the retimed clip shows the same frames, keyframes land on the same frames.
2. Final Cut Pro 11 (macOS): export for Final Cut Pro at 1.10 and 1.13; repeat the checks of step 1.
3. Premiere Pro (macOS and Windows): export FCP7 XML; check scale 120 %, position 200 px right of centre, crop, opacity,
   level −6 dB with the fade, keyframes.
4. Record the measured factors (position, scale, rotation, crop, keyframe offsets) in the tables above, update
   `Target::encoding` and the golden files (`UPDATE_GOLDEN=1 cargo test -p ove-interchange`), and note the editor
   versions and results in `openspec/changes/improve-interchange-and-packaging/design.md`.
