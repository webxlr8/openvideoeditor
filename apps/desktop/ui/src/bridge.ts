// The UI's only door to the native core. Inside the app this is the generated bindings; in a
// plain browser (UI development, Playwright, unit tests) a mock with the same types stands in.

import { convertFileSrc } from "@tauri-apps/api/core";
import * as generated from "./bindings";
// The effects/transitions/layouts catalogue, written from the core by `export-bindings`.
import fxCatalogJson from "./fx-catalog.json?raw";
import { fire } from "./notify";
import type {
  ActivityUsageView_Serialize,
  ShotOptions_Deserialize as ShotOptions,
  AgentActivity_Serialize,
  MentionChip,
  MentionInput,
  AgentConnect,
  ClaudeSignIn,
  VersionChange,
  VersionView_Serialize,
  AgentInfo_Serialize,
  CliStatus_Serialize,
  LibraryChoice_Serialize,
  AgentLimits_Deserialize,
  AgentLimits_Serialize,
  AgentStatus_Serialize,
  AgentUiEvent_Serialize,
  HistoryRow_Serialize,
  SpendView,
  TasksView_Serialize,
  AppError,
  AutoCaptionRequest_Deserialize,
  ChatItem_Serialize,
  FeedbackDraft_Serialize,
  AppInfo_Serialize,
  AudioMeter,
  DenoiseStatus_Serialize as DenoiseStatus,
  DuckRequest,
  SyncRequest,
  Diagnostics_Serialize,
  MediaInfo_Serialize,
  PlaybackState,
  TransportCommand,
  ItemView_Serialize,
  ProjectSummary_Serialize,
  ProjectView_Serialize,
  MediaIndexStatus,
  ViewerBackend,
  ViewerPreview,
  ViewerRect,
  ExportCheck_Serialize as ExportCheck,
  ExportForm_Serialize as ExportForm,
  ExportForm_Deserialize,
  PackageForm,
  ExportJobView_Serialize as ExportJobView,
  ExportOptions_Serialize as ExportOptions,
  ExportPresetView_Serialize as ExportPresetView,
  Preferences_Serialize,
  PreferencesPatch_Deserialize,
  WebStorageValues_Deserialize,
} from "./bindings";
import { applyPatch, migrateWeb, MOCK_DEFAULT_PREFERENCES } from "./prefs/mockPrefs";
import {
  type OnboardingChange,
  type OnboardingState,
  SETTLED,
  applyChange,
} from "./onboarding/state";
import {
  MOCK_FONTS,
  MOCK_TEMPLATES,
  mockCheck,
  mockFontPreview,
  mockThumbnail,
} from "./motionMock";
import { type MockSkills, createSkillsMock, initialSkills } from "./skills/skillsMock";
import { type MockConnectors, createConnectorsMock, initialConnectors } from "./agents/connectorsMock";
import { mockGeometry, mockPick } from "./overlay/overlayMock";
import { PLAYBACK_RATES } from "./overlay/rates";

export type Commands = typeof generated.commands;
export type Events = typeof generated.events;
type Ok<T> = { status: "ok"; data: T };
type Err = { status: "error"; error: AppError };
export type Result<T> = Ok<T> | Err;

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/** URL of the latest streamed viewer frame (candidate 3 presenter). */
export function frameUrl(): string {
  return convertFileSrc("latest", "ove-frame");
}

/** URL of a media file's skim sheet, served from the open project's cache by the `ove-skim` protocol. */
export function skimUrl(contentId: string): string {
  return isTauri()
    ? convertFileSrc(`${contentId}.jpg`, "ove-skim")
    : `ove-skim://localhost/${contentId}.jpg`;
}

// ---------------------------------------------------------------------------------------------
// Browser mock

export interface MockControl {
  /** The simulated compositing backend (Settings → Rendering, the diagnostics overlay). */
  compositing?: {
    gpuEnabled: boolean;
    backend: string;
    adapter: string | null;
    reason: string;
  };
  /** Crash reports the native side would list. */
  crashReports?: { path: string; at: number; summary: string; seen: boolean }[];
  /** The feedback page a build may set (`OVE_FEEDBACK_URL`); none by default. */
  feedbackUrl?: string | null;
  /** Frame rate of projects the mock creates (30 unless a test sets one). */
  fps?: number;
  /** Holds the simulated export worker: queued exports stay queued until it is released. */
  exportHold?: boolean;
  /** How long a simulated generation job takes (ms). */
  generationMs?: number;
  rects: ViewerRect[];
  lastRect: ViewerRect | null;
  calls: string[];
  /** Simulates the native side routing paths to the window. */
  routePaths(paths: string[]): void;
  /** Simulates the engine sending a batch of level-meter readings. */
  meter(batch: AudioMeter): void;
  /** A project opened from outside the window (an agent or the command line, through the control link). */
  remoteOpen(name: string): void;
  /** Simulates an agent's edit of one item field through the app, recorded with its actor (History groups by it). */
  agentEdit(
    actor: { kind: string; session: string; client?: string | null; name: string },
    id: string,
    field: string,
    value: unknown,
  ): void;
  /** Simulates the person changing one item field (recorded so an agent undo can find the conflict). */
  personEdit(id: string, field: string, value: unknown): void;
  /** Simulates the app showing what an agent reads or changes (`agentActivity`). */
  activity(ev: Pick<AgentActivity_Serialize, "actor" | "name" | "kind" | "ids"> & Partial<AgentActivity_Serialize>): void;
  /** The simulated assistant: whether a key is stored, how long each streamed step takes, whether the key check
   * fails, and what each turn costs. */
  agent: {
    hasKey: boolean;
    stepMs: number;
    ask: boolean;
    keyWorks?: boolean;
    /** The key comes from the `ANTHROPIC_API_KEY` environment variable, not the credential store. */
    keyFromEnv?: boolean;
    /** The installed agent does not start: its next turns end with this message and nothing done. */
    startError?: string;
    /** The installed agent's last start failed because it needs its person to sign in. */
    needsSignIn?: boolean;
    /** Whether the onboarding's assistant was chosen on purpose (the native `assistantChosen`). Unset: whatever a test
     * puts in `onboarding.assistant` counts as chosen. `false`: nobody chose, so the chat uses Claude, else Codex,
     * when installed (`assistant::effective_assistant`). */
    assistantChosen?: boolean;
    /** What the agent's own status command says about signing in (`agentSignIn`); unset: it cannot tell. */
    signedIn?: boolean | null;
    /** Claude sign-ins other apps keep (`claudeSignIns`); one chosen in the preferences counts as signed in. */
    claudeSignIns?: ClaudeSignIn[];
    /** Installed agents whose npm connector is not downloaded yet: their next turn (or `prepareAgent`) downloads it
     * first, with progress, and takes it off this list. */
    connectorMissing?: string[];
    /** Node.js (npx) is not on this computer: Claude's and Codex's chats cannot start (`needsNode`). */
    noNode?: boolean;
    turnCost?: number;
    /** The mentions of the last message sent. */
    sent?: MentionInput[];
    /** Reasoning each turn streams before it answers (none when unset), and how many tokens per step. */
    reasoning?: string;
    reasoningPerStep?: number;
  };
  /** Simulated speech models: which are on disk, and how long each progress step takes. */
  captions: { installed: string[]; stepMs: number };
  /** The simulated inference runtime (Settings → Storage): installed or not, and the time per download step. */
  runtime: { installed: boolean; stepMs: number };
  /** The Transcript panel's stand-in: timeline words (as `get_transcript` gives them) and dead-air ranges. */
  transcript: { words: MockWord[]; pauses: { start: number; end: number }[] };
  /** The Speakers section's stand-in: whether the speaker model is installed, and what `identify_speakers` finds
   * (speakers, and per media the ranges `[start, end, speaker]` in source seconds). */
  /** The speech clean-up bake of every item with a denoise amount (the Inspector's chip); `retryDenoise` sets it
   * to waiting. */
  denoise: DenoiseStatus;
  speakers: {
    modelInstalled: boolean;
    found: { speakers: { id: string; name: string; color: string }[]; media: Record<string, [number, number, string][]> };
  };
  /** Ids of the supported agents that are "installed on this computer" (none unless a test says so). */
  localAgents: string[];
  /** Reports agents drafted (Help → Feedback), newest first. */
  feedbackDrafts: FeedbackDraft_Serialize[];
  /** Settings → Generation: the most one agent session may spend (USD). */
  spendCap: number;
  /** The open project's generation budget (USD); unset: none (extend-ai-generation-actions D5). */
  projectBudget?: number | null;
  /** What a simulated agent session has spent, and the answers given to its price cards. */
  spend: { spentUsd: number; answers: Record<string, boolean>; refused: string[] };
  /** Simulates an agent asking to spend (the control method `confirm_spend`): over the cap it is refused without a
   * card, as the native session does; otherwise a price card shows. */
  requestSpend(card: { quoteId: string; estimateUsd: number; text?: string }): void;
  /** The background tasks the status bar shows; `setTasks` replaces them and sends `tasksChanged`. */
  tasks: TasksView_Serialize;
  setTasks(view: TasksView_Serialize): void;
  /** Settings → Storage rows of derived data (bytes in the open project and across the library). */
  storage: { kind: string; label: string; projectBytes: number; totalBytes: number }[];
  /** The media panel (add-semantic-media-search): the `search_media` result the mock returns for any query, and the
   * index state the pill shows. */
  mediaSearch: { result: Record<string, unknown>; status: MediaIndexStatus };
  /** The last edit-planner request (what a drop on the timeline asked for). */
  lastPlan?: Record<string, unknown>;
  /** What the folder dialog for the library answers (`null`: cancelled). */
  libraryFolderAnswer?: string | null;
  /** Onboarding state as the native side would keep it. Onboarding is over by default (the welcome would cover
   * every other test); a test of the first run puts `FIRST_RUN` here before rendering. */
  onboarding: OnboardingState;
  /** Settings → Skills: the skill store, the community catalog and the agents skills export to. */
  skills: MockSkills;
  /** Settings → Agents: the desktop clients (Claude Desktop, Cursor) and what Connect does there. */
  connectors: MockConnectors;
  /** The preferences file as the native side keeps it (`preferences.json`). */
  preferences: Preferences_Serialize;
  /** Set to simulate an unreadable preferences file: where its copy was kept; read once. */
  preferencesRecovered?: string | null;
  /** Agent access paused (background mode). */
  agentPaused?: boolean;
  /** What Settings → Activity and usage shows. */
  activityUsage?: ActivityUsageView_Serialize;
  /** The app version appInfo reports (default "dev": no what's-new slides). */
  appVersion?: string;
  /** Feedback reports the person saved (report text and screenshot options). */
  savedFeedback?: { report: string; screenshot: ShotOptions | null }[];
  /** What the import dialog picks (default: one 16:9 sample clip). */
  importDialogPaths?: string[];
  /** Whether an onboarding file exists (an older install) when the old web-storage keys are moved in. */
  olderInstall?: boolean;
  /** What the window last sent the native app menu (macOS menu bar): accelerators and the system language. */
  appMenu?: { accelerators: Record<string, string>; systemLanguage: string | null };
  /** Keymap files: the text the save dialog wrote, what the open dialog answers (`null`: cancelled), and
   * `saveAnswer: null` to cancel the save dialog. */
  keymapFiles?: { saved?: string; open?: string | null; saveAnswer?: null };
  /** Simulates a click on a native app menu item (macOS). */
  menuClick(action: string): void;
  /** Simulates another window changing preferences: the file changes and `preferencesChanged` goes out. */
  otherWindowPrefs(patch: PreferencesPatch_Deserialize): void;
}

declare global {
  interface Window {
    __oveMock?: MockControl;
  }
}

/** A 1×1 grey PNG: the mock's two-up frames. */
const MOCK_FRAME =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg==";

const CAPTION_MODELS: [string, string, number][] = [
  ["tiny", "Fast", 77],
  ["base", "Balanced", 147],
  ["small", "Accurate", 487],
];

/** Exact sizes of the speech model files, as the model store pins them. */
const MODEL_BYTES: Record<string, number> = {
  tiny: 77_691_713,
  base: 147_951_465,
  small: 487_601_967,
};

const MOCK_TRANSCRIPT = [
  "Welcome back to the channel",
  "Today we cut a whole video",
  "with captions made offline",
];

// The style list as the core reports it (a subset of fields is enough for the UI).
const MOCK_CAPTION_PRESETS = (
  [
    [
      "landmark",
      "Landmark",
      "display",
      118,
      400,
      "#ffffff",
      "color",
      "#f2c14e",
      "center",
      "stacked",
      true,
    ],
    [
      "margin-type",
      "Margin Type",
      "sans",
      108,
      700,
      "#f4f1ea",
      "color",
      "#ff6b5a",
      "center",
      "stacked",
      false,
    ],
    [
      "poster-stack",
      "Poster Stack",
      "condensed",
      104,
      800,
      "#ffffff",
      "color",
      "#ffe14d",
      "center",
      "stacked",
      true,
    ],
    [
      "soft-script",
      "Soft Script",
      "script",
      112,
      700,
      "#fff7f0",
      "color",
      "#ffb3c7",
      "center",
      "stacked",
      false,
    ],
    [
      "chrome-italic",
      "Chrome Italic",
      "display",
      116,
      900,
      "#e6ebf2",
      "color",
      "#9ad7ff",
      "center",
      "stacked",
      true,
    ],
    [
      "scrapbook-cutout",
      "Scrapbook Cutout",
      "display",
      106,
      900,
      "#111111",
      "box",
      "#ff5a4e",
      "center",
      "stacked",
      true,
    ],
    [
      "marker-circle",
      "Marker Circle",
      "sans",
      118,
      700,
      "#ffffff",
      "ring",
      "#ff3b30",
      "center",
      "stacked",
      false,
    ],
    [
      "neo-brutal",
      "Neo Brutal",
      "condensed",
      108,
      400,
      "#111111",
      "color",
      "#ff3d7f",
      "center",
      "stacked",
      true,
    ],
    [
      "hero-world-wall",
      "Hero Wall",
      "display",
      104,
      400,
      "#ffffff",
      "color",
      "#7cf2c8",
      "center",
      "stacked",
      true,
    ],
    [
      "Cascade",
      "Cascade",
      "sans",
      50,
      500,
      "#ffffff",
      "color",
      "#a5b4ff",
      "center",
      "reveal",
      false,
    ],
    [
      "rapid-reveal",
      "Rapid Reveal",
      "condensed",
      96,
      800,
      "#ffffff",
      "color",
      "#ffd400",
      "center",
      "reveal",
      true,
    ],
    [
      "stacked-emphasis",
      "Stacked Emphasis",
      "sans",
      56,
      700,
      "#ffffff",
      "color",
      "#4fd1c5",
      "center",
      "stacked",
      false,
    ],
    [
      "word-pop",
      "Word Pop",
      "sans",
      88,
      600,
      "#ffffff",
      "color",
      "#3cff7a",
      "center",
      "word-pop",
      false,
    ],
    [
      "pulse-cut",
      "Pulse Cut",
      "condensed",
      62,
      850,
      "#ffffff",
      "box",
      "#ff2d55",
      "bottom",
      "pulse",
      true,
    ],
    [
      "beast-mode",
      "Beast Mode",
      "display",
      72,
      400,
      "#fffae6",
      "color",
      "#39ff14",
      "center",
      "word-pop",
      true,
    ],
    [
      "butter-serif",
      "Butter Serif",
      "serif",
      52,
      400,
      "#fff4d6",
      "color",
      "#ffd166",
      "bottom",
      "word",
      false,
    ],
    [
      "minimal-modern",
      "Minimal Modern",
      "sans",
      46,
      300,
      "#ffffff",
      "underline",
      "#ffffff",
      "bottom",
      "word",
      false,
    ],
    [
      "spotlight",
      "Spotlight",
      "sans",
      60,
      700,
      "#ffffff",
      "box",
      "#ffffff",
      "center",
      "spotlight",
      false,
    ],
    [
      "classic",
      "Classic",
      "sans",
      40,
      500,
      "#ffffff",
      "none",
      null,
      "bottom",
      "word",
      false,
    ],
    [
      "subtitle",
      "Subtitle",
      "sans",
      40,
      500,
      "#fff6c4",
      "none",
      null,
      "bottom",
      "word",
      false,
    ],
    [
      "bold",
      "Bold",
      "sans",
      60,
      800,
      "#ffffff",
      "color",
      "#ffd400",
      "bottom",
      "word",
      false,
    ],
  ] as [
    string,
    string,
    string,
    number,
    number,
    string,
    string,
    string | null,
    string,
    string,
    boolean,
  ][]
).map(
  ([
    id,
    label,
    family,
    fontSize,
    fontWeight,
    textColor,
    kind,
    color,
    position,
    animation,
    uppercase,
  ]) => ({
    id,
    label,
    family,
    fontSize,
    fontWeight,
    textColor,
    highlightColor: color,
    mark: {
      kind,
      color: color ?? undefined,
      text:
        kind === "box"
          ? color === "#ffffff"
            ? "#111111"
            : "#ffffff"
          : undefined,
    },
    position,
    align: id === "margin-type" ? "left" : "center",
    uppercase,
    lowercase: id === "margin-type",
    letterSpacing: 0,
    animation,
    revealMs: 160,
    stroke: [
      "bold",
      "word-pop",
      "beast-mode",
      "subtitle",
      "rapid-reveal",
    ].includes(id)
      ? { color: "#111111", width: 0.08 }
      : null,
    shadow: { color: "#000000a0", x: 0, y: 0.05 },
    panel:
      id === "classic"
        ? { color: "#000000a0", perWord: false, radius: 0.18 }
        : id === "neo-brutal"
          ? { color: "#ffe600", perWord: false, radius: 0 }
          : id === "scrapbook-cutout"
            ? { color: "#fff3d6", perWord: true, radius: 0.04 }
            : null,
    composition:
      animation === "stacked" && id !== "stacked-emphasis"
        ? "behind-subject"
        : "front",
  }),
);

type Listener = (event: { payload: unknown }) => void;

/** A word of the mock transcript (the shape `get_transcript` returns). */
export type MockWord = {
  id: string;
  text: string;
  start: number;
  end: number;
  clipId: string;
  mediaId: string;
  sourceStart: number;
  sourceEnd: number;
  filler: boolean;
  contextFiller: boolean;
};

/** Case, accents and punctuation folded away, as transcript search does. */
export const foldWord = (w: string) =>
  w.normalize("NFD").replace(/\p{M}/gu, "").replace(/[^\p{L}\p{N}]/gu, "").toLowerCase();

