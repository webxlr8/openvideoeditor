# Keyboard shortcuts

Every shortcut comes from one keymap: the action registry (`apps/desktop/ui/src/keymap/registry.ts`), the preset the
person chose, and their own rebinds (Settings → Shortcuts). The key handlers, the shortcut list (press `?`), the
in-window menus and the macOS menu bar all read it, so a rebind shows everywhere at once. Design:
`openspec/changes/add-preferences-i18n-and-keymaps/design.md` (D8, D9, D12).

- `Mod` is Command (⌘) on macOS and Ctrl on Windows. A keymap file uses `mod`, so it moves between the two unchanged.
- Letter shortcuts match the physical key when the keyboard layout does not type Latin letters (Russian, Greek), and
  when Option or Alt changes the character (Option+M types µ on a Mac).
- Fixed keys, not in the keymap: Delete (delete), Shift+Delete or Shift+Backspace (ripple delete), Shift+← and
  Shift+→ (10 frames), Home and End (start and end), Esc, 1 to 9 (multicam angles), Mod+Y (redo) and Mod+Shift+D
  (playback diagnostics). A keymap chord on the same key wins.

## Actions

The first 27 are the actions of the reference spec (docs/spec/presets.md, Keyboard shortcuts). `keymap.test.ts` fails
when this table and the registry differ.

<!-- actions:start -->
| Action | Id | Category | Default |
|---|---|---|---|
| Play / pause | `togglePlay` | playback | Space |
| Previous frame | `prevFrame` | playback | ← |
| Next frame | `nextFrame` | playback | → |
| Jump to beginning | `jumpStart` | playback | Mod+← |
| Jump to end | `jumpEnd` | playback | Mod+→ |
| Split at the playhead | `split` | timeline | B |
| Delete selection | `deleteSelected` | timeline | Backspace |
| Duplicate selection | `duplicate` | timeline | Mod+D |
| Copy | `copy` | timeline | Mod+C |
| Cut | `cut` | timeline | Mod+X |
| Paste | `paste` | timeline | Mod+V |
| Mute selection | `muteSelected` | timeline | M |
| Remove silences | `removeSilences` | timeline | Shift+S |
| Undo | `undo` | timeline | Mod+Z |
| Redo | `redo` | timeline | Mod+Shift+Z |
| Select all | `selectAll` | timeline | Mod+A |
| Snapping on / off | `toggleSnapping` | timeline | S |
| Keyframe lanes on / off | `toggleKeyframeLanes` | timeline | U |
| Export | `export` | general | Mod+E |
| Export frame | `exportFrame` | general | Mod+Shift+E |
| Import media | `importMedia` | general | Mod+I |
| Full screen viewer | `toggleFullscreen` | playback | F |
| Show / hide the chat panel | `toggleChat` | general | ] |
| Show / hide the left panel | `toggleLeftPanel` | general | [ |
| Show / hide the timeline | `toggleTimeline` | general | \ |
| Write to the assistant | `focusChat` | general | / |
| Search projects | `searchProjects` | general | Mod+F |
| Pause | `pause` | playback | K |
| Play backwards (repeat for 2×) | `shuttleReverse` | playback | J |
| Play forwards (repeat for 2×) | `shuttleForward` | playback | L |
| Mark in | `markIn` | timeline | I |
| Mark out | `markOut` | timeline | O |
| Mark the selected clip | `markClip` | timeline | X |
| Ripple trim start to the playhead | `rippleTrimStart` | timeline | Q |
| Ripple trim end to the playhead | `rippleTrimEnd` | timeline | W |
| Insert the source clip at the playhead | `insert` | timeline | , |
| Overwrite with the source clip at the playhead | `overwrite` | timeline | . |
| Add a marker at the playhead | `addMarker` | timeline | Alt+M |
| Zoom in | `zoomIn` | timeline | = |
| Zoom out | `zoomOut` | timeline | - |
| Fit the timeline | `zoomFit` | timeline | Mod+0 |
| Select tool | `toolSelect` | tools | V |
| Blade tool (click to cut) | `toolBlade` | tools | C |
| Trim tool (slip, slide, roll) | `toolTrim` | tools | T |
| Show shortcuts | `help` | general | ? |
| Maximise or restore the focused panel | `maximizePanel` | general | ` |
| Edit layout | `layoutEdit` | general | Mod+1 |
| Assistant layout | `layoutAssistant` | general | Mod+2 |
| Review layout | `layoutReview` | general | Mod+3 |
| Vertical layout | `layoutVertical` | general | Mod+4 |
<!-- actions:end -->

Under Premiere-style, \` is the full screen viewer, so maximise has no key there until the person binds one.

Export frame has its chord and its place in the menus; the still-frame export itself comes in a later version.

## Presets

A preset changes only the actions listed here; every other action keeps its Default chord. Choosing a preset keeps
the person's own rebinds; "Reset to preset" removes them. Each map is our own design.

<!-- presets:start -->
| Preset | Id | Changes |
|---|---|---|
| Default | `default` | none |
| Premiere-style | `premiere` | Jump to beginning: Home; Jump to end: End; Split at the playhead: Mod+K; Export: Mod+M; Full screen viewer: `; Keyframe lanes on / off: + |
| Resolve-style | `resolve` | Split at the playhead: Mod+\; Snapping on / off: N; Full screen viewer: P |
| Final Cut-style | `finalcut` | Split at the playhead: Mod+B; Snapping on / off: N; Full screen viewer: Mod+Shift+F |
| CapCut-style | `capcut` | Split at the playhead: Mod+B; Mute selection: Shift+M; Snapping on / off: N |
<!-- presets:end -->

## Reserved chords

These cannot be bound; Settings → Shortcuts says why.

- macOS: ⌘H, ⌥⌘H, ⌘M, ⌘Q, ⌘Tab, ⌘Space, ⌘\`, ⌥⌘Esc. On macOS, Premiere-style keeps Export on ⌘E, because ⌘M
  minimises the window.
- Windows: Ctrl+Alt+Delete, Alt+F4, Alt+Tab, Ctrl+Esc, Alt+Esc, Alt+Space.
- The app: Esc, Tab, Enter, Mod+Shift+D.

## Keymap files

Settings → Shortcuts → Export keymap writes a JSON file; Import keymap reads one:

```json
{
  "format": "openvideoeditor-keymap",
  "version": 1,
  "preset": "resolve",
  "bindings": {
    "export": { "key": "x", "code": "KeyX", "mod": true, "shift": true },
    "muteSelected": null
  }
}
```

`bindings` holds the person's rebinds only (`null`: no chord). Import refuses a file that is not a keymap or has
another `version`, and reports unknown action ids and reserved chords without applying them.

## Where the keymap is stored

In `preferences.json` (`keymap: { preset, overrides }`), so clearing the web view data keeps it. The old single-key
rebinds in web storage move into it once. Builds before this change used S for split, B for the blade tool, M for a
marker and D for duplicate; an older install sees a one-time notice that offers "Keep my old keys".
