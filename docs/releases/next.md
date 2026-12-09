# Notes for the next release (after 0.1.0 alpha 2)

Items for the next release notes. Move them into that release's file when it is cut, then empty this file.

## Keyboard shortcuts changed

The Default keymap now follows the reference spec (docs/keymaps.md). Four keys you may know from alpha 2 changed:

| Key | Alpha 2 | Now |
| --- | --- | --- |
| B | Blade tool | Split at the playhead (the blade tool is C) |
| S | Split at the playhead | Snapping on / off (Shift+S removes silences) |
| M | Add a marker | Mute the selection (Alt+M adds a marker) |
| D | Duplicate | Nothing (Ctrl+D or ⌘D duplicates) |

On the first start after the update, the app shows this once and offers **Keep my old keys**, which keeps S, B, M and
D as they were (and puts Toggle Snapping on N and Mute on Shift+M). Settings → Shortcuts now has five presets
(Default, Premiere-style, Resolve-style, Final Cut-style, CapCut-style), search, conflict checks, and keymap import and
export.

## Preferences

Language, shortcuts, clip colours and the crash-report choice are kept in one preferences file, so clearing the web
view data no longer resets them. Settings → General shows the language (English only until translations are
reviewed); Settings → Appearance sets one colour per kind of clip.

## Known issues

- Windows, H.264 export: on some computers the H.264 encoder can stop responding while it opens. The export then
  stops after 2 minutes with a message that names the encoder ("the encoder (h264_mf, mpeg4) stopped responding:
  opening the encoders did not finish within 120 s …"), instead of waiting forever, and leaves no file. Export again:
  later exports skip the encoder that stopped. If the next export stops too, restart the app. We saw this only on a
  test computer without a graphics card (about 1 in 3 test runs), and we do not yet know which encoder causes it. Since
  this release, H.264 exports open the NVIDIA, Intel and AMD encoders only after the app has checked that they work
  on this computer, which removes three of the four encoders that could stop.

## Known limits

- Multicam: making a multicam group (the `create_multicam` tool) is available to agents and the command line only. The
  app has no button or menu for it yet. In the app you can switch angles of a group once it exists.
- Fork and port: forking a saved version into a new timeline (`fork_version`) and porting the fork's changes back
  (`port_version`) are agent and command-line tools only. The app has no button or menu for them yet.
