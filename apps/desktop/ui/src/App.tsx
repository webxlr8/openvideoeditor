import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  AppError,
  ItemView_Serialize,
  MediaInfo_Serialize,
  PlaybackState,
  ProjectSummary_Serialize,
  ProjectView_Serialize,
  TransportCommand,
  ViewerBackend,
} from "./bindings";
import { type Result, commands, events, isTauri } from "./bridge";
import { setPendingDraft } from "./ChatPanel";
import { setTimelineFps } from "./edit";
import { Editor, type Layout } from "./Editor";
import { ErrorBoundary } from "./ErrorBoundary";
import {
  ExportDialog,
  onOpenExport,
  openExportsPanel,
  useActiveExportCount,
  type PreviewMode,
  PreviewModeToggle,
  referenceSize,
} from "./ExportDialog";
import { Home } from "./Home";
import { fire, logError, runCommand, setErrorSink, unlisten } from "./notify";
import { initPreferences, takeRecoveredNotice } from "./prefs/store";
import { errorText, t, useT } from "./i18n";
import { Checklist } from "./onboarding/Checklist";
import type { HelpActions } from "./onboarding/HelpMenu";
import { useOnboarding } from "./onboarding/useOnboarding";
import { Welcome } from "./onboarding/Welcome";
import { afterImport, markAspectChosen } from "./workspace/Aspect";
import { SpendCards } from "./spend/SpendCard";
import { AiActionHost } from "./ai/AiActionHost";
import { FeedbackQueue } from "./feedback/FeedbackQueue";
import { FeedbackDialog } from "./Support";
import { WhatsNewSlides, useWhatsNew } from "./whatsNew/WhatsNewSlides";
import { TasksButton } from "./tasks/TasksPopover";
import { whenChatListens } from "./chat/listening";
import { EDIT_ACTIONS, type KeyAction, actionFromId, keyToAction } from "./keys";
import { onMenuAction, requestAction } from "./keymap/actions";
import { KeymapNotice } from "./keymap/KeymapNotice";
import { shortcutOf } from "./keymap/live";
import {
  templateAspect,
  templateMessage,
  templateProjectName,
} from "./templates";

