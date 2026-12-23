// The status bar's Background Tasks button and popover (add-background-tasks-and-media-derivatives 6.1): running,
// waiting and paused tasks with progress, the reason work is paused with "Run anyway", Cancel per task, and pause or
// resume all. The button is not shown while no background work exists. Updates arrive as `tasksChanged` events (at
// most four a second); the popover never polls.
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import type { TaskView_Serialize, TasksView_Serialize } from "../bindings";
import { commands, events } from "../bridge";
import { t as tr, useT } from "../i18n";
import { type ErrorSink, runCommand, unlisten } from "../notify";
import "./tasks.css";

/** Why work is paused (`battery`, `lowPower`, …), in the interface language; the core's English label for a reason
 * this window does not know. */
export function reasonText(reason: string, label?: string): string {
  return tr("tasks.reason", { reason, label: label ?? reason });
}

/** What a task's state line says. */
export function stateText(t: TaskView_Serialize, labels: Record<string, string>): string {
  if (t.state === "running") {
    const pct = t.progress != null ? String(Math.round(t.progress * 100)) : "none";
    return tr(t.runningAlone ? "tasks.state.runningAlone" : "tasks.state.running", { pct });
  }
  if (t.state === "paused") {
    const why = t.pauseReason ? reasonText(t.pauseReason, labels[t.pauseReason]) : null;
    return why ? tr("tasks.state.pausedWhy", { reason: why }) : tr("tasks.state.paused");
  }
  return tr("tasks.state.waiting");
}

const WIDTH = 340;
const MARGIN = 8;

/** Where the popover goes: under its button, right edges lined up, inside the window. It is drawn over the page
 * (not inside the viewer, which cuts off what overflows it: at the smallest window the viewer is narrower than the
 * popover). Without the button, the window's top right. */
function placeUnder(button: HTMLElement | null): { top: number; left: number; width: number; maxHeight: number } {
  const width = Math.min(WIDTH, window.innerWidth - 2 * MARGIN);
  const r = button?.getBoundingClientRect();
  const top = r ? r.bottom + 6 : 48;
  const left = r ? Math.max(MARGIN, Math.min(r.right - width, window.innerWidth - width - MARGIN)) : window.innerWidth - width - MARGIN;
  return { top, left, width, maxHeight: Math.max(120, Math.min(420, window.innerHeight - top - MARGIN)) };
}

/** An entry for the export queue (its own list lives elsewhere): how many jobs wait or run, and how to open it. */
export interface ExportsEntry {
  count: number;
  onOpen: () => void;
}