function createMock(): {
  commands: Commands;
  events: Events;
  control: MockControl;
} {
  const listeners = new Map<string, Set<Listener>>();
  const emit = (name: string, payload: unknown) =>
    listeners.get(name)?.forEach((cb) => cb({ payload }));
  const ok = <T>(data: T): Promise<Ok<T>> =>
    Promise.resolve({ status: "ok", data });
  const fail = (code: AppError["code"], message: string): Promise<Err> =>
    Promise.resolve({ status: "error", error: { code, message } });

  const state: PlaybackState = {
    hasMedia: false,
    frame: 0,
    totalFrames: 0,
    frameRate: 30,
    playing: false,
    speed: 0,
    looping: false,
    volume: 1,
    muted: false,
    audioAvailable: false,
    rate: 1,
  };
  let timer: ReturnType<typeof setInterval> | null = null;
  const last = () => Math.max(0, state.totalFrames - 1);
  const changed = () => emit("playback-changed", { ...state });
  const setSpeed = (s: number) => {
    state.speed = s;
    state.playing = s !== 0;
    if (timer) clearInterval(timer);
    timer = null;
    if (state.playing) {
      timer = setInterval(
        () => {
          const dir = Math.sign(state.speed ?? 0);
          const next = state.frame + dir;
          if (next < 0 || next > last()) {
            if (state.looping) state.frame = dir > 0 ? 0 : last();
            else setSpeed(0);
          } else state.frame = next;
          changed();
        },
        1000 / ((state.frameRate ?? 30) * Math.abs(state.speed ?? 1) * (state.rate ?? 1)),
      );
    }
  };
  const apply = (c: TransportCommand) => {
    if (c.kind === "setRate") {
      if (PLAYBACK_RATES.includes(c.rate ?? 1)) state.rate = c.rate ?? 1;
      if (state.playing) setSpeed(state.speed ?? 1);
      return;
    }
    if (!state.hasMedia) {
      if (c.kind === "setLoop") state.looping = c.enabled;
      return;
    }
    switch (c.kind) {
      case "play":
        if (state.frame >= last() && !state.looping) state.frame = 0;
        setSpeed(1);
        break;
      case "pause":
        setSpeed(0);
        break;
      case "togglePlay":
        apply({ kind: state.playing ? "pause" : "play" });
        break;
      case "step":
        setSpeed(0);
        state.frame = Math.min(Math.max(0, state.frame + c.frames), last());
        break;
      case "goToStart":
        setSpeed(0);
        state.frame = 0;
        break;
      case "goToEnd":
        setSpeed(0);
        state.frame = last();
        break;
      case "shuttleForward":
        setSpeed((state.speed ?? 0) >= 1 ? 2 : 1);
        break;
      case "shuttleReverse":
        setSpeed((state.speed ?? 0) <= -1 ? -2 : -1);
        break;
      case "seekFrame":
        state.frame = Math.min(c.frame, last());
        break;
      case "setLoop":
        state.looping = c.enabled;
        break;
    }
  };

  // Generation mock state.
  const genKeys = new Set<string>();
  // Price cards waiting for an answer: quote id → estimate.
  const pendingSpend = new Map<string, number>();
  const genJobs: {
    id: string;
    kind: string;
    model: string;
    request: unknown;
    status: string;
    progress: number;
    error: null;
    estimateUsd: number;
    createdAt: number;
    awaiting?: { reasons: string[] } | null;
  }[] = [];
  const genCatalog = () => ({
    models: [
      {
        id: "fal:flux-dev",
        provider: "fal",
        kind: "image",
        label: "FLUX.1 [dev]",
        durations: [],
        maxSeconds: 0,
        aspects: ["16:9", "9:16", "1:1"],
        default: true,
        price: { per: "image", usd: 0.025 },
        priceAsOf: "2026-11-11",
        caps: { maxImages: 1 },
        modes: [{ mode: "text" }, { mode: "references" }],
      },
      {
        id: "fal:kling-2.1",
        provider: "fal",
        kind: "video",
        label: "Kling 2.1",
        durations: [5, 10],
        maxSeconds: 10,
        aspects: ["16:9", "9:16", "1:1"],
        default: true,
        price: { per: "second", usd: 0.056 },
        priceAsOf: "2026-11-11",
        modes: [{ mode: "text" }, { mode: "firstFrame" }],
      },
      {
        id: "fal:kling-2.1-pro",
        provider: "fal",
        kind: "video",
        label: "Kling 2.1 Pro (first and last frame)",
        durations: [5, 10],
        maxSeconds: 10,
        aspects: ["16:9", "9:16", "1:1"],
        default: false,
        price: { per: "second", usd: 0.098 },
        priceAsOf: "2026-12-03",
        actions: ["transition"],
        modes: [{ mode: "firstFrame" }, { mode: "firstLast" }],
      },
      {
        id: "fal:vidu-q1-references",
        provider: "fal",
        kind: "video",
        label: "Vidu Q1 (reference images)",
        durations: [5],
        maxSeconds: 5,
        aspects: ["16:9", "9:16", "1:1"],
        default: false,
        price: { per: "second", usd: 0.08 },
        priceAsOf: "2026-12-03",
        caps: { maxImages: 7 },
        modes: [{ mode: "references" }],
      },
      {
        id: "fal:topaz-upscale",
        provider: "fal",
        kind: "video",
        label: "Topaz video upscale",
        durations: [],
        maxSeconds: 0,
        aspects: [],
        default: false,
        price: { per: "second", usd: 0.08 },
        priceAsOf: "2026-12-03",
        actions: ["upscale"],
        modes: [{ mode: "sourceVideo" }],
      },
      {
        id: "elevenlabs:multilingual-v2",
        provider: "elevenlabs",
        kind: "voice",
        label: "Eleven Multilingual v2",
        durations: [],
        maxSeconds: 0,
        aspects: [],
        default: true,
        price: { per: "kiloChar", usd: 0.3 },
      },
      {
        id: "elevenlabs:music",
        provider: "elevenlabs",
        kind: "music",
        label: "Eleven Music",
        durations: [],
        maxSeconds: 300,
        aspects: [],
        default: true,
        price: { per: "second", usd: 0.01 },
      },
      {
        id: "elevenlabs:sound-effects",
        provider: "elevenlabs",
        kind: "sfx",
        label: "Sound effects",
        durations: [],
        maxSeconds: 30,
        aspects: [],
        default: true,
        price: { per: "second", usd: 0.004 },
      },
    ],
    keys: [
      ["fal", "fal.ai", "https://fal.ai/dashboard/keys", "FAL_KEY"],
      [
        "openai",
        "OpenAI",
        "https://platform.openai.com/api-keys",
        "OPENAI_API_KEY",
      ],
      [
        "elevenlabs",
        "ElevenLabs",
        "https://elevenlabs.io/app/settings/api-keys",
        "ELEVENLABS_API_KEY",
      ],
      ["pexels", "Pexels", "https://www.pexels.com/api/", "PEXELS_API_KEY"],
    ].map(([provider, label, keyUrl, envVar]) => ({
      provider,
      label,
      keyUrl,
      envVar,
      usedFor: {
        fal: "Images and video clips",
        openai: "Images",
        elevenlabs: "Voice-over, voice cloning, music and sound effects",
        pexels: "Free stock photos and video",
      }[provider],
      hasKey: genKeys.has(provider),
      source: genKeys.has(provider) ? "keychain" : null,
    })),
  });
  let catalogSettingsState: generated.ModelCatalogSettings = { refresh: false, url: "", file: "", trustedKeys: [] };
  const catalogView = (): generated.ModelCatalogView => ({
    settings: catalogSettingsState,
    defaultUrl: "",
    releaseKeys: 0,
    models: genCatalog().models.length,
    priceAsOf: "2026-11-11",
    lastCheckMs: 0,
    lastResult: "",
    source: "",
  });
  const control: MockControl = {
    rects: [],
    feedbackDrafts: [],
    spendCap: 5,
    spend: { spentUsd: 0, answers: {}, refused: [] },
    requestSpend(card) {
      if (control.spend.spentUsd + card.estimateUsd > control.spendCap + 1e-9) {
        control.spend.refused.push(card.quoteId);
        return;
      }
      emit("spend-requested", {
        quoteId: card.quoteId,
        text: card.text ?? "An agent asks to spend.",
        estimateUsd: card.estimateUsd,
        client: "stand-in agent",
        prompt: "",
        project: "",
        expiresAt: Date.now() + 600_000,
      });
      pendingSpend.set(card.quoteId, card.estimateUsd);
    },
    lastRect: null,
    calls: [],
    meter(batch) {
      emit("audio-meter", batch);
    },
    routePaths(paths) {
      emit("open-paths-requested", { paths });
    },
    agentEdit(a, id, field, value) {
      const it = project?.items.find((i) => i.id === id) as Record<string, unknown> | undefined;
      const was = it?.[field];
      recording = { kind: a.kind, session: a.session, client: a.client ?? null, name: a.name };
      fire(editProject(`source apply: updated 1`, (p) => {
        const x = p.items.find((i) => i.id === id) as Record<string, unknown> | undefined;
        if (x) x[field] = value;
      }, a.kind));
      recording = null;
      history[history.length - 1].fields = [{ id, field, was }];
    },
    personEdit(id, field, value) {
      const it = project?.items.find((i) => i.id === id) as Record<string, unknown> | undefined;
      const was = it?.[field];
      fire(editProject(`edit ${field}`, (p) => {
        const x = p.items.find((i) => i.id === id) as Record<string, unknown> | undefined;
        if (x) x[field] = value;
      }));
      history[history.length - 1].fields = [{ id, field, was }];
    },
    activity(ev) {
      emit("agent-activity", { removed: [], start: null, end: null, ts: Date.now(), ...ev });
    },
    remoteOpen(name) {
      project = newProject(name);
      library.unshift(project);
      emit("remote-opened", clone(project));
    },
    agent: { hasKey: true, stepMs: 120, ask: false },
    captions: { installed: [], stepMs: 60 },
    runtime: { installed: false, stepMs: 20 },
    transcript: { words: [], pauses: [] },
    speakers: { modelInstalled: true, found: { speakers: [], media: {} } },
    denoise: { state: "ready", progress: null, error: null },
    localAgents: [],
    onboarding: { ...SETTLED },
    preferences: structuredClone(MOCK_DEFAULT_PREFERENCES),
    menuClick(action) {
      emit("menu-action", { action });
    },
    otherWindowPrefs(patch) {
      control.preferences = applyPatch(control.preferences, patch);
      emit("preferences-changed", structuredClone(control.preferences));
    },
    skills: initialSkills(),
    connectors: initialConnectors(),
    mediaSearch: {
      result: { moments: [], spoken: [], timelines: [], files: [], index: { visual: "ready", indexed: 0, total: 0 } },
      status: {
        available: true,
        modelInstalled: true,
        downloadBytes: 0,
        modelName: "SigLIP 2 base (patch 16, 256 px)",
        licence: "Apache-2.0",
        host: "huggingface.co",
        indexed: 0,
        total: 0,
        running: 0,
      },
    },
    tasks: { tasks: [], paused: [], runAnyway: [] },
    setTasks(view) {
      control.tasks = view;
      emit("tasks-changed", structuredClone(view));
    },
    storage: [
      { kind: "thumbnails", label: "Thumbnails", projectBytes: 120_000, totalBytes: 480_000 },
      { kind: "skim", label: "Skim sheets", projectBytes: 2_400_000, totalBytes: 9_000_000 },
      { kind: "proxies", label: "Proxies", projectBytes: 0, totalBytes: 0 },
      { kind: "transcripts", label: "Transcripts", projectBytes: 56_000, totalBytes: 56_000 },
      { kind: "waveforms", label: "Audio peak cache", projectBytes: 310_000, totalBytes: 1_200_000 },
    ],
  };
  const track = (name: string) => control.calls.push(name);
  const storageView = () => ({
    project: project?.name ?? null,
    rows: control.storage.map((r) => ({ ...r, projectBytes: project ? r.projectBytes : 0 })),
    useProxies: project?.useProxies === true,
  });

  const media = (path: string): MediaInfo_Serialize => ({
    path,
    name: path.split(/[\\/]/).pop() ?? path,
    durationSeconds: 60,
    width: 1920,
    height: 1080,
    frameRate: 30,
    totalFrames: 1800,
    videoCodec: "test pattern",
    audioLayout: null,
    placeholder: true,
  });
  const backend: ViewerBackend = "stream";

  // In-memory project store: one revision per edit, snapshot-based undo/redo, and a history of revisions with the
  // project as it was before each.
  const library: ProjectView_Serialize[] = [];
  let project: ProjectView_Serialize | null = null;
  let undoStack: ProjectView_Serialize[] = [];
  let redoStack: ProjectView_Serialize[] = [];
  // Named versions per project bundle, with the project as it was when saved.
  const versionStore: Record<string, (VersionView_Serialize & { snapshot: ProjectView_Serialize })[]> = {};
  const versionViews = (): VersionView_Serialize[] =>
    (project ? (versionStore[project.bundle] ?? []) : []).map(({ snapshot: _s, ...v }) => v).reverse();
  let history: {
    row: HistoryRow_Serialize;
    before: ProjectView_Serialize | null;
    /** Item fields the change set (agent edits and simulated person edits), with their earlier values. */
    fields?: { id: string; field: string; was: unknown }[];
  }[] = [];
  // The actor of the change being recorded (simulated agent edits).
  let recording: { kind: string; session: string; client: string | null; name: string } | null = null;
  let seq = 0;
  const WHO: Record<string, string> = {
    gui: "You",
    agent: "Assistant",
    cli: "Command line",
    mcp: "MCP",
    undo: "You",
    redo: "You",
    restore: "You",
  };
  const record = (
    summary: string,
    source: string,
    before: ProjectView_Serialize | null,
  ) =>
    history.push({
      row: {
        rev: project?.rev ?? 0,
        time: Date.now(),
        source,
        who: summary.startsWith("new project from template")
          ? "Template"
          : summary.startsWith("generate")
            ? "Generation"
            : (WHO[source] ?? "You"),
        summary,
        canRestore: before !== null,
        client: recording?.client ?? null,
        actorKind: recording?.kind ?? null,
        session: recording?.session ?? null,
        turn: null,
        actorName: recording?.name ?? null,
      },
      before,
    });
  const clone = (p: ProjectView_Serialize) =>
    JSON.parse(JSON.stringify(p)) as ProjectView_Serialize;
  const withFlags = (p: ProjectView_Serialize): ProjectView_Serialize => ({
    ...p,
    canUndo: undoStack.length > 0,
    canRedo: redoStack.length > 0,
    durationSeconds: Math.max(0, ...p.items.map((i) => i.end ?? 0)),
  });
  // The timeline viewer follows edits, as the engine's timeline session does.
  let timelineOpen = false;
  const projectFps = () => project?.fps ?? 30;
  const timelineFrames = () =>
    Math.max(1, Math.ceil((project?.durationSeconds ?? 0) * projectFps()));
  const publish = () => {
    if (!project)
      return ok<ProjectView_Serialize>(
        null as unknown as ProjectView_Serialize,
      );
    project = withFlags(project);
    if (timelineOpen) {
      state.totalFrames = timelineFrames();
      state.frame = Math.min(state.frame, last());
      changed();
    }
    const i = library.findIndex((x) => x.bundle === project!.bundle);
    if (i >= 0) library[i] = project;
    emit("project-changed", clone(project));
    return ok(clone(project));
  };
  const editProject = (
    summary: string,
    f: (p: ProjectView_Serialize) => void,
    source = "gui",
  ) => {
    if (!project) return fail("invalid_argument", "No project is open.");
    const before = clone(project);
    undoStack.push(before);
    redoStack = [];
    f(project);
    project.rev = (project.rev ?? 0) + 1;
    project.undoSummary = summary;
    record(summary, source, before);
    return publish();
  };
  const newProject = (name: string): ProjectView_Serialize => ({
    id: `p_${++seq}`,
    name,
    bundle: `/mock/library/${name}.ove`,
    rev: Date.now(),
    aspectRatio: "16:9",
    fps: control.fps ?? 30,
    durationSeconds: 0,
    canUndo: false,
    canRedo: false,
    undoSummary: null,
    tracks: [
      ["t_text", "Text", "video"],
      ["t_captions", "Captions", "caption"],
      ["t_overlay", "Overlay", "video"],
      ["t_main", "Main", "video"],
      ["t_audio", "Audio", "audio"],
    ].map(([id, name, kind]) => ({
      id,
      name,
      kind,
      locked: false,
      visible: true,
      muted: false,
      syncLock: true,
    })),
    items: [],
    media: [],
  });
  // Like the real import: unreadable files are skipped and reported through `appErrorRaised`.
  const importPaths = (all: string[]) => {
    const playable =
      /\.(mp4|m4v|mov|mxf|mkv|webm|m4a|wav|caf|opus|ogg|aac|png|jpe?g|webp)$/i;
    const paths = all.filter((p) => playable.test(p));
    const skipped = all.filter((p) => !playable.test(p));
    if (skipped.length > 0)
      emit("app-error-raised", {
        code: "unsupported",
        message: skipped
          .map(
            (p) =>
              `“${p.split(/[\\/]/).pop()}” can't be opened: this file type is not supported.`,
          )
          .join(" "),
      });
    if (paths.length === 0) return publish();
    return importValid(paths);
  };
  const importValid = (paths: string[]) =>
    editProject(
      `import ${paths.length} file${paths.length === 1 ? "" : "s"}`,
      (p) => {
        for (const path of paths) {
          const n = ++seq;
          const name = path.split(/[\\/]/).pop() ?? path;
          const audio = /\.(m4a|wav|caf|opus|ogg|aac)$/i.test(path);
          const track = audio ? "t_audio" : "t_main";
          const end = Math.max(
            0,
            ...p.items
              .filter((i) => i.trackId === track)
              .map((i) => i.end ?? 0),
          );
          p.media.push({
            id: `m${n}`,
            name,
            path,
            kind: audio ? "audio" : /\.(png|jpe?g|webp)$/i.test(path) ? "image" : "video",
            durationSeconds: 60,
            // A file named "vertical…" is a 9:16 phone clip (the aspect-mismatch tests).
            width: audio ? null : /vertical/i.test(name) ? 1080 : 1920,
            height: audio ? null : /vertical/i.test(name) ? 1920 : 1080,
            status: "online",
            thumbnail: null,
            skim: null,
            // Files named with "TC" stand for media that carries a start timecode.
            ...(/\btc\b/i.test(name) ? { timecode: "10:00:00:00" } : {}),
            folder: null,
            tags: [],
            subclips: [],
          });
          p.items.push(
            fromDetail({
              id: `i${n}`,
              trackId: track,
              type: audio ? "audio" : "video",
              name,
              startTime: end,
              endTime: end + 60,
              mediaItemId: `m${n}`,
            }),
          );
        }
      },
    );
  const findItem = (id: string): ItemView_Serialize | undefined =>
    project?.items.find((i) => i.id === id);

  // Full item fields (document names) ride along on each mock item, as the real core keeps them in the document.
  type Fields = Record<string, unknown>;
  type MockItem = ItemView_Serialize & { fields: Fields };
  const HEAD = [
    "id",
    "trackId",
    "type",
    "startTime",
    "endTime",
    "name",
    "trimStart",
    "mediaItemId",
    "pending",
  ];
  const n = (v: unknown, d = 0) => (typeof v === "number" ? v : d);
  /** The audio view of a video or audio item, from its document fields (as the core builds it). */
  const mockAudio = (kind: string, f: Fields): ItemView_Serialize["audio"] => {
    if (kind !== "video" && kind !== "audio") return undefined;
    const track = ((f.keyframeTracks as Fields[] | undefined) ?? []).find((t) => t.property === "volume");
    const keys = ((track?.keyframes as Fields[] | undefined) ?? [])
      .map((k) => ({ time: n(k.time), value: n(k.value) }))
      .sort((a, b) => a.time - b.time);
    return {
      volume: n(f.volume, 100),
      reverse: f.playbackDirection === "reverse",
      fadeIn: n((f.audioFadeIn as Fields | undefined)?.duration),
      fadeOut: n((f.audioFadeOut as Fields | undefined)?.duration),
      volumeKeys: keys,
      volumeEasing: typeof track?.easing === "string" ? track.easing : "linear",
    };
  };
  /** The keyframe lanes' view of an item: its keyframe tracks other than volume (as the core builds it). */
  const mockKeyframes = (f: Fields): ItemView_Serialize["keyframes"] => {
    const tracks = ((f.keyframeTracks as Fields[] | undefined) ?? []).filter((t) => t.property !== "volume");
    if (!tracks.length) return undefined;
    return tracks.map((t) => ({
      property: String(t.property),
      easing: typeof t.easing === "string" ? t.easing : "linear",
      keys: ((t.keyframes as Fields[] | undefined) ?? [])
        .map((k) => ({ time: n(k.time), value: n(k.value), easing: typeof k.easing === "string" ? k.easing : null }))
        .sort((a, b) => a.time - b.time),
    }));
  };
  const refresh = (i: MockItem) => {
    const f = i.fields;
    const tr = (k: string) => n((f[k] as Fields | undefined)?.duration);
    i.hidden = f.hidden === true;
    i.muted = f.muted === true;
    i.text =
      typeof f.textContent === "string"
        ? f.textContent
        : typeof f.captionText === "string"
          ? f.captionText
          : null;
    i.transitionIn = tr("transitionIn");
    i.transitionOut = tr("transitionOut");
    i.speed = n(f.playbackSpeed, 1);
    i.audio = mockAudio(i.kind, f);
    i.keyframes = mockKeyframes(f);
    return i;
  };
  function fromDetail(d: Fields): MockItem {
    const fields: Fields = {};
    for (const [k, v] of Object.entries(d))
      if (!HEAD.includes(k)) fields[k] = v;
    return refresh({
      id: typeof d.id === "string" ? d.id : `i${++seq}`,
      trackId: String(d.trackId),
      kind: String(d.type),
      name: String(d.name ?? d.textContent ?? d.type),
      start: n(d.startTime),
      end: n(d.endTime),
      trimStart: n(d.trimStart),
      mediaId: typeof d.mediaItemId === "string" ? d.mediaItemId : null,
      pending: d.pending === true,
      hidden: false,
      muted: false,
      text: null,
      transitionIn: 0,
      transitionOut: 0,
      speed: 1,
      link: typeof d.link === "string" ? d.link : null,
      fields,
    });
  }
  const toDetail = (i: MockItem): Fields => ({
    id: i.id,
    trackId: i.trackId,
    type: i.kind,
    startTime: i.start,
    endTime: i.end,
    name: i.name,
    trimStart: i.trimStart,
    ...(i.mediaId ? { mediaItemId: i.mediaId } : {}),
    ...i.fields,
  });
  const mock = (id: string) => findItem(id) as MockItem | undefined;
  // The export queue's stand-in: jobs advance one at a time in queue order, as the detached worker runs them.
  const exportJobsList: ExportJobView[] = [];
  let queueTimer: ReturnType<typeof setInterval> | null = null;
  const formSummary = (f: ExportForm) => {
    const parts = [f.container.toUpperCase()];
    if (f.video) {
      const p = f.video.profile ? ` ${f.video.profile === "hq" ? "422 HQ" : f.video.profile}` : "";
      parts.push(`${f.video.codec === "prores" ? "ProRes" : f.video.codec === "h264" ? "H.264" : f.video.codec.toUpperCase()}${p}${f.video.alpha ? " with alpha" : ""}`);
    }
    if (f.audio)
      parts.push(f.audio.codec === "pcm" ? `PCM ${f.audio.bitDepth ?? 24}-bit` : f.audio.codec.toUpperCase());
    if (f.loudness != null) parts.push(`${f.loudness} LUFS`);
    return parts.join(" · ");
  };
  const checkForm = (f: ExportForm): ExportCheck => {
    const bad = (message: string, fields: string[]): ExportCheck => ({
      ok: false,
      message,
      fields,
      extension: f.container,
      summary: "",
      frameSize: null,
    });
    const v = f.video;
    if (v && v.codec === "prores" && !["mov", "mkv"].includes(f.container))
      return bad(`ProRes cannot go in ${f.container}; choose MOV or MKV.`, ["video.codec", "container"]);
    if (v?.alpha && !(v.codec === "prores" && v.profile === "4444") && !(v.codec === "vp9" && f.container === "webm"))
      return bad(`${v.codec} has no transparency; use ProRes 4444 or VP9 in WebM.`, ["video.alpha", "video.codec"]);
    if (v?.codec === "hevc") return bad("No HEVC encoder on this computer; choose ProRes or H.264.", ["video.codec"]);
    if (f.loudness != null && !f.audio) return bad("A loudness target needs audio.", ["loudness", "audio"]);
    const d = project?.durationSeconds ?? 0;
    if (f.range) {
      const [a, b] = f.range as [number, number];
      if (!(b > a)) return bad(`Range end (${b} s) must be after its start (${a} s).`, ["range"]);
      if (b > d + 1e-6) return bad(`Range ${a} s – ${b} s is outside the timeline, which ends at ${d} s.`, ["range"]);
    }
    const size = v ? (f.size === "match" ? "1920×1080" : `${Math.round((Number(f.size) * 16) / 9 / 2) * 2}×${f.size}`) : null;
    return {
      ok: true,
      message: null,
      fields: [],
      extension: f.container,
      summary: `${formSummary(f)}${size ? ` · ${size} · ${f.fps === "match" ? projectFps() : f.fps} fps` : ""}${f.range ? ` · ${(f.range[0] ?? 0).toFixed(2)}–${(f.range[1] ?? 0).toFixed(2)} s` : ""}`,
      frameSize: size,
    };
  };
  const mockPreset = (name: string, about: string, form: Partial<ExportForm>, unavailable: string | null = null): ExportPresetView => {
    const full: ExportForm = { container: "mp4", video: null, audio: null, size: "match", fps: "match", range: null, loudness: null, ...form };
    return { name, about, form: full, summary: formSummary(full), unavailable };
  };
  const exportPresets = (): ExportPresetView[] => [
    mockPreset("YouTube 1080p", "H.264 and AAC in MP4, 1080 pixels high", {
      video: { codec: "h264", profile: null, bitDepth: null, quality: "high", alpha: false },
      audio: { codec: "aac", bitDepth: null, bitrate: null },
      size: "1080",
    }),
    mockPreset("ProRes 422 HQ master", "ProRes 422 HQ and 24-bit PCM in MOV", {
      container: "mov",
      video: { codec: "prores", profile: "hq", bitDepth: null, quality: "medium", alpha: false },
      audio: { codec: "pcm", bitDepth: 24, bitrate: null },
    }),
    mockPreset("ProRes 4444 with alpha", "ProRes 4444 with a transparent background", {
      container: "mov",
      video: { codec: "prores", profile: "4444", bitDepth: null, quality: "medium", alpha: true },
      audio: { codec: "pcm", bitDepth: 24, bitrate: null },
    }),
    mockPreset(
      "HEVC 10-bit",
      "HEVC Main 10 and AAC in MP4",
      {
        video: { codec: "hevc", profile: null, bitDepth: 10, quality: "high", alpha: false },
        audio: { codec: "aac", bitDepth: null, bitrate: null },
      },
      "No HEVC encoder on this computer; choose ProRes or H.264.",
    ),
    mockPreset("Audio WAV 24-bit", "The mix as 24-bit WAV", { container: "wav", audio: { codec: "pcm", bitDepth: 24, bitrate: null } }),
    mockPreset("Audio M4A", "The mix as AAC in M4A", { container: "m4a", audio: { codec: "aac", bitDepth: null, bitrate: 256000 } }),
  ];
  const advanceQueue = () => {
    if (control.exportHold) return;
    let running = exportJobsList.find((j) => j.status === "running");
    if (!running) {
      running = exportJobsList.find((j) => j.status === "queued");
      if (!running) {
        if (queueTimer) clearInterval(queueTimer);
        queueTimer = null;
        return;
      }
      running.status = "running";
    }
    running.progress = Math.min(1, (running.progress ?? 0) + 0.25);
    running.totalFrames = 300;
    running.frame = Math.round(300 * (running.progress ?? 0));
    if ((running.progress ?? 0) >= 1) {
      running.status = "done";
      running.finishedAt = Date.now();
      running.secondsTaken = 0.4;
      running.encoder = running.form.video ? "mock encoder" : running.form.audio?.codec === "pcm" ? "PCM" : "AAC";
      if (running.form.loudness != null) running.loudness = `Loudness ${running.form.loudness.toFixed(1)} LUFS (was -21.0)`;
    }
  };
  const startQueue = () => {
    if (!queueTimer) queueTimer = setInterval(advanceQueue, 40);
  };
  const enqueueJob = (form: ExportForm, out: string): ExportJobView => {
    const job: ExportJobView = {
      id: `x_${(++seq).toString(16)}`,
      projectName: project?.name ?? "",
      thisProject: true,
      out,
      fileName: out.split(/[\\/]/).pop() ?? out,
      status: "queued",
      progress: 0,
      frame: 0,
      totalFrames: 0,
      encoder: null,
      summary: formSummary(form),
      range: form.range,
      error: null,
      warnings: [],
      requestedBy: "person",
      createdAt: Date.now() + seq / 1000,
      finishedAt: null,
      secondsTaken: null,
      loudness: null,
      step: null,
      unprocessed: [],
      form,
      package: null,
    };
    exportJobsList.push(job);
    startQueue();
    return job;
  };
  /** A form as the native side receives it, with every field present. */
  const normForm = (f: ExportForm_Deserialize): ExportForm => ({
    container: f.container,
    size: f.size,
    fps: f.fps,
    range: f.range ?? null,
    loudness: f.loudness ?? null,
    video: f.video
      ? { codec: f.video.codec, profile: f.video.profile ?? null, bitDepth: f.video.bitDepth ?? null, quality: f.video.quality, alpha: f.video.alpha }
      : null,
    audio: f.audio ? { codec: f.audio.codec, bitDepth: f.audio.bitDepth ?? null, bitrate: f.audio.bitrate ?? null } : null,
  });
  const copyJob = (j: ExportJobView) => JSON.parse(JSON.stringify(j)) as ExportJobView;
  /** A stand-in for the duck planner: speech is the middle third of each dialogue clip. */
  const mockDuck = (r: DuckRequest): { items: string[]; speech: number[][] } | string => {
    const resolve = (names: string[]) => {
      const out: ItemView_Serialize[] = [];
      for (const n of names) {
        const item = project?.items.find((i) => i.id === n);
        const track = project?.tracks.find((t) => t.id === n || t.name.toLowerCase() === n.toLowerCase());
        if (item) out.push(item);
        else if (track) out.push(...(project?.items.filter((i) => i.trackId === track.id) ?? []));
        else return `Cannot duck: no item or track "${n}" in this project.`;
      }
      return out.filter((i) => i.kind === "audio" || i.kind === "video");
    };
    const music = resolve(r.music);
    const under = resolve(r.under);
    if (typeof music === "string") return music;
    if (typeof under === "string") return under;
    const speech = under.filter((i) => !i.muted).map((i) => {
      const s = i.start ?? 0;
      const len = (i.end ?? 0) - s;
      return [s + len / 3, s + (2 * len) / 3];
    });
    if (!speech.length || !music.length) return "No speech was found in the dialogue, so nothing was changed.";
    return { items: music.map((i) => i.id), speech };
  };
  const applyEdit = (id: string, set: Fields, unset: string[]) => {
    const i = mock(id);
    if (!i) return;
    for (const k of unset) delete i.fields[k];
    for (const [k, v] of Object.entries(set)) {
      if (k === "startTime") i.start = n(v);
      else if (k === "endTime") i.end = n(v);
      else if (k === "trackId") i.trackId = String(v);
      else if (k === "name") i.name = String(v);
      else if (k === "trimStart") i.trimStart = n(v);
      else if (k === "mediaItemId") i.mediaId = String(v);
      else i.fields[k] = v;
    }
    refresh(i);
  };

  // A captions job: model download (when not installed), then transcription, then `finish`.
  let captionJob: ReturnType<typeof setInterval> | null = null;
  // Settings → Storage: the speech model a captions job is using, and removals waiting for that job.
  let captionJobModel: string | null = null;
  let freeBytes = 120e9;
  const removeWhenFree: string[] = [];
  // The Transcript panel's words: kept on the mock project once cut, so undo and redo bring them back.
  const transcriptOf = (): MockControl["transcript"] =>
    (project as { mockTranscript?: MockControl["transcript"] } | null)?.mockTranscript ?? control.transcript;
  // The inference runtime as the store lists it (Windows numbers), and a running simulated download.
  const RUNTIME = {
    id: "onnxruntime",
    purpose:
      "Inference runtime for voice activity and other local models (ONNX Runtime)",
    licence: "MIT",
    bytes: 23_010_854,
    downloadBytes: 16_698_767,
    host: "files.pythonhosted.org",
  };
  let runtimeDownload: ReturnType<typeof setInterval> | null = null;
  const removeSpeechModel = (id: string): number => {
    const short = id.replace(/^whisper-/, "");
    const i = control.captions.installed.indexOf(short);
    if (i < 0) return 0;
    control.captions.installed.splice(i, 1);
    const freed = MODEL_BYTES[short] ?? 0;
    freeBytes += freed;
    return freed;
  };
  const captionJobEnded = () => {
    captionJobModel = null;
    for (const id of removeWhenFree.splice(0)) {
      const freed = removeSpeechModel(id);
      emit("local-models-changed", {
        id,
        status: freed ? "removed" : "notInstalled",
        freedBytes: freed,
        freeBytes,
      });
    }
  };
  const runCaptionJob = (model: string, finish: () => void) => {
    const steps: [string, number, string][] = [];
    const sizeMb = CAPTION_MODELS.find(([id]) => id === model)?.[2] ?? 148;
    if (!control.captions.installed.includes(model))
      for (let k = 1; k <= 5; k++)
        steps.push([
          "download",
          k / 5,
          `Downloading the ${model} speech model (${Math.round((sizeMb * k) / 5)} of ${sizeMb} MB)`,
        ]);
    for (let k = 1; k <= 4; k++)
      steps.push(["transcribe", k / 4, "Transcribing talk.mp4"]);
    let k = 0;
    captionJobModel = model;
    captionJob = setInterval(() => {
      const [stage, fraction, message] = steps[k++];
      if (stage === "transcribe" && !control.captions.installed.includes(model))
        control.captions.installed.push(model);
      emit("caption-job-progress", {
        stage,
        fraction,
        message,
        done: false,
        error: null,
        cancelled: false,
        captions: null,
        language: null,
        secondsTaken: null,
      });
      if (k >= steps.length) {
        if (captionJob) clearInterval(captionJob);
        captionJob = null;
        if (!control.captions.installed.includes(model))
          control.captions.installed.push(model);
        finish();
        captionJobEnded();
      }
    }, control.captions.stepMs);
  };

  let exportTimer: ReturnType<typeof setInterval> | null = null;
  const stopExport = () => {
    if (exportTimer) clearInterval(exportTimer);
    exportTimer = null;
  };

  // Simulated assistant: streams a reply, "calls" tools, and adds a title as one undo step.
  const MODELS = [
    { id: "claude-sonnet-5-5", label: "Claude Sonnet 5.5" },
    { id: "claude-opus-5-5", label: "Claude Opus 5.5" },
    { id: "claude-haiku-5-5", label: "Claude Haiku 5.5" },
  ];
  let agentModel = MODELS[0].id;
  let agentLimits: AgentLimits_Serialize = {
    turnCapUsd: 2,
    projectMonthCapUsd: null,
    maxRequests: 30,
    maxMinutes: 15,
  };
  const chats = new Map<
    string,
    { title: string; updatedAt: number; items: ChatItem_Serialize[] }
  >();
  let turn: { stop: boolean; answer?: (a: string) => void } | null = null;
  // The chips of the message being sent (agentSendContext hands them to agentSend).
  let pendingMentions: MentionChip[] = [];
  /** Whether a new terminal finds `ove` (Settings → Agents & command line). */
  let cliOnPath = false;
  const cliNow = (): CliStatus_Serialize => ({
    program: "/mock/app/ove",
    onPath: cliOnPath,
    canInstall: true,
    instruction: null,
  });
  /** The library chosen in Settings (`null`: the default). */
  let chosenLibrary: string | null = null;
  const libraryNow = (): LibraryChoice_Serialize => ({
    libraryDir: chosenLibrary ?? "/mock/library",
    isDefault: chosenLibrary === null,
    fromEnv: false,
  });
  /** The assistant the chat uses, as the native side decides it: the onboarding choice, or with no choice, Claude
   * (else Codex) when installed. */
  const assistantNow = (): string | null => {
    const stored = control.onboarding.assistant ?? null;
    if (control.agent.assistantChosen !== false || stored) return stored;
    return ["claude", "codex"].find((id) => control.localAgents.includes(id)) ?? null;
  };
  /** The installed agent the chat uses, as the native side decides it (the onboarding choice, when installed). */
  const localAgentName = (): string | null => {
    const id = assistantNow();
    const names: Record<string, string> = {
      claude: "Claude",
      codex: "Codex",
      opencode: "OpenCode",
      hermes: "Hermes",
      kimi: "Kimi",
      grok: "Grok",
    };
    return id && names[id] && control.localAgents.includes(id) ? names[id] : null;
  };
  const agentStatus = (): AgentStatus_Serialize => ({
    hasKey: control.agent.hasKey,
    keySource: control.agent.hasKey ? (control.agent.keyFromEnv ? "environment" : "keychain") : null,
    model: agentModel,
    models: MODELS,
    running: turn !== null,
    limits: agentLimits,
    assistant: assistantNow(),
    assistantChosen: control.agent.assistantChosen ?? true,
    agentName: localAgentName(),
    needsSignIn: control.agent.needsSignIn ?? false,
    agentApiKeyEnv: null,
  });
  const agentEvent = (payload: AgentUiEvent_Serialize) =>
    emit("agent-ui-event", payload);
  const wait = () => new Promise((r) => setTimeout(r, control.agent.stepMs));
  const item = (
    role: string,
    text: string,
    id: string | null = null,
    ok: boolean | null = null,
  ): ChatItem_Serialize => ({
    role,
    text,
    id,
    ok,
    options: [],
    usage: null,
    review: null,
    mentions: [],
  });
  const spendOf = (items: ChatItem_Serialize[]): SpendView => {
    const s = {
      inputTokens: 0,
      outputTokens: 0,
      cacheReadTokens: 0,
      costUsd: 0,
      turns: 0,
    };
    for (const it of items)
      // A turn on an installed agent's plan is not spend here.
      if (it.usage && !it.usage.plan) {
        s.inputTokens += it.usage.inputTokens ?? 0;
        s.outputTokens += it.usage.outputTokens ?? 0;
        s.cacheReadTokens += it.usage.cacheReadTokens ?? 0;
        s.costUsd += it.usage.costUsd ?? 0;
        s.turns += 1;
      }
    return s;
  };
  const runTurn = async (chatId: string, turnId: string) => {
    const chat = chats.get(chatId)!;
    const t = turn!;
    const started = Date.now();
    const revs: number[] = [];
    const changed: string[] = [];
    const say = async (text: string) => {
      const it = item("assistant", "");
      chat.items.push(it);
      for (const word of text.split(/(?<= )/)) {
        if (t.stop) return;
        await wait();
        it.text += word;
        agentEvent({ kind: "textDelta", text: word });
      }
    };
    const tool = async (
      id: string,
      name: string,
      label: string,
      run: () => string,
    ) => {
      if (t.stop) return;
      const it = item("tool", label, id);
      chat.items.push(it);
      agentEvent({ kind: "toolCall", id, name, label });
      await wait();
      const summary = run();
      it.ok = true;
      agentEvent({ kind: "toolResult", id, ok: true, summary });
    };
    agentEvent({ kind: "turnStarted", chatId });
    // An installed agent whose connector is not downloaded yet: it downloads first, with progress, as the native side
    // does before the agent starts.
    const agentId = localAgentName() ? assistantNow() : null;
    if (agentId && control.agent.connectorMissing?.includes(agentId)) {
      const name = localAgentName()!;
      const total = 440_000_000;
      for (const done of [0, 110_000_000, 220_000_000, 330_000_000]) {
        if (t.stop) break;
        agentEvent({
          kind: "status",
          message: `Downloading ${name}'s connector (one time)…`,
          progress: { agent: name, doneBytes: done, totalBytes: total },
        });
        await wait();
      }
      if (!t.stop) control.agent.connectorMissing = control.agent.connectorMissing.filter((x) => x !== agentId);
      agentEvent({ kind: "status", message: `Starting ${name}…` });
    }
    const startError = agentId && control.agent.startError;
    if (startError) {
      turn = null;
      chat.items.push(item("note", startError));
      agentEvent({ kind: "error", code: "agent.failed", message: startError });
      agentEvent({
        kind: "turnDone",
        chatId,
        stopped: false,
        durationMs: Date.now() - started,
        inputTokens: 0,
        outputTokens: 0,
        cacheReadTokens: 0,
        costUsd: 0,
        note: startError,
        plan: localAgentName(),
        apiKeyEnv: null,
      });
      return;
    }
    // Streamed reasoning, when a test sets it: one delta per word, kept in the log as the native side does.
    const reasoning = control.agent.reasoning;
    if (reasoning) {
      chat.items.push(item("reasoning", reasoning));
      const words = reasoning.split(/(?<= )/);
      const per = Math.max(1, control.agent.reasoningPerStep ?? 1);
      for (let i = 0; i < words.length; i++) {
        agentEvent({ kind: "thinkingDelta", text: words[i] });
        if ((i + 1) % per === 0) await wait();
      }
    }
    await wait();
    await say("Let me look at the timeline first. ");
    await tool(
      "tu_print",
      "print_timeline",
      "Read the timeline",
      () => `${project?.items.length ?? 0} items`,
    );
    if (control.agent.ask && !t.stop) {
      const q = item("question", "Which style should the title use?", "tu_ask");
      q.options = ["Bold", "Minimal"];
      chat.items.push(q);
      agentEvent({
        kind: "question",
        id: "tu_ask",
        question: q.text,
        options: q.options,
      });
      const a = await new Promise<string>((r) => (t.answer = r));
      q.text += `\n→ ${a}`;
      q.ok = true;
    }
    await tool("tu_apply", "apply_timeline", "Edit the timeline", () => {
      const id = `i${++seq}`;
      fire(
        editProject(
          "assistant: add opening title",
          (p) => {
            p.items.push(
              fromDetail({
                id,
                trackId: "t_text",
                type: "text",
                name: "Opening title",
                startTime: 0,
                endTime: 3,
                textContent: "Welcome",
              }),
            );
          },
          "agent",
        ),
      );
      revs.push(project?.rev ?? 0);
      changed.push(id);
      // The app shows the assistant's change live on the timeline (from the revision it made).
      setTimeout(() => emit("agent-activity", { actor: `assistant:${chatId}`, name: "Assistant", kind: "change", ids: [id], removed: [], start: null, end: null, ts: Date.now() }), 0);
      return "added 1";
    });
    await tool(
      "tu_verify",
      "verify_timeline",
      "Check the timeline",
      () => "no problems",
    );
    await tool("tu_seek", "seek_viewer", "Show the title", () => {
      agentEvent({ kind: "seek", seconds: 1.5 });
      return "Showing 1.50s.";
    });
    await say(
      "Done: I added a 3-second **Welcome** title at the start. Undo removes it in one step.",
    );
    chat.updatedAt = Date.now();
    turn = null;
    if (revs.length)
      chat.items.push({
        ...item("changes", "", turnId),
        review: {
          turnId,
          revs,
          count: changed.length,
          changedIds: changed,
          removed: [],
          undone: false,
        },
      });
    // A turn on an installed agent runs on the person's plan: no tokens or price here.
    const plan = localAgentName();
    const costUsd = plan ? 0 : (control.agent.turnCost ?? 0.0148);
    const usage = {
      durationMs: Date.now() - started,
      inputTokens: plan ? 0 : 5400,
      outputTokens: plan ? 0 : 320,
      cacheReadTokens: plan ? 0 : 4800,
      costUsd,
      plan,
      apiKeyEnv: null,
    };
    chat.items.push({ ...item("usage", ""), usage });
    agentEvent({
      kind: "turnDone",
      chatId,
      stopped: t.stop,
      ...usage,
      note: null,
    });
  };

  const commands: Commands = {
    ...createSkillsMock(() => control.skills, ok, fail, track),
    ...createConnectorsMock(() => control.connectors, ok, fail, track),
    appInfo: () =>
      ok<AppInfo_Serialize>({
        version: control.appVersion ?? "dev",
        os: "Browser",
        arch: "web",
        gpuAdapter: null,
        decodeCapabilities: "mock",
        viewerBackend: backend,
        logDir: null,
        libraryDir: "/mock/library",
      }),
    libraryChoice: () => ok<LibraryChoice_Serialize>(libraryNow()),
    cliStatus: () => ok<CliStatus_Serialize>(cliNow()),
    cliInstall: (install: boolean) => {
      track(`cliInstall:${install}`);
      cliOnPath = install;
      return ok<CliStatus_Serialize>(cliNow());
    },
    setLibrary: (path: string | null) => {
      track(`setLibrary:${path ?? "default"}`);
      if (project) return fail("invalid_argument", "Close the project to change the library.");
      chosenLibrary = path;
      return ok<LibraryChoice_Serialize>(libraryNow());
    },
    chooseLibraryFolder: () => ok<string | null>(control.libraryFolderAnswer ?? null),
    detectAgents: () =>
      ok<AgentInfo_Serialize[]>(
        (
          [
            ["claude", "Claude", "Anthropic", "2.1.325 (Claude Code)"],
            ["codex", "Codex", "OpenAI", "codex-cli 0.169.0"],
            ["opencode", "OpenCode", "Anomaly", "1.19.5"],
            ["hermes", "Hermes", "Nous Research", "0.16.0"],
            ["kimi", "Kimi", "Moonshot AI", "1.0.0"],
            ["grok", "Grok", "xAI", "1.0.79"],
          ] as const
        ).map(([id, name, vendor, version]) => {
          const installed = control.localAgents.includes(id);
          return {
            // As in the app: an installed agent whose chat needs npx, which is not there.
            ...(installed && control.agent.noNode && (id === "claude" || id === "codex") ? { needsNode: true } : {}),
            id,
            name,
            vendor,
            state: installed ? "ready" : "notInstalled",
            version: installed ? version : null,
            getIt: `https://example.com/${id}`,
            // As in the app: Claude's and Codex's commands have been checked against a real install.
            connectRuns: id === "claude" || id === "codex",
            connectInstructions:
              id === "claude"
                ? "claude mcp add --scope user openvideoeditor -- ove mcp"
                : id === "codex"
                  ? "codex mcp add openvideoeditor -- ove mcp"
                  : `In ${name}, add an MCP server named openvideoeditor that runs: ove mcp`,
          };
        }),
      ),
    openAgentTerminal: (id: string) => (track(`openAgentTerminal:${id}`), ok<null>(null)),
    // As in the app: Claude's and Codex's chats start through an npm connector, downloaded here.
    prepareAgent: async (id: string) => {
      track(`prepareAgent:${id}`);
      // A connector not downloaded yet arrives in steps, reported as the app does (`agentPrepareProgress`).
      if (control.agent.connectorMissing?.includes(id)) {
        for (const done of [0, 220_000_000, 440_000_000]) {
          emit("agent-prepare-progress", { id, doneBytes: done, totalBytes: 440_000_000 });
          await new Promise((r) => setTimeout(r, control.agent.stepMs));
        }
        control.agent.connectorMissing = control.agent.connectorMissing.filter((x) => x !== id);
      }
      return ok<boolean>(id === "claude" || id === "codex");
    },
    agentSignIn: (id: string) => {
      track(`agentSignIn:${id}`);
      const other = id === "claude" && !!control.preferences.claudeProfile;
      const signedIn = other ? true : (control.agent.signedIn ?? null);
      if (signedIn !== null) control.agent.needsSignIn = !signedIn;
      return ok<boolean | null>(signedIn);
    },
    claudeSignIns: () => ok<ClaudeSignIn[]>(structuredClone(control.agent.claudeSignIns ?? [])),
    connectAgent: (id: string) => (
      track(`connectAgent:${id}`),
      ok<AgentConnect>({
        status: id === "claude" || id === "codex" ? "connected" : "manual",
        instructions: `${id} mcp add openvideoeditor -- ove mcp`,
        detail:
          id === "claude" || id === "codex" ? "Added stdio MCP server openvideoeditor" : "set up in the agent's own settings",
      })
    ),
    takePendingOpenPaths: () => (
      track("takePendingOpenPaths"),
      ok<string[]>([])
    ),
    openMedia: (path: string) => {
      track(`openMedia:${path}`);
      if (!/\.(mp4|m4v|mov|mxf|mkv|webm|m4a|wav|caf|opus|ogg|aac)$/i.test(path))
        return fail(
          "unsupported",
          `“${path.split(/[\\/]/).pop()}” can't be opened: this file type is not supported.`,
        );
      const info = media(path);
      timelineOpen = false;
      setSpeed(0);
      Object.assign(state, {
        hasMedia: true,
        frame: 0,
        totalFrames: info.totalFrames,
        frameRate: 30,
      });
      changed();
      return ok(info);
    },
    openMediaDialog: () => commands.openMedia("/mock/Sample clip.mov"),
    closeMedia: () => {
      timelineOpen = false;
      setSpeed(0);
      Object.assign(state, { hasMedia: false, frame: 0, totalFrames: 0 });
      changed();
      return ok({ ...state });
    },
    setViewerRect: (rect: ViewerRect) => {
      control.rects.push(rect);
      control.lastRect = rect;
      return ok(null);
    },
    transport: (command: TransportCommand) => {
      track(command.kind === "setRate" ? `transport:setRate:${command.rate}` : `transport:${command.kind}`);
      if (command.kind === "setRate" && !PLAYBACK_RATES.includes(command.rate ?? NaN))
        return fail("invalid_argument", `${command.rate}× is not a supported playback rate; supported rates: ${PLAYBACK_RATES.join(", ")}`);
      apply(command);
      changed();
      return ok({ ...state });
    },
    setVolume: (volume: number | null, muted: boolean) => {
      state.volume = Math.min(1, Math.max(0, volume ?? 1));
      state.muted = muted;
      changed();
      return ok({ ...state });
    },
    playbackState: () => ok({ ...state }),
    diagnostics: () =>
      ok<Diagnostics_Serialize>({
        decodePath: state.hasMedia ? "test pattern (mock)" : "none",
        mediaName: state.hasMedia ? "test pattern" : null,
        viewer: {
          backend,
          gpuAdapter: null,
          presentedFrames: 0,
          supersededFrames: 0,
          frameTime: null,
          streamSeq: 0,
          frameWidth: 0,
          frameHeight: 0,
          pixelFormat: null,
          copiesLastFrame: 0,
          lastPresentMs: 0,
          deviceRecoveries: 0,
          physicalWidth: 0,
          physicalHeight: 0,
          imageX: 0,
          imageY: 0,
          imageWidth: 0,
          imageHeight: 0,
          lastSeekMs: null,
        },
        droppedFrames: 0,
        avOffsetMs: null,
        processMemoryBytes: null,
        processPrivateBytes: null,
        heapBytes: null,
        audioAvailable: false,
        audioDevice: null,
        audioDeviceChanges: 0,
      }),
    simulateDeviceLoss: () => ok(null),
    debugMemoryRegions: (_collect: boolean) => ok("{}"),
    debugPanicWorker: () =>
      fail(
        "worker_panic",
        "An internal error stopped a test worker. Details are in the log.",
      ),
    debugPanicViewer: () => ok(null),
    listProjects: () =>
      ok<ProjectSummary_Serialize[]>(
        library.map((p) => ({
          bundle: p.bundle,
          id: p.id,
          name: p.name,
          updatedAt: Date.now(),
          aspectRatio: p.aspectRatio,
          durationSeconds: p.durationSeconds,
          itemCount: p.items.length,
          damaged: null,
          thumbnail: null,
        })),
      ),
    createProject: (name: string, template: string | null) => {
      project = newProject(name || "Untitled Project");
      undoStack = [];
      redoStack = [];
      history = [];
      record(
        template ? `new project from template “${template}”` : "new project",
        "gui",
        null,
      );
      library.unshift(project);
      return publish();
    },
    openProject: (bundle: string) => {
      const p = library.find((x) => x.bundle === bundle);
      if (!p) return fail("not_found", "That project no longer exists.");
      project = clone(p);
      undoStack = [];
      redoStack = [];
      history = [];
      return publish();
    },
    projectHistory: () =>
      project
        ? ok(history.map((h) => h.row).reverse())
        : fail("invalid_argument", "No project is open."),
    // History → "Undo this agent's changes": reverts that session's fields as one change, unless someone changed one
    // of them later (then nothing changes and the conflicts are listed).
    undoAgentChanges: (kind: string, session: string, _turn: string | null) => {
      if (!project) return fail("invalid_argument", "No project is open.");
      const at = history
        .map((h, n) => ({ h, n }))
        .filter(({ h }) => h.row.actorKind === kind && h.row.session === session && h.fields && !h.row.summary.startsWith("undo"));
      if (at.length === 0) return fail("invalid_argument", "This agent's changes are already undone.");
      const conflicts = at.flatMap(({ h, n }) =>
        h.fields!.flatMap((f) =>
          history
            .slice(n + 1)
            .filter((l) => l.row.actorKind !== kind && l.fields?.some((g) => g.id === f.id && g.field === f.field))
            .map((l) => ({ item: f.id, field: f.field, summary: l.row.summary })),
        ),
      );
      if (conflicts.length) return ok({ view: null, conflicts });
      const r = editProject(`undo the session (${at.length} change${at.length === 1 ? "" : "s"})`, (p) => {
        for (const { h } of [...at].reverse())
          for (const f of h.fields!) {
            const x = p.items.find((i) => i.id === f.id) as Record<string, unknown> | undefined;
            if (x) x[f.field] = f.was;
          }
      }, "undo");
      for (const { h } of at) h.row.summary = `undone: ${h.row.summary}`;
      return r.then((v) => (v.status === "ok" ? { status: "ok" as const, data: { view: v.data, conflicts: [] } } : v));
    },
    restoreBefore: (rev: number | null) => {
      const h = history.find((x) => x.row.rev === rev);
      if (!h?.before)
        return fail("not_found", "That change is too old to go back to.");
      const before = h.before;
      return editProject(
        `restore to before “${h.row.summary}”`,
        (p) => {
          p.items = clone(before).items;
          p.tracks = clone(before).tracks;
          p.aspectRatio = before.aspectRatio;
          p.name = before.name;
        },
        "restore",
      );
    },
    closeProject: () => {
      project = null;
      timelineOpen = false;
      emit("project-changed", null);
      return ok(null);
    },
    projectView: () => ok(project ? clone(project) : null),
    checkMediaFiles: () => (track("checkMediaFiles"), Promise.resolve()),
    stockSearch: (kind: string, query: string, _orientation: string | null, page: number | null) => {
      track(`stockSearch:${kind}:${query}:${page ?? 1}`);
      if (!genKeys.has("pexels")) return fail("invalid_argument", "Add a Pexels key in Settings → API keys to search stock photos and video (it is free).");
      const n = page ?? 1;
      const svg = (i: number) => `data:image/svg+xml;base64,${btoa(`<svg xmlns="http://www.w3.org/2000/svg" width="160" height="100"><rect width="160" height="100" fill="hsl(${i * 47},60%,45%)"/></svg>`)}`;
      const items = Array.from({ length: 6 }, (_, i) => ({
        id: `pexels-${kind}-${n * 100 + i}`,
        kind,
        width: 1920,
        height: 1080,
        duration: kind === "video" ? 8 + i : null,
        thumb: svg(i),
        download: `https://images.pexels.com/mock/${n * 100 + i}.${kind === "video" ? "mp4" : "jpg"}`,
        author: `Author ${i + 1}`,
        authorUrl: "https://www.pexels.com/@mock",
        pageUrl: `https://www.pexels.com/${kind}/${n * 100 + i}/`,
        alt: kind === "photo" ? `${query} ${i + 1}` : "",
      }));
      return ok(JSON.stringify({ items, total: 12, page: n, more: n < 2 }));
    },
    stockImport: (itemsJson: string) => {
      const items = JSON.parse(itemsJson) as { id: string; kind: string; alt: string; author: string }[];
      track(`stockImport:${items.map((i) => i.id).join(",")}`);
      return editProject(`import ${items.length} file${items.length === 1 ? "" : "s"}`, (p) => {
        for (const i of items)
          p.media.push({
            id: `m_${i.id}`,
            name: i.alt || `${i.kind === "photo" ? "Photo" : "Video"} by ${i.author}`,
            path: `/mock/library/media/stock/${i.id}.${i.kind === "video" ? "mp4" : "jpg"}`,
            kind: i.kind === "video" ? "video" : "image",
            durationSeconds: i.kind === "video" ? 8 : null,
            width: 1920,
            height: 1080,
            status: "online",
            thumbnail: null,
            skim: null,
            folder: "Stock",
            tags: ["Pexels", `by ${i.author}`],
            subclips: [],
          });
      });
    },
    importMedia: (paths: string[]) => importPaths(paths),
    importMediaDialog: () => importPaths(control.importDialogPaths ?? ["/mock/Sample clip.mov"]),
    moveItem: (id: string, start: number | null, trackId: string | null, linked: boolean | null) =>
      editProject("move clip", (p) => {
        const i = findItem(id);
        if (!i) return;
        const d = (i.end ?? 0) - (i.start ?? 0);
        const delta = Math.max(0, start ?? 0) - (i.start ?? 0);
        // Like the planner: link partners move by the same amount unless the move is for this item alone.
        const partners = linked !== false && i.link ? p.items.filter((o) => o.link === i.link && o.id !== i.id) : [];
        i.start = Math.max(0, start ?? 0);
        i.end = i.start + d;
        if (trackId) i.trackId = trackId;
        for (const o of partners) {
          o.start = (o.start ?? 0) + delta;
          o.end = (o.end ?? 0) + delta;
        }
      }),
    removeItems: (ids: string[]) =>
      editProject(
        `delete ${ids.length} item${ids.length === 1 ? "" : "s"}`,
        (p) => {
          p.items = p.items.filter((i) => !ids.includes(i.id));
        },
      ),
    splitItem: (id: string, at: number | null) =>
      editProject("split clip", (p) => {
        const i = findItem(id);
        if (!i || at === null || at <= (i.start ?? 0) || at >= (i.end ?? 0))
          return;
        p.items.push({
          ...i,
          id: `${i.id}_b`,
          start: at,
          trimStart: (i.trimStart ?? 0) + at - (i.start ?? 0),
        });
        i.end = at;
      }),
    setAspectRatio: (aspect: string) =>
      editProject("change aspect ratio", (p) => void (p.aspectRatio = aspect)),
    renameProject: (name: string) =>
      editProject("rename project", (p) => void (p.name = name)),
    // Home → Projects: rename or trash a project of the library without opening it (the open one renames through the
    // editor's path and is never trashed).
    renameLibraryProject: async (bundle: string, name: string): Promise<Result<null>> => {
      const p = library.find((x) => x.bundle === bundle);
      if (!p) return fail("not_found", "That project is not in the library.");
      if (!name.trim()) return fail("invalid_argument", "A project needs a name.");
      if (project?.bundle === bundle) {
        const r = await editProject("rename project", (q) => void (q.name = name.trim()));
        return r.status === "ok" ? ok(null) : r;
      }
      p.name = name.trim();
      return ok(null);
    },
    trashProject: (bundle: string) => {
      const i = library.findIndex((x) => x.bundle === bundle);
      if (i < 0) return fail("not_found", "That project is not in the library.");
      if (project?.bundle === bundle)
        return fail(
          "unsupported",
          "This project is open in the editor. Close it, then move it to the Trash.",
        );
      library.splice(i, 1);
      return ok(null);
    },
    setUseProxies: (on: boolean) =>
      editProject(on ? "use proxies" : "stop using proxies", (p) => {
        if (on) p.useProxies = true;
        else delete p.useProxies;
      }),
    setTrackFlag: (id: string, flag: string, value: boolean) =>
      editProject("track setting", (p) => {
        const t = p.tracks.find((x) => x.id === id);
        if (t && (flag === "muted" || flag === "visible" || flag === "locked"))
          t[flag] = value;
      }),
    undo: () => {
      if (!project || undoStack.length === 0)
        return fail("invalid_argument", "Nothing to undo.");
      redoStack.push(clone(project));
      project = undoStack.pop()!;
      return publish();
    },
    redo: () => {
      if (!project || redoStack.length === 0)
        return fail("invalid_argument", "Nothing to redo.");
      undoStack.push(clone(project));
      project = redoStack.pop()!;
      return publish();
    },
    itemDetail: (id: string) => {
      const i = mock(id);
      return i
        ? ok(JSON.stringify(toDetail(i)))
        : fail("not_found", "That item no longer exists.");
    },
    updateItem: (
      id: string,
      setJson: string,
      unset: string[],
      summary: string | null,
    ) =>
      editProject(summary ?? "edit item", () =>
        applyEdit(id, JSON.parse(setJson) as Fields, unset),
      ),
    updateItems: (editsJson: string, summary: string | null) =>
      editProject(summary ?? "edit items", () => {
        for (const e of JSON.parse(editsJson) as {
          id: string;
          set?: Fields;
          unset?: string[];
        }[])
          applyEdit(e.id, e.set ?? {}, e.unset ?? []);
      }),
    addItems: (itemsJson: string, summary: string | null) =>
      editProject(summary ?? "add items", (p) => {
        for (const d of JSON.parse(itemsJson) as Fields[])
          p.items.push(fromDetail({ ...d, id: d.id ?? `i${++seq}` }));
      }),
    addItemAbove: (itemJson: string, summary: string) =>
      editProject(summary, (p) => {
        const d = fromDetail(JSON.parse(itemJson) as Fields);
        const free = (id: string) =>
          !p.items.some((i) => i.trackId === id && (i.start ?? 0) < (d.end ?? 0) && (d.start ?? 0) < (i.end ?? 0));
        const at = p.tracks.findIndex((k) => k.id === d.trackId);
        if (at >= 0 && !free(d.trackId)) {
          const wanted = p.tracks[at];
          const same = p.tracks.filter((k) => k.kind === wanted.kind);
          const above = p.tracks.slice(0, at).reverse().find((k) => k.kind === wanted.kind && !k.locked && k.visible && free(k.id));
          if (above) d.trackId = above.id;
          else {
            let n = 2;
            while (same.some((k) => k.name === `${wanted.name} ${n}`)) n++;
            d.trackId = `t${++seq}`;
            p.tracks.unshift({ ...wanted, id: d.trackId, name: `${wanted.name} ${n}`, locked: false, visible: true, muted: false });
          }
        }
        p.items.push(d);
      }),
    // Markers (add-markers-keyframe-lanes-and-versions 2.5): one revision per add, save or delete.
    markerAdd: (at: number | null, fieldsJson: string | null) =>
      editProject("add marker", (p) => {
        const f = (fieldsJson ? JSON.parse(fieldsJson) : {}) as Record<string, unknown>;
        const s = (k: string) => (typeof f[k] === "string" ? f[k] : null);
        const list = [...(p.markers ?? [])];
        list.push({
          id: `mk${++seq}`,
          at: at ?? 0,
          dur: typeof f.dur === "number" ? f.dur : 0,
          status: s("status") ?? "open",
          name: s("name"),
          color: s("color"),
          note: s("note"),
          assignee: s("assignee"),
        });
        p.markers = list.sort((a, b) => (a.at ?? 0) - (b.at ?? 0) || a.id.localeCompare(b.id));
      }),
    markerUpdate: (id: string, setJson: string, unset: string[]) => {
      if (!project?.markers?.some((m) => m.id === id))
        return fail("not_found", "That marker no longer exists.");
      const set = JSON.parse(setJson) as Record<string, unknown>;
      const summary =
        set.status === "resolved" ? "resolve marker" : set.status === "review" ? "marker to review" : "edit marker";
      return editProject(summary, (p) => {
        const m = p.markers?.find((x) => x.id === id);
        if (!m) return;
        Object.assign(m, set);
        for (const k of unset) (m as Record<string, unknown>)[k] = null;
        p.markers!.sort((a, b) => (a.at ?? 0) - (b.at ?? 0) || a.id.localeCompare(b.id));
      });
    },
    markerRemove: (ids: string[]) =>
      editProject(ids.length === 1 ? "remove marker" : "remove markers", (p) => {
        const left = (p.markers ?? []).filter((m) => !ids.includes(m.id));
        if (left.length) p.markers = left;
        else delete p.markers;
      }),
    // Timelines and multicam (add-timelines-nesting-and-multicam): simplified mocks, one revision each.
    timelineNew: (name: string, aspect: string | null) =>
      editProject(`New timeline ${name}`, (p) => {
        const list = p.timelines ?? [
          { id: "tl_main", name: "Main", kind: "edit", aspectRatio: p.aspectRatio, fps: p.fps, durationSeconds: p.durationSeconds },
        ];
        const id = `tl_${name.toLowerCase().replace(/[^a-z0-9]+/g, "_")}_${++seq}`;
        list.push({ id, name, kind: "edit", aspectRatio: aspect ?? p.aspectRatio, fps: p.fps, durationSeconds: 0 });
        p.timelines = list;
      }),
    timelineNest: (items: string[], name: string | null) => {
      const chosen = (project?.items ?? []).filter((i) => items.includes(i.id));
      if (!chosen.length) return fail("invalid_argument", "Select the items to nest.");
      return editProject(`Nest ${chosen.length} items`, (p) => {
        const id = `tl_nest_${++seq}`;
        const s0 = Math.min(...chosen.map((i) => i.start ?? 0));
        const e0 = Math.max(...chosen.map((i) => i.end ?? 0));
        p.timelines ??= [{ id: "tl_main", name: "Main", kind: "edit", aspectRatio: p.aspectRatio, fps: p.fps, durationSeconds: p.durationSeconds }];
        p.timelines.push({ id, name: name ?? "Nest", kind: "edit", aspectRatio: p.aspectRatio, fps: p.fps, durationSeconds: e0 - s0 });
        const host = chosen[0].trackId;
        for (const t of [...new Set(chosen.map((i) => i.trackId))]) {
          const src = p.tracks.find((x) => x.id === t)!;
          p.tracks.push({ ...src, id: `${id}_${t}`, timelineId: id });
        }
        for (const i of p.items.filter((x) => items.includes(x.id))) {
          i.trackId = `${id}_${i.trackId}`;
          i.start = (i.start ?? 0) - s0;
          i.end = (i.end ?? 0) - s0;
        }
        p.items.push({ ...chosen[0], id: `n_${seq}`, trackId: host, kind: "nest", name: name ?? "Nest", start: s0, end: e0, trimStart: 0, mediaId: null, nested: id });
      });
    },
    timelineFlatten: (item: string) => {
      const n = mock(item);
      if (!n || n.kind !== "nest") return fail("invalid_argument", "That item is not a nest.");
      return editProject("Flatten", (p) => {
        const tl = n.nested;
        const tracks = new Set(p.tracks.filter((t) => t.timelineId === tl).map((t) => t.id));
        for (const i of p.items.filter((x) => tracks.has(x.trackId))) {
          i.trackId = n.trackId;
          i.start = (i.start ?? 0) + (n.start ?? 0);
          i.end = (i.end ?? 0) + (n.start ?? 0);
        }
        p.items = p.items.filter((x) => x.id !== item);
        p.tracks = p.tracks.filter((t) => !tracks.has(t.id));
        p.timelines = p.timelines?.filter((t) => t.id !== tl);
        if (p.timelines?.length === 1) delete p.timelines;
      });
    },
    multicamSwitch: (angle: string, from: number | null, to: number | null, timeline: string | null) => {
      void to;
      void timeline;
      const at = from ?? 0;
      const prog = (project?.items ?? []).find((i) => i.kind === "multicam" && (i.start ?? 0) <= at && at < (i.end ?? 0));
      if (!prog) return fail("invalid_argument", "No program item at the playhead.");
      return editProject(`Switch to angle ${angle}`, () => {
        const group = (project?.tracks ?? []).filter((t) => t.timelineId === prog.nested && t.member?.angleNumber);
        prog.angle = group.find((t) => t.id === angle || String(t.member?.angleNumber) === angle)?.id ?? angle;
      });
    },
    // Keyframe lanes (add-markers-keyframe-lanes-and-versions 3.3): one revision per gesture.
    keyframesSet: (id: string, property: string, keysJson: string, summary: string | null) => {
      const i = mock(id);
      if (!i) return fail("not_found", "That item no longer exists.");
      const keys = JSON.parse(keysJson) as { time: number; value: number; easing?: string }[];
      const len = (i.end ?? 0) - (i.start ?? 0);
      if (keys.some((k) => k.time < 0 || k.time > len)) return fail("invalid_argument", "A keyframe is outside the item.");
      return editProject(summary ?? `set ${property} keyframes`, () => {
        const others = ((i.fields.keyframeTracks as Fields[] | undefined) ?? []).filter((t) => t.property !== property);
        const old = ((i.fields.keyframeTracks as Fields[] | undefined) ?? []).find((t) => t.property === property);
        const next = keys.length ? [...others, { ...(old ?? {}), property, keyframes: keys }] : others;
        if (next.length) i.fields.keyframeTracks = next;
        else delete i.fields.keyframeTracks;
        refresh(i);
      });
    },
    // Named versions (add-markers-keyframe-lanes-and-versions 4.5), kept per project in memory.
    versionList: () => ok(versionViews()),
    versionSave: (name: string, note: string | null) => {
      if (!project) return fail("invalid_argument", "No project is open.");
      const n = name.trim();
      const list = (versionStore[project.bundle] ??= []);
      if (!n) return fail("invalid_argument", "A version needs a name.");
      if (list.some((v) => v.name === n)) return fail("invalid_argument", `A version named "${n}" already exists.`);
      list.push({ name: n, rev: project.rev, createdAt: Date.now(), note, who: "You", bytes: 0, snapshot: clone(project) });
      return ok(versionViews());
    },
    versionDiff: (from: string, to: string | null) => {
      const list = project ? (versionStore[project.bundle] ?? []) : [];
      const a = list.find((v) => v.name === from)?.snapshot;
      const b = to === null ? project : list.find((v) => v.name === to)?.snapshot;
      if (!a || !b) return fail("not_found", "There is no version with that name.");
      const out: VersionChange[] = [];
      const ids = [...new Set([...a.items.map((i) => i.id), ...b.items.map((i) => i.id)])].sort();
      for (const id of ids) {
        const x = a.items.find((i) => i.id === id);
        const y = b.items.find((i) => i.id === id);
        const t = (i: ItemView_Serialize) => `${i.start ?? 0}–${i.end ?? 0} s`;
        let cls: string | null = null;
        if (x && !y) cls = "removed";
        else if (!x && y) cls = "added";
        else if (x && y) {
          const lx = (x.end ?? 0) - (x.start ?? 0);
          const ly = (y.end ?? 0) - (y.start ?? 0);
          if (lx !== ly) cls = "trimmed";
          else if (x.start !== y.start || x.trackId !== y.trackId) cls = "moved";
          else if (JSON.stringify(x) !== JSON.stringify(y)) cls = "changed";
        }
        if (!cls) continue;
        const span = x && y ? `${t(x)} → ${t(y)}` : t((x ?? y)!);
        out.push({ entity: "item", id, class: cls, line: `${cls} item ${id}: ${span}` });
      }
      return ok(out);
    },
    versionRestore: (name: string) => {
      const v = project ? (versionStore[project.bundle] ?? []).find((x) => x.name === name) : undefined;
      if (!v) return fail("not_found", "There is no version with that name.");
      return editProject(`restore version “${name}”`, (p) => {
        const s = clone(v.snapshot);
        p.items = s.items;
        p.tracks = s.tracks;
        if (s.markers) p.markers = s.markers;
        else delete p.markers;
      });
    },
    duplicateItems: (ids: string[]) =>
      editProject("duplicate", (p) => {
        for (const id of ids) {
          const i = mock(id);
          if (!i) continue;
          const len = (i.end ?? 0) - (i.start ?? 0);
          p.items.push(
            fromDetail({
              ...toDetail(i),
              id: `i${++seq}`,
              startTime: i.end,
              endTime: (i.end ?? 0) + len,
            }),
          );
        }
      }),
    pasteItems: (itemsJson: string, at: number | null) =>
      editProject("paste", (p) => {
        const list = JSON.parse(itemsJson) as Fields[];
        const min = Math.min(...list.map((d) => n(d.startTime)));
        for (const d of list)
          p.items.push(
            fromDetail({
              ...d,
              id: `i${++seq}`,
              startTime: (at ?? 0) + n(d.startTime) - min,
              endTime: (at ?? 0) + n(d.endTime) - min,
            }),
          );
      }),
    editPreview: (request: string) => {
      track("editPreview");
      // The mock plans moves only: the item and (unless `linked` is false) its link partners shift together.
      const r = JSON.parse(request) as { op: string; item?: string; start?: number; linked?: boolean };
      const i = r.op === "move" && r.item ? findItem(r.item) : undefined;
      if (!i || !project) return ok({ summary: "", ghosts: [], removed: [], limited: [], refusal: null });
      const delta = Math.max(0, r.start ?? 0) - (i.start ?? 0);
      const moved = project.items.filter((o) => o.id === i.id || (r.linked !== false && i.link && o.link === i.link));
      return ok({
        summary: `move ${i.id}`,
        ghosts: moved.map((o) => ({ id: o.id, trackId: o.trackId, start: (o.start ?? 0) + delta, end: (o.end ?? 0) + delta })),
        removed: [],
        limited: [],
        refusal: null,
      });
    },
    twoUp: (request: string, seq: number | null, _width: number) => {
      const r = JSON.parse(request) as { op: string; item?: string; left?: string; right?: string };
      track(`twoUp:${r.op}`);
      // The mock shows grey frames named after the items at the edit points.
      const frame = (item: string | undefined) => (item ? { item, source: 0, url: MOCK_FRAME } : null);
      const [l, rt] = r.op === "roll" ? [r.left, r.right] : [r.item, r.item];
      return ok({ seq, stale: false, left: frame(l), right: frame(rt), ms: 1 });
    },
    editPlan: (request: string) => {
      const r = JSON.parse(request) as { op: string; item?: string; start?: number; track?: string; linked?: boolean };
      track(`editPlan:${r.op}`);
      control.lastPlan = r;
      if (r.op === "move" && r.item) return commands.moveItem(r.item, r.start ?? 0, r.track ?? null, r.linked ?? null);
      // Other verbs are planned by the native side; the mock records the request and changes nothing.
      return publish();
    },
    trimItem: (id: string, edge: string, time: number | null, _linked: boolean | null) =>
      editProject("trim", () => {
        const i = mock(id);
        if (!i || time === null) return;
        if (edge === "start") {
          const s = Math.min(Math.max(0, time), (i.end ?? 0) - 0.04);
          const trim = Math.max(0, (i.trimStart ?? 0) + (s - (i.start ?? 0)));
          i.trimStart = trim;
          i.start = s;
        } else i.end = Math.max((i.start ?? 0) + 0.04, time);
      }),
    addTrack: (kind: string, name: string) =>
      editProject("add track", (p) => {
        const t = {
          id: `t${++seq}`,
          name,
          kind,
          locked: false,
          visible: true,
          muted: false,
          syncLock: true,
        };
        if (kind === "audio") p.tracks.push(t);
        else p.tracks.unshift(t);
      }),
    renameTrack: (id: string, name: string) =>
      editProject("rename track", (p) => {
        const t = p.tracks.find((x) => x.id === id);
        if (t) t.name = name;
      }),
    reorderTracks: (order: string[]) =>
      editProject("reorder tracks", (p) => {
        p.tracks = order
          .map((id) => p.tracks.find((t) => t.id === id)!)
          .filter(Boolean);
      }),
    openTimeline: () => {
      track("openTimeline");
      if (!project) return fail("invalid_argument", "No project is open.");
      const [width, height] =
        project.aspectRatio === "9:16"
          ? [1080, 1920]
          : project.aspectRatio === "1:1"
            ? [1080, 1080]
            : [1920, 1080];
      timelineOpen = true;
      setSpeed(0);
      Object.assign(state, {
        hasMedia: true,
        frame: 0,
        totalFrames: timelineFrames(),
        frameRate: projectFps(),
      });
      changed();
      return ok<MediaInfo_Serialize>({
        path: project.bundle,
        name: project.name,
        durationSeconds: state.totalFrames / projectFps(),
        width,
        height,
        frameRate: projectFps(),
        totalFrames: state.totalFrames,
        videoCodec: "timeline",
        audioLayout: "stereo mix",
        placeholder: true,
      });
    },
    exportProject: (request: { path: string; height: number; fps: number }) => {
      track(`exportProject:${request.height}p${request.fps}`);
      if (!project) return fail("invalid_argument", "No project is open.");
      if (exportTimer)
        return fail("invalid_argument", "An export is already running.");
      const total = Math.max(
        1,
        Math.round((project.durationSeconds ?? 0) * request.fps),
      );
      let frame = 0;
      const started = Date.now();
      exportTimer = setInterval(() => {
        frame = Math.min(total, frame + Math.ceil(total / 10));
        const done = frame >= total;
        emit("export-progress", {
          fraction: frame / total,
          frame,
          totalFrames: total,
          done,
          error: null,
          path: done ? request.path : null,
          encoder: done ? "mock" : null,
          secondsTaken: done ? (Date.now() - started) / 1000 : null,
        });
        if (done) stopExport();
      }, 30);
      return ok(null);
    },
    peakRange: async (mediaId: string, start: number | null, end: number | null, bins: number) => {
      track("peakRange");
      // A deterministic stand-in for analysed audio: a tone whose level rises and falls with source time.
      const a = start ?? 0;
      const b = end ?? a;
      const n = Math.max(1, Math.min(16384, Math.floor(bins)));
      const data: number[] = [];
      for (let i = 0; i < n; i++) {
        const t = a + ((i + 0.5) * (b - a)) / n;
        const level = 0.15 + 0.6 * Math.abs(Math.sin(t * 1.3)) * (0.6 + 0.4 * Math.sin(t * 7.1));
        for (let c = 0; c < 2; c++) {
          const v = Math.round(Math.min(1, level * (c === 0 ? 1 : 0.8)) * 127);
          data.push(-v, v);
        }
      }
      return ok({ status: "ready", message: null, contentId: `mock-${mediaId}`, channels: 2, bins: n, level: 0, data });
    },
    scrubAudio: async (t: number | null) => {
      track(`scrubAudio:${t}`);
      return ok(null);
    },
    duckPreview: async (request: DuckRequest) => {
      track("duckPreview");
      const plan = mockDuck(request);
      if (typeof plan === "string") return fail("invalid_argument", plan);
      return ok({ source: "level", lines: plan.speech.length, speech: plan.speech, musicItems: plan.items.length, keyframes: plan.items.length * plan.speech.length * 4 });
    },
    duckAudio: (request: DuckRequest) => {
      track("duckAudio");
      const plan = mockDuck(request);
      if (typeof plan === "string") return fail("invalid_argument", plan);
      return editProject(`duck music ${request.depth} dB under dialogue`, () => {
        const ducked = Math.round(100 * Math.pow(10, (request.depth ?? -12) / 20) * 100) / 100;
        for (const id of plan.items) {
          const i = mock(id);
          if (!i) continue;
          const s0 = i.start ?? 0;
          const keyframes = plan.speech.flatMap(([a, b]) => [
            { time: a - (request.attack ?? 0) - s0, value: 100 },
            { time: a - s0, value: ducked },
            { time: b - s0, value: ducked },
            { time: b + (request.release ?? 0) - s0, value: 100 },
          ]);
          const others = ((i.fields.keyframeTracks as Fields[] | undefined) ?? []).filter((t) => t.property !== "volume");
          i.fields.keyframeTracks = [...others, { property: "volume", keyframes }];
          refresh(i);
        }
      });
    },
    // Beat stand-in: audio items whose name has "music" get a beat every 0.5 s and a downbeat every 2 s.
    timelineBeats: async () => {
      track("timelineBeats");
      const items = (project?.items ?? [])
        .filter((i) => i.kind === "audio" && /music/i.test(i.name ?? ""))
        .map((i) => {
          const start = i.start ?? 0;
          const end = i.end ?? 0;
          const beats: number[] = [];
          for (let t = start; t < end - 1e-9; t += 0.5) beats.push(Math.round(t * 1e6) / 1e6);
          return { item: i.id, beats, downbeats: beats.filter((_, k) => k % 4 === 0) };
        });
      return ok({ items, modelMissing: false });
    },
    // Speech clean-up stand-in: items with an amount report `control.denoise`, others "off".
    denoiseStatus: (itemId: string) => {
      const i = mock(itemId);
      if (!i) return fail("not_found", `No item ${itemId}.`);
      const amount = typeof i.fields.denoise === "number" ? i.fields.denoise : 0;
      return ok(amount > 0 ? { ...control.denoise } : { state: "off", progress: null, error: null });
    },
    retryDenoise: (itemId: string) => {
      track("retryDenoise");
      if (!mock(itemId)) return fail("not_found", `No item ${itemId}.`);
      control.denoise = { state: "waiting", progress: null, error: null };
      return ok({ ...control.denoise });
    },
    // Sound sync stand-in: every sound target lines up 1.5 s after the reference starts.
    syncItems: async (request: SyncRequest) => {
      track("syncItems");
      const ref = mock(request.reference);
      if (!ref) return fail("not_found", `No item ${request.reference}.`);
      const sound = (k: string) => k === "video" || k === "audio";
      const targets = request.targets.filter((t) => t !== ref.id).map((id) => ({ id, item: mock(id) }));
      const placed = targets.filter((t) => t.item && sound(t.item.kind));
      if (placed.length === 0) return fail("invalid_argument", "Nothing was synchronised. The selected items have no sound to match.");
      const moved = new Map<string, number>();
      const r = await editProject(`synchronise ${placed.length} item${placed.length === 1 ? "" : "s"}`, () => {
        for (const { item } of placed) {
          if (!item) continue;
          const len = (item.end ?? 0) - (item.start ?? 0);
          const start = (ref.start ?? 0) + 1.5;
          moved.set(item.id, start - (item.start ?? 0));
          item.start = start;
          item.end = start + len;
          refresh(item);
        }
      });
      if (r.status !== "ok") return r;
      const views = targets.map((t) => ({
        item: t.id,
        status: moved.has(t.id) ? "placed" : "unmatched",
        method: moved.has(t.id) ? "audio" : null,
        confidence: moved.has(t.id) ? 0.8 : 0,
        movedBy: moved.get(t.id) ?? null,
        driftPpm: null,
        driftApplied: null,
        reason: moved.has(t.id) ? null : "no sound",
      }));
      const unmatched = views.filter((v) => v.status !== "placed").map((v) => `${v.item}: ${v.reason}`);
      const summary = [`Synchronised ${placed.length} of ${targets.length} item${targets.length === 1 ? "" : "s"}`, ...unmatched].join(" · ");
      return ok({ view: r.data, summary, targets: views });
    },
    requestSkim: async (_mediaId: string) => {
      track("requestSkim");
      return ok(null);
    },
    listTasks: () => {
      track("listTasks");
      return ok(structuredClone(control.tasks));
    },
    cancelTask: (id: number) => {
      track(`cancelTask:${id}`);
      const before = control.tasks.tasks.length;
      control.setTasks({ ...control.tasks, tasks: control.tasks.tasks.filter((t) => t.id !== id) });
      return ok(control.tasks.tasks.length < before);
    },
    pauseTasks: (paused: boolean) => {
      track(`pauseTasks:${paused}`);
      const others = control.tasks.paused.filter((p) => p.reason !== "user");
      const user = paused ? [{ reason: "user", label: "paused by you" }] : [];
      control.setTasks({ ...control.tasks, paused: [...user, ...others] });
      return ok(null);
    },
    runAnyway: (reason: string, on: boolean) => {
      track(`runAnyway:${reason}:${on}`);
      const t = control.tasks;
      const label = t.paused.find((p) => p.reason === reason)?.label ?? reason;
      control.setTasks({
        tasks: t.tasks,
        paused: on ? t.paused.filter((p) => p.reason !== reason) : [...t.paused, { reason, label }],
        runAnyway: on ? [...t.runAnyway, reason] : t.runAnyway.filter((r) => r !== reason),
      });
      return ok(null);
    },
    storageUsage: () => ok(storageView()),
    clearCache: (kind: string) => {
      track(`clearCache:${kind}`);
      const row = control.storage.find((r) => r.kind === kind);
      if (!row) return fail("invalid_argument", `“${kind}” is not a kind of stored data.`);
      if (!project) return fail("not_found", "No project is open.");
      const freed = row.projectBytes;
      row.totalBytes -= freed;
      row.projectBytes = 0;
      const taskKind = { thumbnails: "thumbnail", skim: "skim", proxies: "proxy", transcripts: "captions", waveforms: "audio-analysis" }[kind];
      const cancelled = control.tasks.tasks.filter((t) => t.kind === taskKind).length;
      if (cancelled > 0) control.setTasks({ ...control.tasks, tasks: control.tasks.tasks.filter((t) => t.kind !== taskKind) });
      return ok({ freedBytes: freed, cancelledTasks: cancelled, left: 0, view: storageView() });
    },
    cancelExport: () => {
      track("cancelExport");
      if (exportTimer) {
        stopExport();
        emit("export-progress", {
          fraction: null,
          frame: 0,
          totalFrames: 0,
          done: true,
          error: "Export cancelled.",
          path: null,
          encoder: null,
          secondsTaken: null,
        });
      }
      return ok(null);
    },
    chooseExportPath: (defaultName: string, extension: string | null) => (
      track(`chooseExportPath:${extension ?? "mp4"}`),
      ok<string | null>(`/mock/exports/${defaultName}.${extension ?? "mp4"}`)
    ),
    exportOptions: () => {
      track("exportOptions");
      const c = (id: string, label: string, audioOnly: boolean, videoCodecs: string[], audioCodecs: string[]) => ({
        id,
        label,
        audioOnly,
        available: true,
        videoCodecs,
        audioCodecs,
      });
      const p = (id: string, label: string) => ({ id, label, available: true });
      return ok<ExportOptions>({
        presets: exportPresets(),
        containers: [
          c("mp4", "MP4", false, ["h264", "hevc"], ["aac"]),
          c("mov", "MOV", false, ["h264", "hevc", "prores"], ["aac", "pcm"]),
          c("wav", "WAV", true, [], ["pcm"]),
          c("m4a", "M4A", true, [], ["aac"]),
        ],
        videoCodecs: [
          { id: "h264", label: "H.264", available: true, profiles: [p("high", "High")] },
          { id: "hevc", label: "HEVC", available: false, profiles: [p("main", "Main (8-bit)"), p("main10", "Main 10 (10-bit)")] },
          {
            id: "prores",
            label: "ProRes",
            available: true,
            profiles: [p("hq", "422 HQ"), p("proxy", "422 Proxy"), p("lt", "422 LT"), p("standard", "422"), p("4444", "4444")],
          },
        ],
        audioCodecs: [p("aac", "AAC"), p("pcm", "PCM")],
        loudnessTargets: [-14, -16, -23, -24],
      });
    },
    checkExport: (f: ExportForm_Deserialize) => ok(checkForm(normForm(f))),
    queueExport: (f: ExportForm_Deserialize, path: string) => {
      const form = normForm(f);
      const r = form.range ? `@${form.range[0]}-${form.range[1]}` : "";
      track(`queueExport:${form.container}:${form.video?.codec ?? "audio"}${form.loudness != null ? `:${form.loudness}LUFS` : ""}${r}`);
      if (!project) return fail("invalid_argument", "Open a project first.");
      const c = checkForm(form);
      if (!c.ok) return fail("invalid_argument", c.message ?? "");
      return ok(copyJob(enqueueJob(form, path)));
    },
    // Like the real package job: a destination that exists is refused; the report counts the project's media.
    queuePackage: (f: PackageForm, dest: string | null) => {
      track(`queuePackage:${f.trimToUsed ? "trim" : "whole"}${f.zip ? ":zip" : ""}${f.strict ? ":strict" : ""}`);
      if (!project) return fail("invalid_argument", "Open a project first.");
      const out = dest ?? `/mock/packages/${project.name} package${f.zip ? ".zip" : ""}`;
      if (exportJobsList.some((j) => j.package && j.out === out && j.status === "done"))
        return fail("invalid_argument", `${out} already exists; choose another destination`);
      const job = enqueueJob(exportJobsList[0]?.form ?? normForm({ container: "mp4" } as ExportForm_Deserialize), out);
      job.summary = "Project package";
      job.package = {
        dest: out,
        filesCollected: project.media?.length ?? 0,
        deduplicated: 0,
        missing: [],
        bytesCopied: 1_500_000,
        fontsNotIncluded: [],
      };
      return ok(copyJob(job));
    },
    exportJobs: () => ok(exportJobsList.map(copyJob)),
    cancelExportJob: (id: string) => {
      track(`cancelExportJob:${id}`);
      const j = exportJobsList.find((x) => x.id === id);
      if (!j) return fail("not_found", "That export is no longer in the queue.");
      if (j.status !== "queued" && j.status !== "running")
        return fail("invalid_argument", `This export has already ${j.status}; its file is kept.`);
      j.status = "cancelled";
      j.finishedAt = Date.now();
      return ok(copyJob(j));
    },
    exportAgain: (id: string) => {
      track(`exportAgain:${id}`);
      const j = exportJobsList.find((x) => x.id === id);
      if (!j) return fail("not_found", "That export is no longer listed.");
      return ok(copyJob(enqueueJob(j.form, j.out)));
    },
    clearFinishedExports: () => {
      track("clearFinishedExports");
      const before = exportJobsList.length;
      for (let i = exportJobsList.length - 1; i >= 0; i--)
        if (!["queued", "running"].includes(exportJobsList[i].status)) exportJobsList.splice(i, 1);
      return ok(before - exportJobsList.length);
    },
    saveRangeAsMedia: async (s0: number | null, e0: number | null, replace: boolean) => {
      const start = s0 ?? 0;
      const end = e0 ?? 0;
      track(`saveRangeAsMedia:${start}-${end}${replace ? ":replace" : ""}`);
      if (!project) return fail("invalid_argument", "Open a project first.");
      if (!(end > start)) return fail("invalid_argument", "The range is empty.");
      const n = ++seq;
      const file = `media/rendered/Range ${start}–${end} s.mov`;
      const r = await editProject(
        replace ? `render ${start}–${end} s in place` : `save ${start}–${end} s as media`,
        (p) => {
          p.media.push({
            id: `m_r${n}`,
            name: `Range ${start}–${end} s`,
            path: `${p.bundle}/${file}`,
            kind: "video",
            durationSeconds: end - start,
            width: 1920,
            height: 1080,
            status: "online",
            thumbnail: null,
            skim: null,
            folder: null,
            tags: [],
            subclips: [],
          });
          if (!replace) return;
          const video = new Set(p.tracks.filter((t) => t.kind === "video").map((t) => t.id));
          const kept: ItemView_Serialize[] = [];
          for (const i of p.items) {
            const s0 = i.start ?? 0;
            const e0 = i.end ?? 0;
            if (!video.has(i.trackId) || e0 <= start || s0 >= end) kept.push(i);
            else if (s0 < start) kept.push({ ...i, end: start, fields: { ...(i as MockItem).fields, endTime: start } } as MockItem);
            else if (e0 > end) kept.push({ ...i, start: end, fields: { ...(i as MockItem).fields, startTime: end } } as MockItem);
          }
          p.items = kept;
          const top = p.tracks.find((t) => t.kind === "video" && t.id !== "t_text") ?? p.tracks[0];
          p.items.push(
            fromDetail({ id: `i_r${n}`, trackId: top.id, type: "video", name: `Range ${start}–${end} s`, startTime: start, endTime: end, mediaItemId: `m_r${n}` }),
          );
        },
      );
      if (r.status === "error") return r;
      return ok({ mediaId: `m_r${n}`, file, itemId: replace ? `i_r${n}` : null, replaced: replace, format: "ProRes 422 HQ" });
    },
    revealPath: (path: string) => (track(`revealPath:${path}`), ok(null)),
    compositingStatus: () =>
      ok(
        control.compositing ?? {
          gpuEnabled: true,
          backend: "gpu",
          adapter: "Mock GPU",
          reason: "GPU self-test passed (Mock GPU)",
        },
      ),
    setGpuCompositing: (enabled: boolean) => {
      track(`setGpuCompositing:${enabled}`);
      control.compositing = enabled
        ? {
            gpuEnabled: true,
            backend: "gpu",
            adapter: "Mock GPU",
            reason: "GPU self-test passed (Mock GPU)",
          }
        : {
            gpuEnabled: false,
            backend: "cpu",
            adapter: null,
            reason: "the GPU is turned off in Settings",
          };
      return ok(control.compositing);
    },
    crashReports: () => Promise.resolve(control.crashReports ?? []),
    markCrashReportsSeen: () => {
      for (const r of control.crashReports ?? []) r.seen = true;
      return ok(null);
    },
    readCrashReport: (path: string) => ok(`report ${path}`),
    checkForUpdates: () =>
      ok({
        current: "0.1.0",
        latest: "0.2.0",
        available: true,
        notes: "Faster export.",
        url: "https://example.invalid/download",
        message: null,
      }),
    openUrl: (url: string) => (track(`openUrl:${url}`), ok(null)),
    feedbackInfo: () =>
      ok({
        environment:
          "startup: app dev | OS Browser (64-bit) | arch web | GPU mock | decode mock",
        feedbackUrl: control.feedbackUrl ?? null,
      }),
    // Help → Feedback: drafts kept on this computer (unify-agent-tool-layer).
    feedbackDrafts: () => ok(control.feedbackDrafts.map((d) => ({ ...d }))),
    // Feedback with a window screenshot (feedback_shot.rs): the mock keeps what would be saved.
    feedbackCapture: () => {
      track("feedbackCapture");
      return ok({ width: 200, height: 100 });
    },
    feedbackPreview: (options: ShotOptions) => {
      track(`feedbackPreview:${options.blurViewer ? "blur" : "sharp"}${options.crop ? ":crop" : ""}`);
      return ok("data:image/png;base64,iVBORw0KGgo=");
    },
    feedbackSave: (report: string, screenshot: ShotOptions | null) => {
      track(`feedbackSave:${screenshot ? (screenshot.blurViewer ? "blur" : "sharp") : "text"}`);
      control.savedFeedback = [...(control.savedFeedback ?? []), { report, screenshot }];
      return ok(`/mock/feedback/reports/report-${control.savedFeedback.length}`);
    },
    feedbackDiscard: () => ok(null),
    // Settings → Activity and usage (usage_view.rs): set `control.activityUsage` to show data.
    activityUsage: () =>
      ok(
        control.activityUsage ?? {
          project: null,
          groups: [],
          chats: [],
          total: { inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, costUsd: 0, turns: 0 },
        },
      ),
    saveFeedbackDraft: (id: string, summary: string) => {
      track(`saveFeedbackDraft:${id}`);
      const d = control.feedbackDrafts.find((x) => x.id === id);
      if (!d) return fail("not_found", `no feedback report ${id}`);
      if (!summary.trim()) return fail("invalid_argument", "the summary is empty");
      d.summary = summary.trim();
      d.edited = true;
      d.report = `[${d.category} · ${d.severity}] ${d.summary}
`;
      return ok({ ...d });
    },
    deleteFeedbackDraft: (id: string) => {
      track(`deleteFeedbackDraft:${id}`);
      const n = control.feedbackDrafts.length;
      control.feedbackDrafts = control.feedbackDrafts.filter((x) => x.id !== id);
      return control.feedbackDrafts.length < n
        ? ok(null)
        : fail("not_found", `no feedback report ${id}`);
    },
    // Price cards and the spending limit (unify-agent-tool-layer).
    answerSpend: (quoteId: string, approved: boolean) => {
      track(`answerSpend:${quoteId}:${approved}`);
      const usd = pendingSpend.get(quoteId);
      if (usd === undefined)
        return fail("invalid_argument", "That price card is no longer waiting.");
      pendingSpend.delete(quoteId);
      control.spend.answers[quoteId] = approved;
      if (approved) control.spend.spentUsd += usd;
      emit("spend-settled", quoteId);
      return ok(null);
    },
    spendCap: () => Promise.resolve(control.spendCap),
    setSpendCap: (usd: number | null) => {
      track(`setSpendCap:${usd}`);
      if (usd == null || !Number.isFinite(usd) || usd < 0 || usd > 10_000)
        return fail("invalid_argument", "the spend cap is an amount from $0 to $10,000");
      control.spendCap = Math.round(usd * 100) / 100;
      return ok(control.spendCap);
    },
    // Model catalog settings (extend-ai-generation-actions 1.4): refresh off, no address, no release key.
    catalogSettings: () => ok(catalogView()),
    setCatalogSettings: (settings: generated.ModelCatalogSettings) => {
      track(`setCatalogSettings:${settings.refresh}`);
      if (settings.url && !/^https:\/\//.test(settings.url))
        return fail("invalid_argument", "The catalog address must start with https://");
      catalogSettingsState = { ...settings };
      return ok(catalogView());
    },
    refreshCatalog: () => {
      track("refreshCatalog");
      return ok(
        catalogSettingsState.url || catalogSettingsState.file
          ? "the catalog was not used: the signature does not match a trusted key"
          : "no catalog address or file is set; the embedded catalog is in use",
      );
    },
    // Generation (change 14): a catalog, keys in memory, jobs that finish after a moment.
    generationCatalog: () => Promise.resolve(JSON.stringify(genCatalog())),
    setProviderKey: (provider: string, key: string) => {
      track(`setProviderKey:${provider}`);
      if (key.trim().length < 16)
        return fail("invalid_argument", "That doesn't look like an API key.");
      genKeys.add(provider);
      return ok(JSON.stringify(genCatalog()));
    },
    clearProviderKey: (provider: string) => {
      genKeys.delete(provider);
      return ok(JSON.stringify(genCatalog()));
    },
    testProviderKey: (provider: string) =>
      ok(
        !genKeys.has(provider)
          ? { ok: false, message: "No key is saved." }
          : provider === "fal"
            ? {
                ok: false,
                message:
                  "fal.ai keys can't be tested in advance; it is checked on your first request.",
              }
            : { ok: true, message: "Key works." },
      ),
    planGeneration: (kind: string, request: string) => {
      if (!project) return fail("invalid_argument", "Open a project first.");
      const r = JSON.parse(request) as {
        prompt: string;
        duration?: number | null;
        start?: number | null;
        action?: { kind: string; itemId: string } | null;
      };
      if (r.action) {
        const it = findItem(r.action.itemId);
        if (!it) return fail("invalid_argument", `there is no item ${r.action.itemId}`);
        const secs = Math.max(0, (it.end ?? 0) - (it.start ?? 0));
        const est = Math.round(0.08 * secs * 1000) / 1000;
        const budget = control.projectBudget ?? null;
        const spent = genJobs.filter((j) => j.status !== "failed" && j.status !== "cancelled" && !j.awaiting).reduce((a, j) => a + j.estimateUsd, 0);
        const over = budget != null && spent + est > budget + 1e-9 ? [`the project's spend would be $${(spent + est).toFixed(2)}, above its budget of $${budget.toFixed(2)}`] : [];
        return ok(
          JSON.stringify({
            kind: "video",
            seconds: secs,
            estimateUsd: est,
            trackId: it.trackId,
            start: it.start,
            itemId: "preview",
            model: { id: "fal:topaz-upscale", label: "Topaz video upscale", provider: "fal", priceAsOf: "2026-12-03" },
            budget: { over, projectSpentUsd: spent, projectBudgetUsd: budget },
          }),
        );
      }
      if (!r.prompt?.trim())
        return fail("invalid_argument", "the prompt is empty");
      const audio = kind === "voice" || kind === "music" || kind === "sfx";
      const seconds =
        kind === "voice"
          ? Math.max(1, r.prompt.length / 15)
          : (r.duration ?? (kind === "video" ? 5 : kind === "music" ? 30 : 5));
      const est =
        kind === "image"
          ? 0.025
          : kind === "video"
            ? 0.056 * seconds
            : kind === "voice"
              ? (0.3 * r.prompt.length) / 1000
              : kind === "music"
                ? 0.01 * seconds
                : 0.004 * seconds;
      return ok(
        JSON.stringify({
          kind,
          aspect: project.aspectRatio,
          seconds,
          estimateUsd: Math.round(est * 1000) / 1000,
          trackId: audio ? "t_audio" : "t_overlay",
          start: r.start ?? 0,
          itemId: "preview",
        }),
      );
    },
    startGeneration: (kind: string, request: string) => {
      track(`startGeneration:${kind}`);
      if (!project) return fail("invalid_argument", "Open a project first.");
      const r = JSON.parse(request) as {
        prompt: string;
        start?: number | null;
        duration?: number | null;
        action?: { kind: string; itemId: string; replace?: boolean } | null;
      };
      if (r.action) {
        track(`startAction:${r.action.kind}:${r.action.itemId}${r.action.replace ? ":replace" : ""}`);
        if (!genKeys.has("fal")) return fail("unsupported", "Add your fal.ai API key in Settings → API keys first.");
        const job = {
          id: `g_${++seq}`,
          kind: "video",
          model: "fal:topaz-upscale",
          request: r,
          status: "running",
          progress: 0.1,
          error: null,
          estimateUsd: 0.32,
          createdAt: Date.now(),
        };
        genJobs.unshift(job);
        return ok(JSON.stringify(job));
      }
      const audio = kind === "voice" || kind === "music" || kind === "sfx";
      const provider = audio ? "elevenlabs" : "fal";
      if (!genKeys.has(provider))
        return fail(
          "unsupported",
          `Add your ${provider === "fal" ? "fal.ai" : "ElevenLabs"} API key in Settings → API keys first.`,
        );
      const id = `g_${++seq}`;
      const itemId = `i_gen_${seq}`;
      const start = r.start ?? 0;
      fire(
        editProject(`generate ${kind}: placeholder`, (p) => {
          p.items.push(
            fromDetail({
              id: itemId,
              trackId: audio ? "t_audio" : "t_overlay",
              type: audio ? "audio" : kind === "video" ? "video" : "image",
              startTime: start,
              endTime: start + (r.duration ?? 5),
              name: r.prompt.slice(0, 40),
              pending: true,
              pendingDescription: r.prompt,
            }),
          );
        }),
      );
      const job = {
        id,
        kind,
        model: `${provider}:mock`,
        request: r,
        status: "running",
        progress: 0.1,
        error: null,
        estimateUsd: 0.025,
        createdAt: Date.now(),
      };
      genJobs.unshift(job);
      setTimeout(() => {
        job.status = "succeeded";
        job.progress = 1;
        fire(
          editProject(`generate ${kind}: ${r.prompt.slice(0, 40)}`, () => {
            const it = findItem(itemId);
            if (it) it.pending = false;
          }),
        );
        emit("generation-updated", JSON.stringify(job));
      }, control.generationMs ?? 400);
      return ok(JSON.stringify(job));
    },
    generationJobs: () => ok(JSON.stringify(genJobs)),
    clipActions: (itemId: string) => {
      const it = findItem(itemId);
      if (!it) return fail("invalid_argument", `there is no item ${itemId}`);
      const table: [string, string, string[]][] = [
        ["upscale", "Upscale", ["video"]],
        ["reframe", "Reframe / extend", ["video"]],
        ["lipsync", "Lip sync", ["video"]],
        ["edit", "Edit with a prompt", ["video"]],
        ["rerun", "Rerun", ["video", "image", "audio"]],
        ["enhance", "Enhance draft", ["video", "image"]],
        ["v2sfx", "Sound effects for this clip", ["video"]],
        ["v2music", "Music for this clip", ["video"]],
        ["dub", "Dub", ["video", "audio"]],
        ["cleanup", "Clean up voice", ["video", "audio"]],
        ["voicechange", "Change voice", ["video", "audio"]],
        ["voiceclone", "Clone this voice", ["video", "audio"]],
      ];
      const needs = (a: string[]) =>
        a.length === 1 ? "needs a video clip" : a.length === 2 && a[1] === "audio" ? "needs a clip with sound" : "needs a video, image or audio clip";
      return ok(
        JSON.stringify(
          table.map(([kind, label, accepts]) => {
            const reason = !accepts.includes(it.kind)
              ? needs(accepts)
              : kind === "rerun" || kind === "enhance"
                ? "the clip was not generated"
                : undefined;
            return { kind, label, available: !reason, reason, models: kind === "upscale" ? ["fal:topaz-upscale"] : [`fal:${kind}`] };
          }),
        ),
      );
    },
    answerWaitingGeneration: (id: string, approve: boolean) => {
      track(`answerWaitingGeneration:${id}:${approve}`);
      const j = genJobs.find((x) => x.id === id);
      if (!j?.awaiting) return fail("invalid_argument", "That job is not waiting for confirmation.");
      j.awaiting = null;
      if (approve) j.status = "running";
      else {
        j.status = "cancelled";
        j.error = "declined: the person did not confirm this spend" as unknown as null;
      }
      emit("generation-updated", JSON.stringify(j));
      return ok(JSON.stringify(j));
    },
    generationLedger: () => {
      if (!project) return ok(JSON.stringify({ project: null, entries: [] }));
      const entries = genJobs.map((j) => ({
        jobId: j.id,
        kind: j.kind,
        model: j.model,
        status: j.awaiting ? "needsConfirmation" : j.status === "succeeded" ? "done" : j.status,
        estimateUsd: j.estimateUsd,
        by: "you",
        createdAt: j.createdAt,
      }));
      const spent = entries.filter((e) => ["done", "queued", "running"].includes(e.status)).reduce((a, e) => a + e.estimateUsd, 0);
      return ok(
        JSON.stringify({
          project: project.name,
          entries,
          spentUsd: Math.round(spent * 1000) / 1000,
          notBilledUsd: 0,
          budgetUsd: control.projectBudget ?? null,
          sessionCapUsd: control.spendCap,
          usage: [{ provider: "fal.ai", url: "https://fal.ai/dashboard/usage-billing" }],
        }),
      );
    },
    setProjectBudget: (v: number | null) => {
      track(`setProjectBudget:${v}`);
      if (v != null && (!Number.isFinite(v) || v < 0)) return fail("invalid_argument", "A project budget is an amount from $0 to $100,000.");
      control.projectBudget = v == null ? null : Math.round(v * 100) / 100;
      return ok(control.projectBudget);
    },
    cloneVoiceFromClip: (itemId: string, name: string, consent: boolean) => {
      track(`cloneVoiceFromClip:${itemId}:${consent}`);
      if (!consent)
        return fail("invalid_argument", "Cloning a voice needs your confirmation that you have the right to use this voice; nothing was uploaded.");
      return ok(JSON.stringify({ id: "v_clip_clone", name }));
    },
    cancelGeneration: (id: string) => {
      const j = genJobs.find((x) => x.id === id);
      if (j && j.status === "running") j.status = "cancelled";
      return ok(null);
    },
    cloneVoice: (name: string, mediaId: string, start: number | null, end: number | null, consent: boolean) => {
      track(`cloneVoice:${name}:${mediaId}:${start ?? 0}:${end ?? 0}`);
      if (!consent) return fail("invalid_argument", "Confirm that you are the speaker or have their permission to clone this voice.");
      if (!genKeys.has("elevenlabs")) return fail("invalid_argument", "Add your ElevenLabs API key in Settings → API keys.");
      if ((end ?? 0) - (start ?? 0) < 10) return fail("invalid_argument", "A voice clone needs at least 10 seconds of clear speech.");
      return ok(JSON.stringify({ id: `v_clone_${name.toLowerCase().replace(/\W+/g, "_")}`, name, category: "cloned" }));
    },
    listVoices: () =>
      genKeys.has("elevenlabs")
        ? ok(
            JSON.stringify([
              { id: "v_narrator", name: "Narrator" },
              { id: "v_bright", name: "Bright" },
            ]),
          )
        : fail(
            "invalid_argument",
            "Add your ElevenLabs API key in Settings → API keys.",
          ),
    reportUiState: (ui: { selection: string[]; viewer: string }) => (
      track(`reportUiState:${ui.viewer}:${ui.selection.length}`),
      ok(null)
    ),
    timelineFormats: () =>
      Promise.resolve(
        [
          ["fcpxml", "FCPXML (Final Cut Pro, DaVinci Resolve)"],
          ["xml", "XML (Premiere Pro, Final Cut Pro 7)"],
          ["edl", "EDL (CMX3600)"],
          ["otio", "OpenTimelineIO"],
        ].map(([id, label]) => ({ id, label, extension: id })),
      ),
    // A rough version of the core's report: item types timeline files can't hold, and what an EDL drops.
    fcpxmlTargets: () =>
      Promise.resolve([
        { id: "resolve", label: "DaVinci Resolve", versions: ["1.10", "1.11", "1.12"] },
        { id: "fcp", label: "Final Cut Pro", versions: ["1.10", "1.11", "1.12", "1.13", "1.14"] },
      ]),
    exportTimeline: (
      format: string,
      fps: number | null,
      target: string | null,
      version: string | null,
      path: string | null,
      preview: boolean,
    ) => {
      track(`exportTimeline${preview ? "Report" : ""}:${format}@${fps}`);
      if (target) track(`timelineTarget:${target}@${version}`);
      if (!project) return fail("invalid_argument", "Open a project first.");
      const omitted: { kind: string; count: number; reason: string }[] = [];
      const omit = (kind: string, count: number, reason: string) => {
        if (count) omitted.push({ kind, count, reason });
      };
      const items = project.items;
      const kinds: [string, string, string][] = [
        [
          "caption",
          "captions",
          "timeline files have no caption track; captions stay in the project",
        ],
        [
          "code",
          "motion graphics",
          "they are drawn by OpenVideoEditor and have no equivalent in other editors",
        ],
        [
          "shader",
          "shader layers",
          "they are drawn by OpenVideoEditor and have no equivalent in other editors",
        ],
        [
          "adjustment",
          "adjustment layers",
          "adjustment layers are not written to timeline files yet",
        ],
      ];
      for (const [kind, label, reason] of kinds)
        omit(label, items.filter((i) => i.kind === kind).length, reason);
      omit(
        "placeholders",
        items.filter((i) => i.pending).length,
        "they have no media yet",
      );
      if (format === "edl")
        omit(
          "titles",
          items.filter((i) => i.kind === "text").length,
          "an EDL has no titles",
        );
      const moving = items.filter((i) => i.transitionIn || i.transitionOut);
      const notCarried = moving.length ? ["transitions"] : [];
      const lost = moving.length
        ? [
            {
              property: "transitions",
              count: moving.length,
              items: moving.slice(0, 3).map((i) => i.name),
            },
          ]
        : [];
      const report = { omitted, notCarried, lost };
      if (preview) return ok({ path: null, report });
      return ok({
        path: path ?? `/mock/exports/${project.name}.${format}`,
        report,
      });
    },
    // Like the real import: tracks named "Imported …" above the existing ones, one clip per imported track here.
    importTimeline: (path: string | null, fps: number | null) => {
      track(`importTimeline:${path ?? "dialog"}@${fps}`);
      if (!project) return fail("invalid_argument", "Open a project first.");
      fire(
        editProject("import timeline", (p) => {
          const id = `t_imp_${++seq}`;
          p.tracks.unshift({
            id,
            name: "Imported V1",
            kind: "video",
            locked: false,
            visible: true,
            muted: false,
            syncLock: true,
          });
          p.items.push({
            id: `i_imp_${seq}`,
            trackId: id,
            kind: "video",
            name: "Imported clip",
            start: 0,
            end: 4,
            trimStart: 0,
            mediaId: null,
            pending: true,
            hidden: false,
            muted: false,
            text: null,
            transitionIn: 0,
            transitionOut: 0,
            speed: 1,
            link: null,
          });
        }),
      );
      return ok({
        project: clone(project),
        tracks: 1,
        clips: 1,
        mediaAdded: 0,
        missing: ["Imported clip"],
      });
    },
    removeTrack: (id: string) =>
      editProject("remove track", (p) => {
        p.tracks = p.tracks.filter((t) => t.id !== id);
        p.items = p.items.filter((i) => i.trackId !== id);
      }),
    // Effects, transitions, layouts and colour (change 12). Previews are flat swatches here; the app renders them.
    fxCatalog: () => (track("fxCatalog"), ok(fxCatalogJson)),
    fxPreview: (kind: string, id: string) => {
      track(`fxPreview:${kind}:${id}`);
      let h = 0;
      for (const c of `${kind}${id}`) h = (h * 31 + c.charCodeAt(0)) >>> 0;
      const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><defs><linearGradient id="g"><stop offset="0" stop-color="hsl(${h % 360},70%,55%)"/><stop offset="1" stop-color="hsl(${(h >> 9) % 360},70%,35%)"/></linearGradient></defs><rect width="160" height="90" fill="url(#g)"/></svg>`;
      return ok(`data:image/svg+xml;base64,${btoa(svg)}`);
    },
    importLut: (path: string | null) => {
      track(`importLut:${path ?? "dialog"}`);
      const name = (path ?? "/mock/Imported look.cube")
        .split(/[\\/]/)
        .pop()!
        .replace(/[^A-Za-z0-9_-]+/g, "-")
        .replace(/-cube$/, "");
      return ok<string | null>(`luts/${name}.cube`);
    },
    // The mock frame is a green screen with the subject in the middle third: points left of 10 % are outside the
    // layer, points in the middle third sample the subject, the rest the screen.
    sampleKeyColor: async (itemId: string, effectId: string, time: number | null, rectIn: (number | null)[]) => {
      const rect = rectIn.map((v) => v ?? 0);
      const sample = (outside: boolean, color: number[] | null, project: ProjectView_Serialize | null) =>
        ok({ outside, color, project });
      track(`sampleKeyColor:${itemId}:${effectId}:${time}:${rect.map((v) => v.toFixed(2)).join(",")}`);
      const [x0, y0, x1, y1] = rect;
      if (x1 < 0.1) return sample(true, null, null);
      const mid = (x0 + x1) / 2 > 0.33 && (x0 + x1) / 2 < 0.66 && (y0 + y1) / 2 > 0.33 && (y0 + y1) / 2 < 0.66;
      const color = mid ? [0.8, 0.125, 0.125] : [0.12, 0.72, 0.22];
      const r = await editProject("sample key colour", () => {
        const i = mock(itemId);
        if (!i) return;
        const list = ((i.fields.effects as Fields[] | undefined) ?? []).map((e) =>
          e.id === effectId ? { ...e, keyColor: color } : e,
        );
        i.fields.effects = list;
      });
      if (r.status === "error") return r;
      return sample(false, color, r.data);
    },
    matchColor: (
      itemId: string,
      referenceTime: number | null,
      strength: number | null,
    ) =>
      editProject("match colour", () => {
        track(`matchColor:${itemId}:${referenceTime ?? 0}:${strength ?? 1}`);
        const i = mock(itemId);
        if (!i) return;
        const g = (i.fields.colorGrade as Fields | undefined) ?? {};
        const { match: _match, ...rest } = g;
        void _match;
        const w = (r: number, gg: number, b: number) => ({ r, g: gg, b, y: 0 });
        i.fields.colorGrade = {
          ...rest,
          wheels: {
            lift: w(0, 0, 0),
            gamma: w(0, 0, 0),
            gain: w(0.08, 0.01, -0.06),
            offset: w(0.02, 0, -0.03),
          },
        };
      }),
    setScope: (scope: string | null) => {
      track(`setScope:${scope ?? "none"}`);
      return ok(null);
    },
    // A new scope grid whenever the project changes (the engine re-renders the paused frame on every edit).
    scopeFrame: (since: number | null) => {
      const seq = project?.rev ?? 0;
      if (since != null && seq <= since) return ok(null);
      return ok({ seq, scope: "waveform", ptsUs: 0, width: 256, height: 256, data: btoa("\u0000".repeat(65536)) });
    },
    // The viewer overlay (add-viewer-interaction-and-text-fills): see overlay/overlayMock.ts.
    viewerGeometry: (time: number | null) => {
      if (!project) return fail("invalid_argument", "No project is open.");
      return ok(mockGeometry(project, (id) => mock(id)?.fields, time ?? 0));
    },
    viewerPick: (time: number | null, x: number | null, y: number | null) => {
      track(`viewerPick:${(time ?? 0).toFixed(2)}:${(x ?? 0).toFixed(2)}:${(y ?? 0).toFixed(2)}`);
      if (!project) return fail("invalid_argument", "No project is open.");
      return ok(mockPick(mockGeometry(project, (id) => mock(id)?.fields, time ?? 0), x ?? 0, y ?? 0));
    },
    viewerFullscreen: (on: boolean) => {
      track(`viewerFullscreen:${on}`);
      return ok(null);
    },
    viewerPreview: (preview: ViewerPreview | null) => {
      track(preview ? `viewerPreview:${preview.itemId}:${preview.setJson}` : "viewerPreview:none");
      return ok(null);
    },
    colorScopes: (time: number | null) => {
      track(`colorScopes:${time ?? 0}`);
      const bins = (shift: number) =>
        Array.from({ length: 64 }, (_, i) =>
          Math.exp(-(((i - 32 - shift) / 14) ** 2)),
        );
      return ok([bins(6), bins(0), bins(-6), bins(1)]);
    },
    agentStatus: () => ok(agentStatus()),
    agentSetKey: (key: string) => {
      if (!/^sk-ant-[\w-]{8,}$/.test(key.trim()))
        return fail(
          "invalid_argument",
          "That doesn't look like an Anthropic API key (they start with sk-ant-).",
        );
      control.agent.hasKey = true;
      return ok(agentStatus());
    },
    agentClearKey: () => {
      control.agent.hasKey = false;
      return ok(agentStatus());
    },
    agentSetModel: (model: string) => {
      if (!MODELS.some((m) => m.id === model))
        return fail("invalid_argument", "Unknown model.");
      agentModel = model;
      return ok(agentStatus());
    },
    agentSetLimits: (limits: AgentLimits_Deserialize) => {
      const caps = [limits.turnCapUsd, limits.projectMonthCapUsd];
      if (caps.some((c) => c != null && !(c > 0)))
        return fail(
          "invalid_argument",
          "A spend cap must be more than $0 (leave it empty for no cap).",
        );
      if (limits.maxRequests < 1 || limits.maxMinutes < 1)
        return fail(
          "invalid_argument",
          "Max requests and minutes per turn must be at least 1.",
        );
      agentLimits = {
        turnCapUsd: limits.turnCapUsd ?? null,
        projectMonthCapUsd: limits.projectMonthCapUsd ?? null,
        maxRequests: limits.maxRequests,
        maxMinutes: limits.maxMinutes,
      };
      return ok(agentStatus());
    },
    agentCheckKey: () =>
      ok(
        !control.agent.hasKey
          ? { ok: false, message: "No key is saved." }
          : control.agent.keyWorks === false
            ? {
                ok: false,
                message:
                  "The Anthropic API key was rejected. Check the key in the assistant settings.",
              }
            : { ok: true, message: "Key works." },
      ),
    agentUsage: (chatId: string | null) => {
      const all = [...chats.values()].flatMap((c) => c.items);
      const total = spendOf(all);
      return ok({
        chat: chatId && chats.has(chatId) ? spendOf(chats.get(chatId)!.items) : null,
        project: total,
        month: total,
        monthCapUsd: agentLimits.projectMonthCapUsd,
      });
    },
    agentUndoTurn: (chatId: string, turnId: string) => {
      const row = chats
        .get(chatId)
        ?.items.find((i) => i.role === "changes" && i.id === turnId);
      if (!row?.review) return fail("not_found", "That turn made no changes.");
      if (row.review.undone)
        return fail("invalid_argument", "This turn is already undone.");
      const ids = row.review.changedIds;
      row.review.undone = true;
      return editProject(
        "undo the assistant's turn (1 change)",
        (p) => {
          p.items = p.items.filter((i) => !ids.includes(i.id));
        },
        "undo",
      );
    },
    agentChats: () =>
      ok(
        [...chats.entries()]
          .sort((a, b) => b[1].updatedAt - a[1].updatedAt)
          .map(([id, c]) => ({ id, title: c.title, updatedAt: c.updatedAt })),
      ),
    agentChat: (id: string) => {
      const c = chats.get(id);
      return c
        ? ok(JSON.parse(JSON.stringify(c.items)) as ChatItem_Serialize[])
        : fail("not_found", "That conversation no longer exists.");
    },
    agentSend: (chatId: string | null, text: string) => {
      if (!control.agent.hasKey && !localAgentName())
        return fail(
          "invalid_argument",
          "Add an Anthropic API key to use the assistant.",
        );
      if (!project) return fail("invalid_argument", "Open a project first.");
      if (turn)
        return fail(
          "invalid_argument",
          "The assistant is still working on the last message.",
        );
      const id = chatId ?? `c_${++seq}`;
      const cap = agentLimits.projectMonthCapUsd;
      const spent = spendOf([...chats.values()].flatMap((c) => c.items))
        .costUsd ?? 0;
      if (cap != null && spent >= cap)
        return fail(
          "invalid_argument",
          `This project reached its monthly assistant spend cap of $${cap.toFixed(2)} (≈$${spent.toFixed(2)} spent this month). Raise "Spend cap per project per month" in Settings → Assistant to continue.`,
        );
      if (!chats.has(id))
        chats.set(id, {
          title: text.split("\n")[0].slice(0, 60),
          updatedAt: Date.now(),
          items: [],
        });
      const turnId = `u_${++seq}`;
      chats.get(id)!.items.push({ ...item("user", text), mentions: pendingMentions });
      pendingMentions = [];
      turn = { stop: false };
      setTimeout(() => fire(runTurn(id, turnId)), 0);
      return ok({ chatId: id, notices: [] });
    },
    // Mentions resolve as the native side does: chips for the log, at most 5 images with a notice naming the rest.
    agentSendContext: (chatId: string | null, text: string, mentions: MentionInput[]) => {
      control.agent.sent = mentions;
      const chips: MentionChip[] = [];
      const notices: string[] = [];
      let images = 0;
      const leftOut: string[] = [];
      for (const m of mentions) {
        const media = m.kind === "media" ? project?.media.find((x) => x.id === m.id) : undefined;
        const it = m.kind === "item" ? project?.items.find((x) => x.id === m.id) : undefined;
        if ((m.kind === "media" && !media) || (m.kind === "item" && !it)) {
          notices.push(`${m.id} is no longer on the timeline, so it was not mentioned.`);
          continue;
        }
        const image = media?.kind === "image" && images < 5;
        if (media?.kind === "image" && !image) leftOut.push(media.name);
        if (image) images++;
        const label =
          m.kind === "range"
            ? `${(m.start ?? 0).toFixed(2)}–${(m.end ?? 0).toFixed(2)} s`
            : m.kind === "skill"
              ? (m.id ?? "")
              : (media?.name ?? it?.name ?? m.id ?? "");
        chips.push({ kind: m.kind, label, ids: m.id ? [m.id] : [], image });
      }
      if (leftOut.length)
        notices.push(
          `Only 5 images can be attached to one message. Not attached: ${leftOut.map((n) => `“${n}”`).join(", ")}. They are still mentioned by name.`,
        );
      pendingMentions = chips;
      const r = commands.agentSend(chatId, text);
      return r.then((x) =>
        x.status === "ok" ? { status: "ok" as const, data: { chatId: x.data.chatId, notices } } : x,
      );
    },
    agentStop: () => {
      if (turn) {
        turn.stop = true;
        turn.answer?.("(stopped)");
      }
      return ok(null);
    },
    agentAnswer: (_questionId: string, answer: string) => {
      if (!turn?.answer)
        return fail("invalid_argument", "That question was already answered.");
      turn.answer(answer);
      turn.answer = undefined;
      return ok(null);
    },
    // Captions: simulated speech models, auto captions from a fixed transcript, and the style list.
    captionModels: () =>
      ok(
        CAPTION_MODELS.map(([id, label, sizeMb]) => ({
          id,
          label,
          sizeMb,
          installed: control.captions.installed.includes(id),
          default: id === "base",
        })),
      ),
    captionPresets: () => Promise.resolve(JSON.stringify(MOCK_CAPTION_PRESETS)),
    // Gallery previews: the native side renders frames with the export renderer; the mock returns two tiny frames.
    captionPreview: (presetId: string, aspect: string) => {
      track(`captionPreview:${presetId}:${aspect}`);
      return ok(["data:image/png;base64,iVBORw0KGgo=", "data:image/png;base64,iVBORw0KGgp="]);
    },
    // Settings → Storage: the speech models as local models in the model store.
    localModels: () =>
      ok({
        root: "C:/Users/you/AppData/Roaming/dev.openvideoeditor.app/models",
        freeBytes,
        models: CAPTION_MODELS.map(([short, label]) => {
          const installed = control.captions.installed.includes(short);
          return {
            id: `whisper-${short}`,
            purpose: `Speech to text for captions (${label.toLowerCase()})`,
            licence: "MIT",
            bytes: MODEL_BYTES[short],
            installed,
            location: installed
              ? `C:/Users/you/AppData/Roaming/dev.openvideoeditor.app/models/whisper-${short}/ggml-1`
              : null,
            inUse:
              installed && captionJob !== null && captionJobModel === short,
            host: "huggingface.co",
            downloadBytes: MODEL_BYTES[short],
          };
        }).concat([
          {
            ...RUNTIME,
            installed: control.runtime.installed,
            location: control.runtime.installed
              ? "C:/Users/you/AppData/Roaming/dev.openvideoeditor.app/models/onnxruntime/1.32.0"
              : null,
            inUse: false,
          },
        ]),
      }),
    installLocalModel: (id: string) => {
      track(`installLocalModel:${id}`);
      // Speech models install through the same store as the app's (one step, then finished).
      const speech = CAPTION_MODELS.find(([short]) => `whisper-${short}` === id);
      if (speech) {
        const total = MODEL_BYTES[speech[0]];
        setTimeout(() => {
          if (!control.captions.installed.includes(speech[0])) control.captions.installed.push(speech[0]);
          emit("local-model-install-progress", {
            id,
            host: "huggingface.co",
            doneBytes: total,
            totalBytes: total,
            finished: true,
            error: null,
          });
        }, control.captions.stepMs);
        return ok(null);
      }
      if (id !== RUNTIME.id)
        return fail("invalid_argument", `unknown model "${id}"`);
      if (runtimeDownload)
        return fail("invalid_argument", `${id} is already downloading`);
      const total = RUNTIME.downloadBytes;
      const progress = (done: number, finished: boolean, error: string | null) =>
        emit("local-model-install-progress", {
          id,
          host: RUNTIME.host,
          doneBytes: done,
          totalBytes: total,
          finished,
          error,
        });
      progress(0, false, null);
      let step = 0;
      runtimeDownload = setInterval(() => {
        step += 1;
        if (step < 4) return progress((total * step) / 4, false, null);
        if (runtimeDownload) clearInterval(runtimeDownload);
        runtimeDownload = null;
        control.runtime.installed = true;
        freeBytes -= RUNTIME.bytes;
        progress(total, true, null);
      }, control.runtime.stepMs);
      return ok(null);
    },
    // The Transcript panel: the registry tools as the app runs them (get_transcript, search_transcript, find_fillers,
    // remove_words, remove_silence), over `control.transcript`.
    transcriptQuery: (tool: string, args: string) => {
      track(`transcriptQuery:${tool}`);
      const a = JSON.parse(args) as Record<string, unknown>;
      const t = transcriptOf();
      const rev = project?.rev ?? 0;
      if (tool === "get_transcript")
        return ok(JSON.stringify({ rev, words: t.words, totalWords: t.words.length, offset: 0, nextOffset: null, untranscribed: [] }));
      if (tool === "search_transcript") {
        const want = (typeof a.phrase === "string" ? a.phrase : "").split(/\s+/).map(foldWord).filter(Boolean);
        const folded = t.words.map((w) => foldWord(w.text));
        const hits = [];
        for (let k = 0; want.length && k + want.length <= t.words.length; k++) {
          if (want.every((x, j) => folded[k + j] === x)) {
            const ws = t.words.slice(k, k + want.length);
            hits.push({ mediaId: ws[0].mediaId, text: ws.map((w) => w.text).join(" "), sourceStart: ws[0].sourceStart, sourceEnd: ws[ws.length - 1].sourceEnd, wordIds: ws.map((w) => w.id), uses: [{ clipId: ws[0].clipId, start: ws[0].start, end: ws[ws.length - 1].end }] });
          }
        }
        return ok(JSON.stringify({ rev, phrase: a.phrase, hits, untranscribed: 0 }));
      }
      if (tool === "find_fillers")
        return ok(JSON.stringify({ rev, fillers: t.words.filter((w) => w.filler || w.contextFiller).map((w) => ({ kind: "word", id: w.id, text: w.text, start: w.start, end: w.end, selected: w.filler && !w.contextFiller, context: w.contextFiller })) }));
      if (tool === "remove_words") {
        const ids = (a.ids as string[] | undefined) ?? [];
        const missing = ids.filter((id) => !t.words.some((w) => w.id === id));
        if (missing.length) return fail("invalid_argument", `these words are not on the timeline: ${missing.join(", ")}`);
        const words = t.words.filter((w) => ids.includes(w.id));
        return ok(JSON.stringify({ rev, dryRun: true, summary: `remove ${ids.length} word${ids.length === 1 ? "" : "s"}`, removedWords: ids, ranges: words.map((w) => ({ clipId: w.clipId, start: w.start, end: w.end, wordIds: [w.id] })), diff: `--- timeline.tsx\n+++ timeline.tsx\n@@ -1,1 +1,1 @@\n-${words.map((w) => w.text).join(" ")}\n+` }));
      }
      if (tool === "remove_silence") {
        const total = t.pauses.reduce((s, p) => s + p.end - p.start, 0);
        return ok(JSON.stringify({ rev, dryRun: true, speechFound: true, changed: false, summary: `remove dead air (${t.pauses.length} cuts, ${total.toFixed(1)} s)`, ranges: t.pauses.map((p) => ({ clipId: "", start: p.start, end: p.end, wordIds: [] })), diff: t.pauses.length ? "--- timeline.tsx\n+++ timeline.tsx\n@@ -1,1 +1,1 @@\n-gap\n+" : "" }));
      }
      return fail("invalid_argument", `${tool} is not a transcript tool`);
    },
    // Subtitle files: import adds one caption per line of `control.subtitles` on a new track (one revision);
    // export needs captions.
    importSubtitlesFile: (path: string | null) => {
      track(`importSubtitlesFile:${path ?? "dialog"}`);
      return editProject("import subtitles", (p) => {
        const id = `t_sub${++seq}`;
        p.tracks.push({ id, name: "Subtitles", kind: "caption", order: p.tracks.length, locked: false, visible: true, muted: false } as unknown as (typeof p.tracks)[number]);
        for (const [k, line] of ["First imported line", "Second imported line"].entries())
          p.items.push(fromDetail({ id: `i${++seq}`, trackId: id, type: "caption", name: "Caption", startTime: k * 2, endTime: k * 2 + 1.5, captionText: line, captionSegments: [{ id: "s1", text: line, startTime: 0, endTime: 1.5 }] }));
      });
    },
    exportSubtitlesFile: (format: string, path: string | null, words: boolean) => {
      track(`exportSubtitlesFile:${format}:${words}`);
      if (!project?.items.some((i) => i.kind === "caption")) return fail("invalid_argument", "there are no captions to export");
      return ok(path ?? `/mock/captions.${format}`);
    },
    // The Speakers section: the speaker tools over `control.speakers`; the state lives in the project, so undo
    // restores it.
    speakersView: () => {
      track("speakersView");
      const st = (project as { mockSpeakers?: MockControl["speakers"]["found"] } | null)?.mockSpeakers ?? { speakers: [], media: {} };
      const media: Record<string, { identified: boolean; ranges: [number, number, string][] }> = {};
      for (const m of project?.media ?? []) media[m.id] = { identified: !!st.media[m.id], ranges: st.media[m.id] ?? [] };
      return ok(
        JSON.stringify({
          rev: project?.rev ?? 0,
          speakers: st.speakers,
          media,
          model: { id: "campplus-voxceleb", installed: control.speakers.modelInstalled, runtimeInstalled: control.runtime.installed, downloadBytes: 29596979, host: "github.com", licence: "Apache-2.0" },
        }),
      );
    },
    speakersEdit: (tool: string, args: string) => {
      track(`speakersEdit:${tool}`);
      const a = JSON.parse(args) as Record<string, string | number | boolean | undefined>;
      type St = MockControl["speakers"]["found"];
      const copy = (v: St): St => JSON.parse(JSON.stringify(v)) as St;
      const cur = (): St => copy((project as { mockSpeakers?: St } | null)?.mockSpeakers ?? { speakers: [], media: {} });
      const put = (summary: string, f: (st: St) => void) =>
        editProject(summary, (pv) => {
          const st = cur();
          f(st);
          (pv as { mockSpeakers?: St }).mockSpeakers = st;
        });
      const has = (id: unknown) => cur().speakers.some((x) => x.id === id);
      if (tool === "identify_speakers") {
        if (!control.speakers.modelInstalled) return fail("unsupported", "The speaker model is not installed.");
        return put("identify speakers", (st) => {
          const found = copy(control.speakers.found);
          for (const sp of found.speakers) if (!st.speakers.some((x) => x.id === sp.id)) st.speakers.push(sp);
          for (const [m, r] of Object.entries(found.media)) if (a.redo || !st.media[m]) st.media[m] = r;
        });
      }
      if (tool === "update_speaker") {
        if (!has(a.id)) return fail("invalid_argument", `no speaker ${String(a.id)}`);
        return put(a.name ? `rename speaker ${String(a.id)}` : `recolour speaker ${String(a.id)}`, (st) => {
          const sp = st.speakers.find((x) => x.id === a.id);
          if (sp && typeof a.name === "string") sp.name = a.name;
          if (sp && typeof a.color === "string") sp.color = a.color;
        });
      }
      if (tool === "merge_speakers") {
        for (const id of [a.from, a.into]) if (!has(id)) return fail("invalid_argument", `no speaker ${String(id)}`);
        return put(`merge speaker ${String(a.from)} into ${String(a.into)}`, (st) => {
          for (const [m, r] of Object.entries(st.media))
            if (!a.media || a.media === m) st.media[m] = r.map(([x, y, s]) => [x, y, s === a.from ? String(a.into) : s]);
          if (!a.media) st.speakers = st.speakers.filter((x) => x.id !== a.from);
        });
      }
      if (tool === "split_speaker") {
        if (!has(a.id)) return fail("invalid_argument", `no speaker ${String(a.id)}`);
        return put(`split speaker ${String(a.id)}`, (st) => {
          const id = `S${st.speakers.length + 1}`;
          st.speakers.push({ id, name: id, color: "#30a46c" });
          const r = st.media[String(a.media)] ?? [];
          const mine = r.filter((x) => x[2] === a.id);
          const half = mine.slice(Math.ceil(mine.length / 2));
          st.media[String(a.media)] = r.map((x) => (half.includes(x) ? [x[0], x[1], id] : x));
        });
      }
      return fail("invalid_argument", `${tool} is not a speaker action`);
    },
    // The media panel: search returns `control.mediaSearch.result`; organise applies the steps to the mock media.
    mediaSearch: (args: string) => {
      track(`mediaSearch:${(JSON.parse(args) as { scope?: string }).scope ?? "all"}`);
      return ok(JSON.stringify(control.mediaSearch.result));
    },
    mediaIndexStatus: () => {
      track("mediaIndexStatus");
      return ok(control.mediaSearch.status);
    },
    mediaOrganize: (ops: string) => {
      const steps = JSON.parse(ops) as Record<string, unknown>[];
      track(`mediaOrganize:${steps.map((o) => o.op).join(",")}`);
      return editProject("organise media", (p) => {
        for (const o of steps) {
          const ids = ([] as unknown[]).concat(o.media ?? []).map(String);
          const media = p.media.filter((m) => ids.includes(m.id) || ids.includes(m.name));
          for (const m of media) {
            if (o.op === "move") m.folder = (o.folder as string) || null;
            if (o.op === "tag") m.tags = [...new Set([...m.tags, ...((o.add as string[]) ?? [])])];
            if (o.op === "saveSubclip")
              m.subclips = [
                ...m.subclips,
                { id: `s${m.subclips.length + 1}`, name: typeof o.name === "string" ? o.name : "Subclip", start: Number(o.in), end: Number(o.out) },
              ];
          }
        }
      });
    },
    transcriptCut: (tool: string, args: string) => {
      track(`transcriptCut:${tool}`);
      const a = JSON.parse(args) as Record<string, unknown>;
      const t = { ...transcriptOf() };
      const cut = (ranges: { start: number; end: number }[], summary: string) =>
        editProject(summary, (pv) => {
          for (const r of [...ranges].sort((x, y) => y.start - x.start)) {
            const len = r.end - r.start;
            t.words = t.words.filter((w) => w.end <= r.start || w.start >= r.end).map((w) => (w.start >= r.end ? { ...w, start: w.start - len, end: w.end - len } : w));
            t.pauses = t.pauses.filter((p) => p.end <= r.start || p.start >= r.end);
          }
          (pv as { mockTranscript?: MockControl["transcript"] }).mockTranscript = t;
        });
      if (tool === "remove_words") {
        const ids = (a.ids as string[] | undefined) ?? [];
        const ranges = t.words.filter((w) => ids.includes(w.id)).map((w) => ({ start: w.start, end: w.end }));
        if (!ranges.length) return fail("invalid_argument", "nothing selected");
        return cut(ranges, `remove ${ids.length} word${ids.length === 1 ? "" : "s"}`);
      }
      if (tool === "remove_silence") return cut([...t.pauses], `remove dead air (${t.pauses.length} cuts)`);
      return fail("invalid_argument", `${tool} is not a cutting tool`);
    },
    cancelLocalModelInstall: (id: string) => {
      track(`cancelLocalModelInstall:${id}`);
      if (!runtimeDownload || id !== RUNTIME.id) return ok(false);
      clearInterval(runtimeDownload);
      runtimeDownload = null;
      emit("local-model-install-progress", {
        id,
        host: RUNTIME.host,
        doneBytes: 0,
        totalBytes: RUNTIME.downloadBytes,
        finished: true,
        error: "cancelled",
      });
      return ok(true);
    },
    removeLocalModel: (id: string) => {
      track(`removeLocalModel:${id}`);
      if (id === RUNTIME.id) {
        if (!control.runtime.installed)
          return ok({ id, status: "notInstalled" as const, freedBytes: 0, freeBytes });
        control.runtime.installed = false;
        freeBytes += RUNTIME.bytes;
        return ok({ id, status: "removed" as const, freedBytes: RUNTIME.bytes, freeBytes });
      }
      const short = id.replace(/^whisper-/, "");
      if (!CAPTION_MODELS.some(([m]) => m === short))
        return fail("invalid_argument", `unknown model "${id}"`);
      if (
        captionJob !== null &&
        captionJobModel === short &&
        control.captions.installed.includes(short)
      ) {
        removeWhenFree.push(id);
        return ok({ id, status: "waiting" as const, freedBytes: 0, freeBytes });
      }
      const freed = removeSpeechModel(id);
      return ok({
        id,
        status: freed ? ("removed" as const) : ("notInstalled" as const),
        freedBytes: freed,
        freeBytes,
      });
    },
    downloadCaptionModel: (model: string) => {
      track(`downloadCaptionModel:${model}`);
      if (captionJob)
        return fail(
          "invalid_argument",
          "Captions are already being made. Wait for them to finish or cancel.",
        );
      runCaptionJob(model, () =>
        emit("caption-job-progress", {
          stage: "done",
          fraction: 1,
          message: "",
          done: true,
          error: null,
          cancelled: false,
          captions: null,
          language: null,
          secondsTaken: null,
        }),
      );
      return ok(null);
    },
    autoCaption: (request: AutoCaptionRequest_Deserialize) => {
      track(
        `autoCaption:${request.model}:${request.language ?? "auto"}:${request.itemIds.length}`,
      );
      if (request.limits) track(`autoCaptionLimits:${JSON.stringify(request.limits)}`);
      if (!project) return fail("invalid_argument", "Open a project first.");
      if (captionJob)
        return fail(
          "invalid_argument",
          "Captions are already being made. Wait for them to finish or cancel.",
        );
      const sources = (project.items as MockItem[]).filter(
        (i) =>
          (i.kind === "video" || i.kind === "audio") &&
          i.mediaId &&
          (request.itemIds.length
            ? request.itemIds.includes(i.id)
            : i.trackId === "t_main"),
      );
      if (sources.length === 0)
        return fail(
          "invalid_argument",
          "There is no clip with sound to caption. Add a video or audio clip first.",
        );
      runCaptionJob(request.model, () => {
        let n = 0;
        fire(
          editProject("auto captions", (p) => {
            const at = sources[0].start ?? 0;
            const track =
              p.tracks.find((t) => t.kind === "caption")?.id ?? "t_captions";
            if (request.replace)
              p.items = p.items.filter((i) => i.trackId !== track);
            for (const [k, line] of MOCK_TRANSCRIPT.entries()) {
              const words = line.split(" ");
              const start = at + k * 2;
              p.items.push(
                fromDetail({
                  id: `i${++seq}`,
                  trackId: track,
                  type: "caption",
                  name: "Caption",
                  startTime: start,
                  endTime: start + 1.9,
                  captionText: line,
                  captionPresetId: request.presetId ?? "butter-serif",
                  captionSegments: [
                    {
                      id: "s1",
                      text: line,
                      startTime: 0,
                      endTime: 1.9,
                      wordTimings: words.map((word, j) => ({
                        word,
                        start: j * 0.4,
                        end: j * 0.4 + 0.38,
                      })),
                    },
                  ],
                }),
              );
              n++;
            }
          }),
        );
        emit("caption-job-progress", {
          stage: "done",
          fraction: 1,
          message: "",
          done: true,
          error: null,
          cancelled: false,
          captions: n,
          language: request.language ?? "en",
          secondsTaken: 1.2,
        });
      });
      return ok(null);
    },
    cancelCaptions: () => {
      track("cancelCaptions");
      if (captionJob) {
        clearInterval(captionJob);
        captionJob = null;
        captionJobEnded();
        emit("caption-job-progress", {
          stage: "done",
          fraction: 0,
          message: "",
          done: true,
          error: null,
          cancelled: true,
          captions: null,
          language: null,
          secondsTaken: null,
        });
      }
      return ok(null);
    },
    applyCaptionStyle: (presetId: string, itemIds: string[]) => {
      track(`applyCaptionStyle:${presetId}:${itemIds.length}`);
      const targets = (project?.items ?? []).filter(
        (i) =>
          i.kind === "caption" &&
          (itemIds.length === 0 || itemIds.includes(i.id)),
      );
      if (project && targets.length === 0)
        return fail("invalid_argument", "There are no captions to style yet.");
      const label =
        MOCK_CAPTION_PRESETS.find((p) => p.id === presetId)?.label ?? presetId;
      return editProject(`caption style ${label.toLowerCase()}`, () => {
        for (const t of targets)
          applyEdit(t.id, { captionPresetId: presetId }, [
            "captionFontSize",
            "captionTextColor",
            "captionHighlightColor",
            "captionPosition",
          ]);
      });
    },
    // Motion graphics and fonts (see motionMock.ts).
    listFonts: () => ok(MOCK_FONTS),
    fontPreview: (family: string, text: string, size: number) =>
      ok(mockFontPreview(family, text, size)),
    listTemplates: () => ok(JSON.stringify(MOCK_TEMPLATES)),
    templateThumbnail: (id: string) => {
      const t = mockThumbnail(id);
      return t ? ok(t) : fail("not_found", "Unknown template.");
    },
    checkCode: (compositionJson: string) => ok(mockCheck(compositionJson)),
    // Onboarding: the state lives in `control.onboarding`; the sample is a project like the native one.
    onboardingState: () => ok(control.onboarding),
    // Preferences: the file lives in `control.preferences`; every change goes to every window.
    preferencesGet: () => {
      const recoveredFrom = control.preferencesRecovered ?? null;
      control.preferencesRecovered = null;
      return ok({ preferences: structuredClone(control.preferences), recoveredFrom });
    },
    preferencesUpdate: (patch: PreferencesPatch_Deserialize) => {
      track("preferencesUpdate");
      const next = applyPatch(control.preferences, patch);
      if (JSON.stringify(next) !== JSON.stringify(control.preferences)) {
        control.preferences = next;
        emit("preferences-changed", structuredClone(next));
      }
      return ok(structuredClone(control.preferences));
    },
    keymapFileSave: (text: string) => {
      track("keymapFileSave");
      control.keymapFiles = { ...control.keymapFiles, saved: text };
      return ok<string | null>(control.keymapFiles?.saveAnswer === null ? null : "/mock/keymap.ove-keymap.json");
    },
    keymapFileOpen: () => {
      track("keymapFileOpen");
      return ok<string | null>(control.keymapFiles?.open ?? null);
    },
    // Background mode: agent access paused or not (keep_running.rs).
    agentAccess: () => ok({ paused: !!control.agentPaused, agentProject: null }),
    setAgentAccess: (paused: boolean) => {
      track(`setAgentAccess:${paused}`);
      control.agentPaused = paused;
      const v = { paused, agentProject: null };
      emit("agent-access-changed", v);
      return ok(v);
    },
    appMenuSync: (accelerators: Record<string, string>, systemLanguage: string | null) => {
      control.appMenu = { accelerators: { ...accelerators }, systemLanguage };
      return ok(null);
    },
    preferencesMigrateWeb: (web: WebStorageValues_Deserialize) => {
      track("preferencesMigrateWeb");
      control.preferences = migrateWeb(control.preferences, web, !!control.olderInstall);
      return ok(structuredClone(control.preferences));
    },
    onboardingUpdate: (change: OnboardingChange) => {
      track(`onboardingUpdate:${change.kind}`);
      control.onboarding = applyChange(control.onboarding, change);
      // Choosing (an agent, the key, or "by hand") is a choice from now on, as on the native side.
      if (change.kind === "finishWelcome" || change.kind === "setAssistant") control.agent.assistantChosen = true;
      return ok(control.onboarding);
    },
    createSampleProject: () => {
      track("createSampleProject");
      const copies = library.filter((p) => p.name.startsWith("Sample project"));
      project = newProject(
        copies.length ? `Sample project ${copies.length + 1}` : "Sample project",
      );
      undoStack = [];
      redoStack = [];
      history = [];
      project.media.push({
        id: "m_sample",
        name: "sample-clip.mp4",
        path: `${project.bundle}/media/sample-clip.mp4`,
        kind: "video",
        durationSeconds: 7,
        width: 960,
        height: 540,
        status: "online",
        thumbnail: null,
        skim: null,
        folder: null,
        tags: [],
        subclips: [],
      });
      const clip = { trackId: "t_main", type: "video", name: "Sample clip", mediaItemId: "m_sample" };
      const caption = (id: string, text: string, startTime: number, endTime: number) => ({
        id,
        trackId: "t_captions",
        type: "caption",
        name: "Caption",
        startTime,
        endTime,
        captionText: text,
      });
      project.items.push(
        ...[
          { ...clip, id: "i_sample_a", startTime: 0, endTime: 2.8, trimStart: 0 },
          {
            ...clip,
            id: "i_sample_b",
            startTime: 2.8,
            endTime: 6.4,
            trimStart: 3.4,
            transitionIn: { type: "dissolve", duration: 0.5, easing: "ease-in-out" },
          },
          {
            id: "i_sample_title",
            trackId: "t_text",
            type: "text",
            name: "Title",
            startTime: 0.2,
            endTime: 2.6,
            textContent: "My first video",
          },
          caption("i_sample_c1", "Welcome to OpenVideoEditor.", 0.5, 2.94),
          caption("i_sample_c2", "Cut it, add a title, then export.", 3.055, 6.139),
        ].map(fromDetail),
      );
      record("new project from template “Sample project”", "gui", null);
      library.unshift(project);
      return publish();
    },
  };

  const makeEvent = (name: string) => ({
    listen: (cb: Listener) => {
      if (!listeners.has(name)) listeners.set(name, new Set());
      listeners.get(name)!.add(cb);
      return Promise.resolve(() => listeners.get(name)?.delete(cb));
    },
  });
  const events = {
    agentUiEvent: makeEvent("agent-ui-event"),
    agentActivity: makeEvent("agent-activity"),
    appErrorRaised: makeEvent("app-error-raised"),
    audioAnalysisChanged: makeEvent("audio-analysis-changed"),
    audioMeter: makeEvent("audio-meter"),
    captionJobProgress: makeEvent("caption-job-progress"),
    localModelsChanged: makeEvent("local-models-changed"),
    localModelInstallProgress: makeEvent("local-model-install-progress"),
    agentPrepareProgress: makeEvent("agent-prepare-progress"),
    exportProgress: makeEvent("export-progress"),
    openPathsRequested: makeEvent("open-paths-requested"),
    playbackChanged: makeEvent("playback-changed"),
    preferencesChanged: makeEvent("preferences-changed"),
    menuAction: makeEvent("menu-action"),
    agentAccessChanged: makeEvent("agent-access-changed"),
    projectChanged: makeEvent("project-changed"),
    remoteOpened: makeEvent("remote-opened"),
    generationUpdated: makeEvent("generation-updated"),
    spendRequested: makeEvent("spend-requested"),
    spendSettled: makeEvent("spend-settled"),
    tasksChanged: makeEvent("tasks-changed"),
    viewerBackendChanged: makeEvent("viewer-backend-changed"),
    viewerFrameReady: makeEvent("viewer-frame-ready"),
  } as unknown as Events;

  return { commands, events, control };
}

const mock = isTauri() ? null : createMock();
if (mock && typeof window !== "undefined") window.__oveMock = mock.control;

export const commands: Commands = mock ? mock.commands : generated.commands;
export const events: Events = mock ? mock.events : generated.events;
