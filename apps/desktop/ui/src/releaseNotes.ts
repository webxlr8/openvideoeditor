// What's new in this release, shown by Home → Changelog. Mirrors the highlights and known limitations in
// docs/releases/0.1.0-alpha.3.md: change both together.

export interface ReleaseHighlight {
  title: string;
  text: string;
}

export interface ReleaseNotes {
  /** The name testers see. */
  name: string;
  tag: string;
  intro: string;
  highlights: ReleaseHighlight[];
  privacy: string[];
  limitations: ReleaseHighlight[];
}

export const RELEASE_NOTES: ReleaseNotes = {
  name: "OpenVideoEditor 0.1.0 alpha 3",
  tag: "v0.1.0-alpha.3",
  intro:
    "An alpha for invited testers, for Windows and macOS (Apple silicon). Expect rough edges. Your project is saved as a new revision after every edit, but keep copies of anything you can't lose.",
  highlights: [
    {
      title: "New since alpha 2: Claude and Codex start faster",
      text: "The chat runs the Claude Code or Codex you already have, with a much smaller one-time download. It says that Claude is signed out before anything is downloaded, and can use the Claude sign-in from Orca with one click. When a start is slow it says where to look, and Settings → Assistant lets you choose who answers.",
    },
    {
      title: "Assistant",
      text: "Mention media, clips or the marked range with @, and it edits them without reading the whole timeline first. Panels hand it prepared requests you edit before sending, / picks a skill or template, and its reasoning shows in a collapsible block.",
    },
    {
      title: "Your own assistant in the chat",
      text: "If Claude Code or Codex is installed, the chat uses it from the start, on your own plan and with no API key (a chat that already has an API key keeps using it); other supported assistants can be chosen in the chat. It says when you need to sign in first, and shows the progress of the one-time connector download. It sees and edits only the open project, through the app's tools; it gets no files, no terminal and no other projects, and anything else it asks for is refused and shown in the chat. Each turn shows what changed and can be undone.",
    },
    {
      title: "Agents at work",
      text: "While the assistant or an external agent works, the timeline shows what it reads and changes, with the agent's name. History groups changes by agent and can undo one agent's changes.",
    },
    {
      title: "Editing",
      text: "Linked audio and video; ripple, roll, slip and slide; markers, keyframe lanes and named versions; transcript editing that removes words and dead air; sync and beats.",
    },
    {
      title: "Audio",
      text: "Volume keyframes, waveforms, meters, scrubbing, ducking under dialogue and loudness presets.",
    },
    {
      title: "Export",
      text: "HEVC, ProRes, DNxHR, VP9 and WAV besides H.264; a queue that survives a restart; save a range as media.",
    },
    {
      title: "Viewer and GPU",
      text: "Compositing on the GPU with chroma key and scopes; select, move, scale, rotate and crop in the viewer, with guides and full screen.",
    },
    {
      title: "Windows",
      text: "Faster timeline text, the GPU opened only when video is shown, a software fallback when the GPU declines a video, and AV1 on the hardware path.",
    },
    {
      title: "macOS",
      text: "The first Mac build (Apple silicon, macOS 14 or later): VideoToolbox decoding, Apple's H.264, HEVC and ProRes encoders, transcription on the GPU, and the menu bar when the window is closed.",
    },
    {
      title: "Settings",
      text: "Choose another library folder, and add the ove command line to PATH. Language, shortcuts and clip colours are kept in one preferences file.",
    },
    {
      title: "Shortcuts",
      text: "The Default keymap changed four keys: B splits at the playhead (the blade is C), S turns snapping on and off, M mutes the selection (Alt+M adds a marker) and Ctrl+D or Cmd+D duplicates. Keep my old keys restores them. Settings → Shortcuts has five presets, search, conflict checks, import and export.",
    },
    {
      title: "Easier and steadier",
      text: "The editor fits small windows; dialogs answer Escape and keep Tab inside; Export defaults to the whole timeline; removing a saved key asks first. A stuck encoder fails the export with a message instead of holding it.",
    },
  ],
  privacy: [
    "No account, no sign-in, no telemetry. Media never leaves your computer.",
    "The assistant you choose sends the timeline as text, your chat, what you mention and tool results to its provider: Anthropic for the built-in assistant, or the provider of an assistant installed on your computer (Anthropic for Claude Code, OpenAI for Codex), under your own plan with it. When it looks at the picture that includes still frames of the timeline; a picture you mention is attached, downscaled, for the built-in assistant only. It never sends your media files themselves.",
    "Generation sends your prompt and any reference image to the provider you pick, after you approve the price. Keys are kept in the system keychain.",
  ],
  limitations: [
    {
      title: "Memory",
      text: "Over our 250 MB target: with a project and one clip open the app uses about 500 MB (about 700 MB for 4K60), plus about 350 MB for WebView2. Machines with 8 GB of RAM may slow down. We fix this before the public alpha.",
    },
    {
      title: "Not in this build",
      text: "Semantic media search, DirectML, SVT-AV1 and the remote model catalog.",
    },
    {
      title: "Chat through an installed assistant",
      text: "Claude and Codex need Node.js: the app downloads their connector from npm with npx the first time. You sign in to the assistant in its own terminal, not in the app. It cannot import or export files or spend money for you; you do those in the app. With an API key in your environment (ANTHROPIC_API_KEY, OPENAI_API_KEY) the assistant bills that key, and the chat says so. For Claude the app turns off its own tools, settings files, hooks and your other MCP servers in the chat; other assistants follow their own settings, and a tool those settings let run without asking is not stopped by the app.",
    },
    {
      title: "Export",
      text: "H.264 uses Windows' Media Foundation encoder (hardware when available) and Apple's encoder on macOS. OpenH264 is not included. On a Mac with an integrated GPU a four-layer 4K timeline exports at about 0.8x real time.",
    },
    {
      title: "Not measured yet",
      text: "Playback speed on the reference machines, transcript accuracy, and AI generation with live provider keys.",
    },
    {
      title: "Unsigned",
      text: "Neither build is signed: SmartScreen warns on Windows, and on macOS you open the app once from System Settings → Privacy & Security. There is no in-place update.",
    },
  ],
};