export function TasksButton({
  onError,
  exports,
}: {
  onError: ErrorSink;
  /** Shows an "Exports" row that opens the export queue; the button also shows while it has jobs. */
  exports?: ExportsEntry;
}) {
  const t = useT();
  const [view, setView] = useState<TasksView_Serialize | null>(null);
  const [open, setOpen] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<ReturnType<typeof placeUnder> | null>(null);

  // Escape or a click outside closes the popover, as other popovers do; Escape gives the focus back to the button.
  useEffect(() => {
    if (!open) return;
    const inside = (n: Node | null) => !!n && (!!wrap.current?.contains(n) || !!pop.current?.contains(n));
    const outside = (e: MouseEvent) => {
      if (!inside(e.target as Node)) setOpen(false);
    };
    const keys = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      setOpen(false);
      if (inside(document.activeElement)) button.current?.focus({ preventScroll: true });
    };
    const resize = () => setAt(placeUnder(button.current));
    document.addEventListener("mousedown", outside);
    document.addEventListener("keydown", keys);
    window.addEventListener("resize", resize);
    return () => {
      document.removeEventListener("mousedown", outside);
      document.removeEventListener("keydown", keys);
      window.removeEventListener("resize", resize);
    };
  }, [open]);

  // The media panel's index pill opens this popover.
  useEffect(() => {
    const show = () => {
      setAt(placeUnder(button.current));
      setOpen(true);
    };
    window.addEventListener("ove:open-tasks", show);
    return () => window.removeEventListener("ove:open-tasks", show);
  }, []);

  useEffect(() => {
    // An update that arrives before the first list answers is newer than it.
    let updated = false;
    const off = events.tasksChanged.listen((e) => {
      updated = true;
      setView(e.payload);
    });
    runCommand(
      commands.listTasks(),
      (v) => {
        if (!updated) setView(v);
      },
      onError,
    );
    return () => unlisten(off);
  }, [onError]);

  const tasks = view?.tasks ?? [];
  const userPaused = (view?.paused ?? []).some((p) => p.reason === "user");
  const exportJobs = exports?.count ?? 0;
  const hidden = tasks.length === 0 && !userPaused && exportJobs === 0;
  // The button goes when the work is done, and the popover with it: it does not open by itself with the next task.
  const [wasHidden, setWasHidden] = useState(hidden);
  if (hidden !== wasHidden) {
    setWasHidden(hidden);
    if (hidden) setOpen(false);
  }
  if (hidden) return null;

  const labels = Object.fromEntries((view?.paused ?? []).map((p) => [p.reason, p.label]));
  const running = tasks.filter((x) => x.state === "running").length;
  const reasons = (view?.paused ?? []).filter((p) => p.reason !== "user");
  const cancel = (id: number) => runCommand(commands.cancelTask(id), () => {}, onError);
  const runAnyway = (reason: string, on: boolean) =>
    runCommand(commands.runAnyway(reason, on), () => {}, onError);
  const pauseAll = (paused: boolean) =>
    runCommand(commands.pauseTasks(paused), () => {}, onError);

  return (
    <div className="bt-wrap" ref={wrap}>
      <button
        ref={button}
        className={`btn bt-button${running > 0 ? " busy" : ""}`}
        onClick={() => {
          if (!open) setAt(placeUnder(button.current));
          setOpen(!open);
        }}
        aria-expanded={open}
        title={t("tasks.title")}
        data-testid="tasks-button"
      >
        <span className="bt-dot" aria-hidden />
        {t("tasks.count", { count: tasks.length, paused: reasons.length > 0 || userPaused ? "yes" : "no" })}
      </button>
      {open &&
        createPortal(
          <div
            ref={pop}
            className="bt-popover"
            style={at ?? undefined}
            role="dialog"
            aria-label={t("tasks.title")}
            data-testid="tasks-popover"
          >
            <div className="bt-head">
              <strong>{t("tasks.title")}</strong>
              <button
                className="btn"
                onClick={() => pauseAll(!userPaused)}
                data-testid="tasks-pause-all"
              >
                {userPaused ? t("tasks.resumeAll") : t("tasks.pauseAll")}
              </button>
            </div>
            {reasons.map((p) => (
              <div key={p.reason} className="bt-reason" data-testid={`tasks-reason-${p.reason}`}>
                <span>{t("tasks.state.pausedWhy", { reason: reasonText(p.reason, p.label) })}</span>
                <button
                  className="btn"
                  onClick={() => runAnyway(p.reason, true)}
                  data-testid={`tasks-run-anyway-${p.reason}`}
                >
                  {t("tasks.runAnyway")}
                </button>
              </div>
            ))}
            {(view?.runAnyway ?? []).map((r) => (
              <div key={r} className="bt-reason muted small" data-testid={`tasks-overridden-${r}`}>
                <span>{t("tasks.runningAnyway", { reason: reasonText(r) })}</span>
                <button className="btn" onClick={() => runAnyway(r, false)}>
                  {t("tasks.pauseAgain")}
                </button>
              </div>
            ))}
            {exports && (
              <div className="bt-reason" data-testid="tasks-exports">
                <span>{t("tasks.exports", { count: exportJobs })}</span>
                <button
                  className="btn"
                  onClick={() => {
                    setOpen(false);
                    exports.onOpen();
                  }}
                  data-testid="tasks-open-exports"
                >
                  {t("tasks.open")}
                </button>
              </div>
            )}
            {tasks.length === 0 && <p className="muted small">{t("tasks.nothing")}</p>}
            <ul className="bt-list">
              {tasks.map((task) => (
                <li key={task.id} className={`bt-task ${task.state}`} data-testid={`task-${task.id}`}>
                  <div className="bt-text">
                    {/* A long name is cut to one line: the tooltip has all of it. */}
                    <span className="bt-label" title={task.label}>
                      {task.label}
                    </span>
                    <span className="muted small" data-testid={`task-state-${task.id}`}>
                      {stateText(task, labels)}
                    </span>
                    {task.state === "running" && task.progress != null && (
                      <span className="bt-bar">
                        <span style={{ width: `${Math.round(task.progress * 100)}%` }} />
                      </span>
                    )}
                  </div>
                  {task.priority !== "export" && (
                    <button
                      className="btn"
                      onClick={() => cancel(task.id)}
                      aria-label={t("tasks.cancelTask", { label: task.label })}
                      data-testid={`task-cancel-${task.id}`}
                    >
                      {t("tasks.cancel")}
                    </button>
                  )}
                </li>
              ))}
            </ul>
          </div>,
          document.body,
        )}
    </div>
  );
}
