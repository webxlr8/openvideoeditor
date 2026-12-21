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

## macOS

The first macOS build (Apple silicon, macOS 14 or later), checked on an Apple M4. It is unsigned: the first time,
open it with Control-click → Open (or allow it in System Settings → Privacy & Security).

- Video decodes through VideoToolbox; ProRes 4444 decodes in software, because VideoToolbox showed its colours wrongly.
- Export uses Apple's H.264, HEVC and ProRes encoders; ProRes 4444, DNxHR and VP9 use FFmpeg's.
- Transcription runs on the GPU (Metal), about twice as fast as on the CPU.
- Settings → Agents & command line → Add to PATH links `ove` into `/usr/local/bin` after macOS asks for your password.
- With "Keep running when the window is closed", the app leaves the Dock and stays in the menu bar; opening it again
  from the Dock, Finder or Spotlight brings the window back. Finished exports and generations notify through
  Notification Centre (macOS asks once).
- A library on an external drive: macOS asks once whether the app may use files on that volume.
- Known: on a Mac with an integrated GPU a four-layer 4K timeline exports at about 0.8x real time, under the 1.5x the
  GPU backend aims for; with a 4K clip open the app uses more memory than its 250 MB target.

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

## Integrations

Settings → Integrations installs add-ons from the public registry
([webxlr8/openvideoeditor-integrations](https://github.com/webxlr8/openvideoeditor-integrations)), which anyone can
submit to: skills, and tool servers that give agents new tools (stock search, voices). Every file is checked against
the registry's hashes before anything is installed; API keys go to the system keychain; an integration's tools run in
a chat only after you allow them on an Allow card that shows the call; and they can be given to Claude Code, Codex and
Cursor with no secret in their configuration. The same is available as `ove integrations`. See docs/integrations.md.
