# `ove timeline`: timelines, nests and multicam groups

A project holds one or more timelines. Every project has the main timeline `tl_main`; its projection is
`timeline.tsx`, as before. Every other timeline has its own file, `timelines/<id>.tsx`, with the timeline's id in its
root element: `<timeline id="tl_intro" name="Intro" aspect="9:16">`. Applying a file changes only its own timeline,
so an agent can edit one timeline with no risk to the others. The revision number (`rev`) is the project's, in every
file.

| Command | Does |
|---|---|
| `ove timeline list <project>` | The timelines: id, name, kind, aspect, frame rate, duration, tracks and items, file, and the nest or multicam items that show each one. |
| `ove timeline new <project> <name> [--aspect <ratio>] [--fps <n>]` | Add an empty timeline (aspect and frame rate default to the project's). |
| `ove timeline rename <project> <timeline> <name>` | Rename a timeline. |
| `ove timeline rm <project> <timeline>` | Remove a timeline with its tracks and items. Refused for `tl_main` and while a nest or multicam item shows it (`timeline.inUse` lists them). |
| `ove timeline nest <project> <item>… [--name <name>]` | Move the items (and their link partners) into a new timeline and put one nest item in their place. Item ids do not change. |
| `ove timeline flatten <project> <nest item>` | Put a nest's items back in place of the nest, with times mapped and clipped to its range. Warnings name looks on the nest (grade, effects, transform, …) that were not kept. |
| `ove source print <project> --timeline <id>` | Print a timeline's projection (see `ove source`). |
| `ove source apply <project> [file] --timeline <id>` | Apply a timeline's projection (default file `timelines/<id>.tsx`). |

Each command that changes the project is one revision and one undo step. MCP and the in-app assistant have the same
commands as tools: `list_timelines`, `new_timeline`, `rename_timeline`, `remove_timeline`, `nest_items`,
`flatten_nest`, and the `timeline` argument of `print_timeline`, `check_timeline` and `apply_timeline`.

## Nests

A nest item shows another timeline at its range: `<nest id="n_1" timeline="tl_intro" start={10} end={18} in={2}/>`
plays `tl_intro` from its time 2 s at timeline time 10 s. The nested picture is fitted into the frame, so a 9:16
timeline nested in a 16:9 one is pillarboxed. A nest's look (transform, opacity, grade, effects, transitions) and
sound (volume, mute) apply to the whole nested timeline. A timeline may not nest itself, directly or through others
(`nest.acyclic`), and nesting is at most 8 levels deep (`nest.depth`).

## Refusal codes

| Code | Meaning |
|---|---|
| `timeline.missing` | There is no timeline with that id. |
| `timeline.main` | The main timeline cannot be removed. |
| `timeline.inUse` | A nest or multicam item shows the timeline. |
| `timeline.mismatch` | `--timeline` names another timeline than the file's root element. |
| `nest.overlap` | Other items overlap the selection's range on every track of the selection. |
| `nest.timeline.exists`, `nest.acyclic`, `nest.depth` | A nest names a missing timeline, loops, or nests deeper than 8 levels. |
| `flatten.notNest` | The item is not a nest. |

## Examples

The project `Demo` has a text item `i_a` from 0 to 10 s and `i_b` from 10 to 20 s on track `t_main`.

```sh
ove timeline new Demo Vertical --aspect 9:16              # exit 0
ove timeline list Demo --json                              # exit 0
ove source print Demo --timeline tl_vertical               # exit 0
ove timeline nest Demo i_a --name Intro --json             # exit 0
ove timeline rm Demo tl_intro                              # exit 1
ove timeline flatten Demo n_1                              # exit 0
ove timeline rename Demo tl_vertical "Vertical cut"        # exit 0
ove timeline rm Demo tl_vertical                           # exit 0
ove timeline rm Demo tl_main                               # exit 1
```