const EMPTY: PlaybackState = {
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

interface Toast {
  id: number;
  error: AppError;
  info?: boolean;
}

let toastId = 0;
/** How long a toast stays when nobody is on it. */
const TOAST_MS = 6000;

const CHAT_OPEN_KEY = "ove.chatOpen";

/** Whether the person last opened or closed the assistant (null: they never chose). */
function storedChatOpen(): boolean | null {
  try {
    const v = localStorage.getItem(CHAT_OPEN_KEY);
    return v === "1" ? true : v === "0" ? false : null;
  } catch {
    return null;
  }
}

function storeChatOpen(open: boolean) {
  try {
    localStorage.setItem(CHAT_OPEN_KEY, open ? "1" : "0");
  } catch {
    // Private windows and blocked storage: the choice lasts until the window closes.
  }
}

/** A project name from the first words of a prompt. */
function projectNameFrom(text: string): string {
  return (
    text
      .split(/\s+/)
      .slice(0, 6)
      .join(" ")
      .replace(/[^\p{L}\p{N} '-]/gu, "")
      .slice(0, 48)
      .trim() || "Untitled Project"
  );
}

export function App() {
  // Re-render on a language change (toasts, and whatever reads `t`).
  useT();
  const [route, setRoute] = useState<"home" | "editor">("home");
  const [project, setProject] = useState<ProjectView_Serialize | null>(null);
  // Edits snap to the open timeline's frame grid.
  setTimelineFps(project?.fps);
  const [projects, setProjects] = useState<ProjectSummary_Serialize[]>([]);
  const [selection, setSelection] = useState<string[]>([]);
  const [media, setMedia] = useState<MediaInfo_Serialize | null>(null);
  const [playback, setPlayback] = useState<PlaybackState>(EMPTY);
  const [backend, setBackend] = useState<ViewerBackend>("stream");
  const [platform, setPlatform] = useState("");
  const [diagnostics, setDiagnostics] = useState(false);
  const [toasts, setToasts] = useState<Toast[]>([]);
  // The assistant opens by default only once a key is set (see the wiring effect) or when the person opened it.
  const [layout, setLayout] = useState<Layout>(() => ({
    panelOpen: true,
    timelineOpen: true,
    chatOpen: storedChatOpen() ?? false,
    viewerOpen: true,
  }));
  /** Layout changes from the editor; opening or closing the assistant is remembered. */
  const changeLayout = useCallback(
    (next: Layout) => {
      if (next.chatOpen !== layout.chatOpen) storeChatOpen(next.chatOpen);
      setLayout(next);
    },
    [layout.chatOpen],
  );
  const [mode, setMode] = useState<PreviewMode>("timeline");
  const [exporting, setExporting] = useState(false);
  /** Queued and running exports, for the background-tasks button. */
  const activeExports = useActiveExportCount();
  /** The range the export dialog was opened for (the timeline's range menu). */
  const [exportRange, setExportRange] = useState<[number, number] | null>(null);
  useEffect(
    () =>
      onOpenExport((r) => {
        setExportRange(r);
        setExporting(true);
      }),
    [],
  );
  const modeRef = useRef(mode);
  /** Frame rate of what the viewer plays (the timeline's while in timeline mode). */
  const fpsRef = useRef(30);
  const projectRef = useRef(project);
  const selectionRef = useRef(selection);
  useEffect(() => {
    projectRef.current = project;
    selectionRef.current = selection;
  }, [project, selection]);

  /** Shows a toast (it goes by itself, see `ToastItem`), at most four at once. The same message again replaces the
   * one showing (and starts its time again) instead of stacking a copy, so a repeated failure is one toast. */
  const pushToast = useCallback((toast: Omit<Toast, "id">) => {
    const id = ++toastId;
    setToasts((t) => [
      ...t
        .filter((x) => x.error.message !== toast.error.message || !!x.info !== !!toast.info)
        .slice(-3),
      { id, ...toast },
    ]);
  }, []);
  const dropToast = useCallback((id: number) => setToasts((t) => t.filter((x) => x.id !== id)), []);
  const showError = useCallback((error: AppError) => pushToast({ error }), [pushToast]);
  /** A confirmation toast (same place as errors, neutral colour). */
  const showInfo = useCallback(
    (message: string) => pushToast({ error: { code: "internal", message }, info: true }),
    [pushToast],
  );
  // The preferences file: language, keymap, clip colours (add-preferences-i18n-and-keymaps). An unreadable file
  // was replaced by defaults: say so once.
  useEffect(
    () =>
      fire(
        initPreferences().then(() => {
          const kept = takeRecoveredNotice();
          if (kept !== null) showInfo(t("prefs.recovered", { path: kept || "—" }));
        }),
      ),
    [showInfo],
  );

  const refreshProjects = useCallback(async () => {
    const r = await commands.listProjects();
    if (r.status === "ok") setProjects(r.data);
    else showError(r.error);
  }, [showError]);

  /** Plays the open project's composited timeline in the viewer, optionally starting at a timeline time. */
  const showTimeline = useCallback(
    async (at?: number) => {
      const r = await commands.openTimeline();
      if (r.status === "error") return showError(r.error);
      setMedia(r.data);
      if (at != null)
        runCommand(
          commands.transport({
            kind: "seekFrame",
            frame: Math.max(0, Math.round(at * (r.data.frameRate || 30))),
          }),
          undefined,
          showError,
        );
    },
    [showError],
  );

  /** Shows an item's source in the viewer, positioned at the item's in-point (+ an offset into the item). */
  const preview = useCallback(
    async (item: ItemView_Serialize, offsetSeconds = 0) => {
      const p = projectRef.current;
      const m = p?.media.find((x) => x.id === item.mediaId);
      setSelection([item.id]);
      if (modeRef.current === "timeline") {
        // The timeline viewer seeks to the clicked point instead of switching to the clip's source.
        const frame = Math.max(
          0,
          Math.round(((item.start ?? 0) + offsetSeconds) * 30),
        );
        runCommand(
          commands.transport({ kind: "seekFrame", frame }),
          undefined,
          showError,
        );
        return;
      }
      if (!m) return;
      const r = await commands.openMedia(m.path);
      if (r.status === "error") return showError(r.error);
      setMedia(r.data);
      const fps = r.data.frameRate ?? 30;
      const frame = Math.max(
        0,
        Math.round(((item.trimStart ?? 0) + offsetSeconds) * fps),
      );
      runCommand(
        commands.transport({ kind: "seekFrame", frame }),
        undefined,
        showError,
      );
    },
    [showError],
  );

  const openProjectView = useCallback(
    (v: ProjectView_Serialize) => {
      setProject(v);
      projectRef.current = v;
      setRoute("editor");
      if (modeRef.current === "timeline") return fire(showTimeline(0));
      const first =
        v.items.find((i) => i.mediaId && i.trackId === "t_main") ??
        v.items.find((i) => i.mediaId);
      if (first) fire(preview(first));
      else {
        setMedia(null);
        runCommand(commands.closeMedia(), undefined, showError);
      }
    },
    [preview, showError, showTimeline],
  );

  /** Making or opening a project takes a moment on disk: a second click meanwhile (a double click on Blank project,
   * a project card or Start) is ignored instead of making or opening a second one. */
  const starting = useRef(false);
  const startOnce = useCallback(
    (work: () => Promise<unknown>) => {
      if (starting.current) return;
      starting.current = true;
      fire(
        work().finally(() => {
          starting.current = false;
        }),
        showError,
      );
    },
    [showError],
  );
  /** Opens the project a command made or read, or shows why it could not. */
  const openFrom = useCallback(
    async (p: Promise<Result<ProjectView_Serialize>>) => {
      const r = await p;
      if (r.status === "ok") openProjectView(r.data);
      else showError(r.error);
    },
    [openProjectView, showError],
  );

  // Onboarding: the welcome on a first run, the getting-started row, and what Help reopens.
  const onboarding = useOnboarding(project);
  /** "Try the sample": a new copy of the sample project, opened in the editor. */
  const trySample = useCallback(
    () => startOnce(() => openFrom(commands.createSampleProject())),
    [startOnce, openFrom],
  );
  const { showWelcome, setChecklistClosed, standAside } = onboarding;
  const [feedbackOpen, setFeedbackOpen] = useState(false);
  const [sendFeedbackOpen, setSendFeedbackOpen] = useState(false);
  // What's new after an update, once (workspace modes 6.3); a fresh install (the welcome still due) shows none.
  const [whatsNew, closeWhatsNew] = useWhatsNew(
    onboarding.state === null ? null : onboarding.state.welcome === "pending",
  );
  const help = useMemo<HelpActions>(
    () => ({
      gettingStarted: () => setChecklistClosed(false),
      welcome: showWelcome,
      sample: trySample,
      feedback: () => setFeedbackOpen(true),
      sendFeedback: () => setSendFeedbackOpen(true),
    }),
    [setChecklistClosed, showWelcome, trySample],
  );
  const checklistOpen =
    !!onboarding.state &&
    !onboarding.state.checklistClosed &&
    !onboarding.welcomeOpen;

  /** Adds a timeline file (FCPXML, XML, EDL, OTIO) to the open project. */
  const importTimelineFile = useCallback(async () => {
    const r = await commands.importTimeline(null, 30);
    if (r.status === "error") return showError(r.error);
    if (!r.data) return;
    setProject(r.data.project);
    projectRef.current = r.data.project;
    const { clips, tracks, mediaAdded, missing } = r.data;
    showInfo(
      t("app.timelineImported", {
        clips,
        tracks,
        media: mediaAdded,
        missingCount: missing.length,
        missing: `${missing.slice(0, 3).join(", ")}${missing.length > 3 ? "…" : ""}`,
      }),
    );
    if (modeRef.current === "timeline") fire(showTimeline());
  }, [showError, showInfo, showTimeline]);

  const importInto = useCallback(
    async (paths: string[] | null) => {
      if (!projectRef.current) {
        const created = await commands.createProject(
          paths?.[0]
            ?.split(/[\\/]/)
            .pop()
            ?.replace(/\.[^.]+$/, "") ?? "Untitled Project",
          null,
        );
        if (created.status === "error") return showError(created.error);
        setProject(created.data);
        projectRef.current = created.data;
        setRoute("editor");
      }
      const prior = projectRef.current;
      const before = new Set(projectRef.current?.items.map((i) => i.id));
      const r = paths
        ? await commands.importMedia(paths)
        : await commands.importMediaDialog();
      if (r.status === "error") return showError(r.error);
      if (!r.data) return;
      setProject(r.data);
      projectRef.current = r.data;
      // The first picture clip: adopt its shape, or offer to (workspace modes D6).
      afterImport(prior, r.data, (p) =>
        fire(
          p.then((a) => {
            if (a.status === "error") return showError(a.error);
            setProject(a.data);
            projectRef.current = a.data;
          }),
        ),
      );
      const added = r.data.items.find((i) => !before.has(i.id) && i.mediaId);
      if (modeRef.current === "timeline") {
        if (added) setSelection([added.id]);
        fire(showTimeline(added?.start ?? 0));
      } else if (added) fire(preview(added));
    },
    [preview, showError, showTimeline],
  );

  const switchMode = useCallback(
    (m: PreviewMode) => {
      if (m === modeRef.current) return;
      setMode(m);
      modeRef.current = m;
      const p = projectRef.current;
      if (!p) return;
      const sel = p.items.find(
        (i) => i.id === selectionRef.current[selectionRef.current.length - 1],
      );
      if (m === "timeline") return fire(showTimeline(sel?.start ?? 0));
      const clip = sel?.mediaId
        ? sel
        : (p.items.find((i) => i.mediaId && i.trackId === "t_main") ??
          p.items.find((i) => i.mediaId));
      if (clip) fire(preview(clip));
      else {
        setMedia(null);
        runCommand(commands.closeMedia(), undefined, showError);
      }
    },
    [preview, showError, showTimeline],
  );

  // The engine's timeline follows edits; keep the viewer's frame shape in step with the aspect ratio.
  const aspect = project?.aspectRatio;
  const viewerMedia = useMemo(() => {
    if (!aspect || media?.videoCodec !== "timeline") return media;
    const [width, height] = referenceSize(aspect);
    return media.width === width && media.height === height
      ? media
      : { ...media, width, height };
  }, [media, aspect]);

  const transport = useCallback(
    (command: TransportCommand) => {
      // The engine applies commands asynchronously and reports every change through `playbackChanged`;
      // replies are only checked for errors so a late reply never overwrites a newer state.
      runCommand(commands.transport(command), undefined, showError);
    },
    [showError],
  );

  const run = useCallback(
    async (
      p: Promise<
        | { status: "ok"; data: ProjectView_Serialize }
        | { status: "error"; error: AppError }
      >,
    ) => {
      const r = await p;
      if (r.status === "error") showError(r.error);
      else setProject(r.data);
    },
    [showError],
  );

  /** New project (optionally with an aspect ratio) whose first message goes to the assistant. */
  const startWithAssistant = async (
    text: string,
    name: string,
    aspect?: string,
    template?: string,
  ) => {
    const created = await commands.createProject(name, template ?? null);
    if (created.status === "error") return showError(created.error);
    let view = created.data;
    // A shape or a template chosen at creation: the first clip prompts instead of changing it (workspace modes D6).
    if (aspect || template) markAspectChosen(view.id);
    if (aspect && aspect !== view.aspectRatio) {
      const r = await commands.setAspectRatio(aspect);
      if (r.status === "ok") view = r.data;
      else showError(r.error);
    }
    const status = await commands.agentStatus();
    // Ready: a key for the built-in assistant, or an installed agent chosen to answer.
    const ready = status.status === "ok" && (status.data.hasKey || !!status.data.agentName);
    // Without a key the words wait in the assistant's composer next to the key card.
    if (!ready) setPendingDraft(text);
    setLayout((l) => ({ ...l, chatOpen: true }));
    openProjectView(view);
    if (ready) {
      // The chat that just opened must hear the turn start, or it would show nothing of it.
      await whenChatListens();
      const sent = await commands.agentSend(null, text);
      if (sent.status === "error") showError(sent.error);
    }
  };

  // Failures from work nobody awaits (see notify.ts) show as toasts.
  useEffect(() => setErrorSink(showError), [showError]);

  /** The assistant's `seek_viewer`: timeline seconds, so the viewer switches to the timeline if it shows a source. */
  const seekTimeline = useCallback(
    (seconds: number) => {
      if (modeRef.current !== "timeline") {
        setMode("timeline");
        modeRef.current = "timeline";
        fire(showTimeline(seconds));
        return;
      }
      runCommand(
        commands.transport({
          kind: "seekFrame",
          frame: Math.max(0, Math.round(seconds * fpsRef.current)),
        }),
        undefined,
        showError,
      );
    },
    [showError, showTimeline],
  );

  // Bridge wiring: app info, routed paths, playback, project and error events.
  useEffect(() => {
    const listeners = [
      events.playbackChanged.listen((e) => {
        fpsRef.current = e.payload.frameRate || 30;
        setPlayback(e.payload);
      }),
      events.appErrorRaised.listen((e) => showError(e.payload)),
      events.viewerBackendChanged.listen((e) => setBackend(e.payload)),
      events.projectChanged.listen((e) => {
        if (e.payload) setProject(e.payload);
      }),
      // `ove app open` / `ove project open`: show that project in the editor.
      events.remoteOpened.listen((e) => {
        // An agent or the command line opened a project here: the person is looking for it, so a welcome that is
        // still up steps aside for this run (it is not finished, and returns at the next launch).
        standAside();
        openProjectView(e.payload);
      }),
      events.openPathsRequested.listen((e) => {
        if (e.payload.paths.length > 0) fire(importInto(e.payload.paths));
      }),
    ];
    runCommand(
      commands.appInfo(),
      (info) => {
        setBackend(info.viewerBackend);
        setPlatform(
          info.os.toLowerCase().startsWith("mac")
            ? "macos"
            : info.os.toLowerCase(),
        );
      },
      showError,
    );
    // A problem recorded last time: say so once (reports stay on this computer).
    commands
      .crashReports()
      .then((reports) => {
        if (reports.some((r) => !r.seen)) {
          showInfo(t("app.crashReported"));
          runCommand(commands.markCrashReportsSeen(), undefined, logError);
        }
      })
      .catch(logError);
    runCommand(commands.listProjects(), setProjects, showError);
    // Background mode: the window was closed while a project stayed open (agents may have edited it); a new window
    // shows that project. (Only the native app has background mode; the browser mock starts without a project.)
    if (isTauri())
      runCommand(
        commands.projectView(),
        (v) => {
          if (v) openProjectView(v);
        },
        logError,
      );
    // No choice yet: show the assistant to people who have set it up, not a key prompt to everyone else.
    if (storedChatOpen() === null)
      runCommand(
        commands.agentStatus(),
        (s) => setLayout((l) => ({ ...l, chatOpen: s.hasKey || !!s.agentName })),
        logError,
      );
    runCommand(
      commands.takePendingOpenPaths(),
      (paths) => {
        if (paths.length > 0) fire(importInto(paths));
      },
      showError,
    );
    return () => listeners.forEach(unlisten);
  }, [importInto, openProjectView, showError, showInfo, standAside]);

  // The command line asks what is selected and which viewer mode is on (`ove app context`).
  useEffect(() => {
    const t = setTimeout(
      () =>
        runCommand(
          commands.reportUiState({ selection, viewer: mode }),
          undefined,
          logError,
        ),
      150,
    );
    return () => clearTimeout(t);
  }, [selection, mode]);

  // Native viewer under a transparent web view needs a transparent page behind the viewer box.
  useEffect(() => {
    document.documentElement.dataset.viewer =
      backend === "stream" ? "stream" : "native";
    document.documentElement.dataset.platform = platform;
  }, [backend, platform]);

  const goHome = useCallback(async () => {
    const closed = await commands.closeProject();
    if (closed.status === "error") showError(closed.error);
    setProject(null);
    projectRef.current = null;
    setSelection([]);
    setMedia(null);
    setRoute("home");
    await refreshProjects();
  }, [refreshProjects, showError]);

  useEffect(() => {
    /** Runs an app-level action (editing keys are the editor's); true when it was handled. `fromMenu`: the action
     * came from the app menu, so components that own one (full screen, search) already heard it. */
    const appAction = (action: KeyAction, fromMenu: boolean): boolean => {
      // Actions one component owns: it runs them (now, or when it mounts).
      const owned = (id: string) => {
        if (!fromMenu) requestAction(id);
        return true;
      };
      if (route !== "editor") return false;
      switch (action.type) {
        case "transport":
          transport(action.command);
          return true;
        // With nothing to undo (or redo) the key does nothing, as the disabled button does, instead of an error.
        case "undo":
          if (projectRef.current?.canUndo) fire(run(commands.undo()));
          return true;
        case "redo":
          if (projectRef.current?.canRedo) fire(run(commands.redo()));
          return true;
        case "export":
          setExportRange(null);
          setExporting(true);
          return true;
        case "importMedia":
          fire(importInto(null));
          return true;
        case "toggleChat":
          changeLayout({ ...layout, chatOpen: !layout.chatOpen });
          return true;
        case "toggleLeftPanel":
          changeLayout({ ...layout, panelOpen: !layout.panelOpen });
          return true;
        case "toggleTimeline":
          changeLayout({ ...layout, timelineOpen: !layout.timelineOpen });
          return true;
        case "focusChat":
          if (!layout.chatOpen) changeLayout({ ...layout, chatOpen: true });
          return owned("focusChat");
        case "toggleFullscreen":
          return owned("toggleFullscreen");
        // Layout presets and maximise belong to the editor's workspace.
        case "maximizePanel":
        case "layoutEdit":
        case "layoutAssistant":
        case "layoutReview":
        case "layoutVertical":
          return owned(action.type);
        default:
          return false;
      }
    };
    const onKey = (e: KeyboardEvent) => {
      const action = keyToAction(e);
      if (!action) return;
      if (action.type === "toggleDiagnostics") {
        e.preventDefault();
        setDiagnostics((d) => !d);
        return;
      }
      // Editing keys (delete, split, copy/paste, zoom, …) are handled by the editor.
      if (EDIT_ACTIONS.has(action.type)) return;
      if (appAction(action, false)) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    const offMenu = onMenuAction((id) => {
      const action = actionFromId(id);
      if (action && !EDIT_ACTIONS.has(action.type)) appAction(action, true);
    });
    return () => {
      window.removeEventListener("keydown", onKey);
      offMenu();
    };
  }, [route, transport, run, layout, changeLayout, importInto]);

  const dismiss = t("app.toast.dismiss");
  return (
    <div className={`app${checklistOpen ? " has-checklist" : ""}`}>
      {route === "home" ? (
        <ErrorBoundary region={t("errorCard.region.home")} className="home">
          <Home
            projects={projects}
            onLibraryChanged={() => fire(refreshProjects())}
            onProjectsChanged={() => fire(refreshProjects())}
            onError={showError}
            onOpenFile={() => startOnce(() => importInto(null))}
            onSample={trySample}
            help={help}
            onBlank={() =>
              startOnce(() => openFrom(commands.createProject("Untitled Project", null)))
            }
            onPrompt={(text) =>
              startOnce(() => startWithAssistant(text, projectNameFrom(text)))
            }
            onTemplate={(t, values) =>
              startOnce(() =>
                startWithAssistant(
                  templateMessage(t, values),
                  templateProjectName(t, values),
                  templateAspect(t, values),
                  t.name,
                ),
              )
            }
            onOpenProject={(bundle) => startOnce(() => openFrom(commands.openProject(bundle)))}
          />
        </ErrorBoundary>
      ) : (
        <Editor
          project={project}
          selection={selection}
          media={viewerMedia}
          playback={playback}
          backend={backend}
          diagnosticsOpen={diagnostics}
          layout={layout}
          setLayout={changeLayout}
          onTransport={transport}
          onImport={() => fire(importInto(null))}
          onImportTimeline={() => fire(importTimelineFile())}
          onError={showError}
          onHome={() => fire(goHome())}
          help={help}
          onSeek={seekTimeline}
          onSelect={(item, offset, mode) => {
            if (!item) setSelection([]);
            else if (mode === "toggle")
              setSelection((s) =>
                s.includes(item.id)
                  ? s.filter((x) => x !== item.id)
                  : [...s, item.id],
              );
            else fire(preview(item, offset));
          }}
          onSelectMany={setSelection}
          onEdit={(p) => fire(run(p))}
          timelineMode={mode === "timeline"}
          barExtras={
            <>
              <TasksButton onError={showError} exports={{ count: activeExports, onOpen: openExportsPanel }} />
              <PreviewModeToggle mode={mode} onChange={switchMode} />
              <button
                className="btn primary xp-open"
                title={t("editor.exportTitle", { shortcut: shortcutOf("export") })}
                onClick={() => {
                  setExportRange(null);
                  setExporting(true);
                }}
                data-testid="open-export"
              >
                {t("editor.export")}
              </button>
            </>
          }
        />
      )}
      {checklistOpen && onboarding.state && (
        <Checklist
          done={onboarding.state.stepsDone}
          onClose={() => setChecklistClosed(true)}
        />
      )}
      {/* An agent asks to spend: the person approves or declines the price. */}
      <SpendCards />
      <AiActionHost />
      {feedbackOpen && (
        <FeedbackQueue onClose={() => setFeedbackOpen(false)} onError={showError} />
      )}
      {whatsNew.length > 0 && !onboarding.welcomeOpen && (
        <WhatsNewSlides slides={whatsNew} onClose={closeWhatsNew} />
      )}
      {sendFeedbackOpen && <FeedbackDialog onClose={() => setSendFeedbackOpen(false)} onError={showError} />}
      {exporting && project && (
        <ErrorBoundary
          region={t("errorCard.region.export")}
          className="modal-backdrop"
          onClose={() => setExporting(false)}
        >
          <ExportDialog
            projectName={project.name}
            aspect={project.aspectRatio}
            range={exportRange}
            duration={project.durationSeconds}
            onClose={() => setExporting(false)}
            onError={showError}
          />
        </ErrorBoundary>
      )}
      {/* Until the native side says whether this is a first run, nothing of Home shows (no flash before the
          welcome). */}
      {onboarding.state === null && (
        <div className="onboarding-cover" data-testid="onboarding-loading" />
      )}
      {onboarding.welcomeOpen && (
        <ErrorBoundary
          region={t("errorCard.region.welcome")}
          className="welcome"
          onClose={onboarding.skipWelcome}
        >
          <Welcome
            assistant={onboarding.state?.assistant}
            onSkip={onboarding.skipWelcome}
            onFinish={(assistant, sample) => {
              onboarding.finishWelcome(assistant);
              if (sample) trySample();
            }}
          />
        </ErrorBoundary>
      )}
      <div className="toasts" role="status" aria-live="polite">
        <KeymapNotice />
        {toasts.map((t) => (
          <ToastItem key={t.id} toast={t} dismissLabel={dismiss} onDismiss={dropToast} />
        ))}
      </div>
    </div>
  );
}

/** One toast. It goes after `TOAST_MS`, but not while the pointer or the focus is on it, so a long message can be
 * read to the end; leaving it starts its time again. */
function ToastItem({
  toast,
  dismissLabel,
  onDismiss,
}: {
  toast: Toast;
  dismissLabel: string;
  onDismiss: (id: number) => void;
}) {
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const held = hovered || focused;
  useEffect(() => {
    if (held) return;
    const timer = setTimeout(() => onDismiss(toast.id), TOAST_MS);
    return () => clearTimeout(timer);
  }, [held, onDismiss, toast.id]);
  return (
    <div
      className={toast.info ? "toast info" : "toast"}
      data-testid="toast"
      data-code={toast.info ? "info" : toast.error.code}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onFocus={() => setFocused(true)}
      onBlur={() => setFocused(false)}
    >
      {toast.info ? toast.error.message : errorText(toast.error)}
      <button className="icon-btn" aria-label={dismissLabel} onClick={() => onDismiss(toast.id)}>
        ×
      </button>
    </div>
  );
}
